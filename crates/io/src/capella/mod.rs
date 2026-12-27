//! Capella (`.capx`, CapXML) import.

use crate::fraction::Fraction;
use crate::report::Diagnostic;
use crate::stream::{Bar, Item, MAX_NOTES, MAX_STAVES, StreamStaff, assemble};
use crate::xml_dom::{self, Node};
use crate::{Error, ImportReport, MAX_INPUT_BYTES, REPORT_SCHEMA_VERSION};
use acorde_core::{
    Articulation, Clef, Duration, Lyric, Note, Pitch, Score, Step, TimeSignature, TimeSymbol,
    TupletBoundary, TupletInfo, VerseLyric,
};
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};

#[cfg(test)]
mod tests;

const MAX_XML_BYTES: u64 = 64 * 1024 * 1024;
const MAX_VOICES: usize = 16;
const MAX_ARCHIVE_ENTRIES: usize = 1_024;

/// Parse a Capella `.capx` file into a Score, discarding diagnostics.
pub fn parse_capx(data: &[u8]) -> Result<Score, Error> {
    parse_capx_with_report(data).map(|report| report.score)
}

/// Parse a Capella `.capx` file, reporting what is not imported.
pub fn parse_capx_with_report(data: &[u8]) -> Result<ImportReport, Error> {
    let xml = read_score(data)?;
    let root = xml_dom::parse(&xml, "CapXML")?;
    if root.name != "score" {
        return Err(Error::Capella("the root element is not <score>".into()));
    }
    let mut reader = Reader::default();
    let streams = reader.read(&root)?;
    let (score, dropped) = assemble(streams, true);
    if dropped {
        reader.loss(
            "capella.too-many-voices",
            "more than four voices on a staff; the rest are left out",
        );
    }
    if reader.written == 0 {
        return Err(Error::Empty);
    }
    Ok(ImportReport {
        schema_version: REPORT_SCHEMA_VERSION,
        format: "capx".to_string(),
        score,
        diagnostics: reader.diagnostics(),
    })
}

fn zip_error(error: impl std::fmt::Display) -> Error {
    Error::Zip(error.to_string())
}

fn read_score(data: &[u8]) -> Result<String, Error> {
    if data.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge(data.len()));
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(zip_error)?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(Error::Capella("too many entries in the archive".into()));
    }
    let entry = archive
        .by_name("score.xml")
        .map_err(|_| Error::Capella("no score.xml in the archive".into()))?;
    let mut bytes = Vec::new();
    entry
        .take(MAX_XML_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(zip_error)?;
    if bytes.len() as u64 > MAX_XML_BYTES {
        return Err(Error::TooLarge(bytes.len()));
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_ascii_lowercase();
    if head.contains("iso-8859-1") || head.contains("windows-1252") {
        Ok(bytes.iter().map(|&b| char::from(b)).collect())
    } else {
        crate::decode_xml_text(&bytes)
    }
}

/// What is carried from one system to the next for one voice of one staff.
#[derive(Default)]
struct Voice {
    items: Vec<Item>,
    length: Option<Fraction>,
    /// Notes still to come before each open slur ends.
    slurs: Vec<usize>,
    /// Which verses are in the middle of a hyphenated word.
    hyphens: HashMap<u8, bool>,
    /// The open tuplet: its ratio and the plain length still missing.
    tuplet: Option<(TupletInfo, Fraction)>,
}

impl Voice {
    fn length(&self) -> Fraction {
        self.length.unwrap_or(Fraction::ZERO)
    }

    fn push(&mut self, note: Note) {
        if !note.is_grace {
            self.length = Some(self.length().add(Fraction::of(&note)));
        }
        self.items.push(Item::Note(Box::new(note)));
    }

    /// Fill with hidden rests up to `end`, for a system this voice is missing from. The rests
    /// count against `budget`, so that empty voices cannot multiply a long one.
    fn pad(&mut self, end: Fraction, budget: &mut usize) {
        for value in [
            Duration::Quarter,
            Duration::Eighth,
            Duration::Sixteenth,
            Duration::ThirtySecond,
            Duration::SixtyFourth,
        ] {
            let (num, den) = value.as_fraction();
            let unit = Fraction::new(num.into(), den.into());
            while *budget < MAX_NOTES && !end.less_than(self.length().add(unit)) {
                *budget += 1;
                let mut rest = Note::rest(value.clone());
                rest.hidden = true;
                self.push(rest);
            }
        }
    }
}

#[derive(Default)]
struct Reader {
    /// Notes and rests read or added, and those the file itself holds.
    notes: usize,
    written: usize,
    losses: BTreeMap<String, (&'static str, usize)>,
}

impl Reader {
    fn loss(&mut self, code: &str, reason: &'static str) {
        self.losses.entry(code.to_string()).or_insert((reason, 0)).1 += 1;
    }

    fn diagnostics(&self) -> Vec<Diagnostic> {
        self.losses
            .iter()
            .map(|(code, (reason, count))| {
                Diagnostic::warning(code.as_str(), format!("{reason} ({count}×)"))
            })
            .collect()
    }

    fn read(&mut self, root: &Node) -> Result<Vec<StreamStaff>, Error> {
        let mut layouts: Vec<(String, StreamStaff)> = Vec::new();
        if let Some(staves) = root.path("layout/staves") {
            for layout in staves.children_named("staffLayout") {
                let description = layout.attr("description").unwrap_or_default();
                let mut staff = StreamStaff {
                    name: description.to_string(),
                    ..StreamStaff::default()
                };
                if let Some(instrument) = layout.child("instrument") {
                    if let Some(name) = instrument.attr("name").filter(|n| !n.is_empty()) {
                        staff.name = name.to_string();
                    }
                    staff.short_name = instrument.attr("abbrev").unwrap_or_default().to_string();
                }
                staff.midi_program = layout
                    .child("sound")
                    .and_then(|s| s.attr("instr"))
                    .and_then(|p| p.parse().ok());
                layouts.push((description.to_string(), staff));
                if layouts.len() > MAX_STAVES {
                    return Err(Error::Capella("too many staves".into()));
                }
            }
        }
        let mut voices: Vec<Vec<Voice>> = layouts.iter().map(|_| Vec::new()).collect();
        let systems = root
            .child("systems")
            .ok_or_else(|| Error::Capella("no <systems> element".into()))?;
        let mut start = Fraction::ZERO;
        let mut default_time: Vec<Option<String>> = layouts.iter().map(|_| None).collect();
        for system in systems.children_named("system") {
            let Some(staves) = system.child("staves") else {
                continue;
            };
            let mut end = start;
            for staff in staves.children_named("staff") {
                let name = staff.attr("layout").unwrap_or_default();
                let index = match layouts.iter().position(|(key, _)| key == name) {
                    Some(index) => index,
                    None => {
                        if layouts.len() >= MAX_STAVES {
                            return Err(Error::Capella("too many staves".into()));
                        }
                        layouts.push((
                            name.to_string(),
                            StreamStaff {
                                name: name.to_string(),
                                ..StreamStaff::default()
                            },
                        ));
                        voices.push(Vec::new());
                        default_time.push(None);
                        layouts.len() - 1
                    }
                };
                if default_time[index].is_none() {
                    default_time[index] = staff.attr("defaultTime").map(str::to_string);
                }
                let Some(list) = staff.child("voices") else {
                    continue;
                };
                for (number, voice) in list.children_named("voice").take(MAX_VOICES).enumerate() {
                    if voices[index].len() <= number {
                        voices[index].push(Voice::default());
                    }
                    let target = &mut voices[index][number];
                    target.pad(start, &mut self.notes);
                    if let Some(objects) = voice.child("noteObjects") {
                        self.objects(objects, target)?;
                    }
                    if end.less_than(target.length()) {
                        end = target.length();
                    }
                }
            }
            start = end;
        }
        Ok(layouts
            .into_iter()
            .zip(voices)
            .zip(default_time)
            .map(|(((_, mut staff), voices), time)| {
                staff.voices = voices.into_iter().map(|v| v.items).collect();
                // The meter of a staff without a time sign of its own.
                if let (Some(first), Some(time)) = (staff.voices.first_mut(), time) {
                    let signed = first
                        .iter()
                        .take_while(|item| !matches!(item, Item::Note(_)))
                        .any(|item| matches!(item, Item::Time(..)));
                    if let Some((meter, _)) = read_time(&time).filter(|_| !signed) {
                        first.insert(0, Item::Time(meter, None));
                    }
                }
                staff
            })
            .collect())
    }

    fn objects(&mut self, objects: &Node, voice: &mut Voice) -> Result<(), Error> {
        for object in &objects.children {
            match object.name.as_str() {
                "chord" | "rest" => self.note(object, voice)?,
                "clefSign" => match object.attr("clef").and_then(read_clef) {
                    Some(clef) => voice.items.push(Item::Clef(clef)),
                    None => self.loss(
                        "capella.unsupported-clef",
                        "a clef outside the supported set is ignored",
                    ),
                },
                "keySign" => {
                    if let Some(fifths) = object
                        .attr("fifths")
                        .and_then(|f| f.parse::<i8>().ok())
                        .filter(|f| (-7..=7).contains(f))
                    {
                        voice.items.push(Item::Key(fifths));
                    }
                }
                "timeSign" => match object.attr("time").and_then(read_time) {
                    Some((time, symbol)) => voice.items.push(Item::Time(time, symbol)),
                    None => self.loss("capella.unsupported-time", "unsupported meter"),
                },
                "barline" => {
                    let bar = match object.attr("type") {
                        Some("double") => Bar::Double,
                        Some("end") => Bar::Final,
                        Some("dashed") => Bar::Dashed,
                        Some("repBegin") => Bar::RepeatStart,
                        Some("repEnd") => Bar::RepeatEnd,
                        Some("repEndBegin") => Bar::RepeatBoth,
                        _ => Bar::Single,
                    };
                    self.drawings(object, voice, false);
                    voice.items.push(Item::Bar(bar));
                }
                _ => self.loss("capella.unsupported-object", "an object is not imported"),
            }
        }
        Ok(())
    }

    /// Endings and slurs are drawing objects attached to a note or a bar line.
    fn drawings(&mut self, object: &Node, voice: &mut Voice, note: bool) {
        let Some(list) = object.child("drawObjects") else {
            return;
        };
        for drawing in list.children_named("drawObj") {
            if drawing.child("slur").is_some() && note {
                let range = drawing
                    .child("basic")
                    .and_then(|b| b.attr("noteRange"))
                    .and_then(|r| r.parse().ok())
                    .unwrap_or(1);
                voice.slurs.push(range);
            } else if let Some(volta) = drawing.child("volta") {
                let number = |key| volta.attr(key).and_then(|n| n.parse::<u8>().ok());
                let first = number("firstNumber").unwrap_or(1);
                let last = number("lastNumber")
                    .unwrap_or(first)
                    .clamp(first, 16.max(first));
                voice.items.push(Item::Volta((first..=last).collect()));
            } else {
                self.loss(
                    "capella.unsupported-drawing",
                    "texts, hairpins and other drawn objects are not imported",
                );
            }
        }
    }

    fn note(&mut self, object: &Node, voice: &mut Voice) -> Result<(), Error> {
        self.notes += 1;
        self.written += 1;
        if self.notes > MAX_NOTES {
            return Err(Error::Capella(format!("more than {MAX_NOTES} notes")));
        }
        let Some(written) = object.child("duration") else {
            self.loss(
                "capella.unsupported-duration",
                "a note without a supported value is left out",
            );
            return Ok(());
        };
        let Some(value) = written.attr("base").and_then(read_value) else {
            self.loss(
                "capella.unsupported-duration",
                "a note without a supported value is left out",
            );
            return Ok(());
        };
        let mut note = Note::rest(value);
        note.dot_count = written
            .attr("dots")
            .and_then(|d| d.parse().ok())
            .unwrap_or(0)
            .min(4);
        note.is_grace = written.attr("noDuration") == Some("true");
        if object.name == "chord" {
            let mut ties = Vec::new();
            for head in object
                .child("heads")
                .into_iter()
                .flat_map(|h| h.children_named("head"))
            {
                let alter = head
                    .child("alter")
                    .and_then(|a| a.attr("step"))
                    .and_then(|s| s.parse::<i8>().ok())
                    .unwrap_or(0)
                    .clamp(-3, 3);
                let Some(pitch) = head.attr("pitch").and_then(|p| read_pitch(p, alter)) else {
                    self.loss("capella.invalid-pitch", "an invalid pitch is left out");
                    continue;
                };
                let tie = head.child("tie");
                ties.push((
                    tie.and_then(|t| t.attr("begin")) == Some("true"),
                    tie.and_then(|t| t.attr("end")) == Some("true"),
                ));
                note.pitches.push(pitch);
            }
            if !note.pitches.is_empty() {
                note.is_rest = false;
                note.tie_start = ties.iter().any(|t| t.0);
                note.tie_end = ties.iter().any(|t| t.1);
                if ties.iter().any(|t| t.0) && !ties.iter().all(|t| t.0) {
                    note.pitch_tie_starts = ties.iter().map(|t| t.0).collect();
                }
                if ties.iter().any(|t| t.1) && !ties.iter().all(|t| t.1) {
                    note.pitch_tie_ends = ties.iter().map(|t| t.1).collect();
                }
            }
            self.lyrics(object, voice, &mut note);
        }
        if let Some(stem) = object.child("stem").and_then(|s| s.attr("dir")) {
            note.stem_up = Some(stem == "up");
        }
        self.tuplet(written, voice, &mut note);
        for range in &mut voice.slurs {
            if *range == 0 {
                continue;
            }
            *range -= 1;
            if *range == 0 {
                note.slur_end = true;
            }
        }
        voice.slurs.retain(|&range| range > 0);
        let open = voice.slurs.len();
        self.drawings(object, voice, true);
        note.slur_start = voice.slurs.len() > open;
        if object
            .child("articulation")
            .and_then(|a| a.attr("type"))
            .is_some()
        {
            let kind = object.child("articulation").and_then(|a| a.attr("type"));
            match kind {
                Some("staccato") => note.articulations.push(Articulation::Staccato),
                Some("tenuto") => note.articulations.push(Articulation::Tenuto),
                Some("accent") => note.articulations.push(Articulation::Accent),
                _ => self.loss(
                    "capella.unsupported-articulation",
                    "an articulation is not imported",
                ),
            }
        }
        voice.push(note);
        Ok(())
    }

    fn tuplet(&mut self, written: &Node, voice: &mut Voice, note: &mut Note) {
        let Some(tuplet) = written.child("tuplet") else {
            voice.tuplet = None;
            return;
        };
        let Some(count) = tuplet
            .attr("count")
            .and_then(|c| c.parse::<u8>().ok())
            .filter(|&c| c > 1)
        else {
            return;
        };
        // As many in the time of the next smaller power of two, or three times one; `prolong`
        // doubles that. Counted in halves, as two notes tripartite and prolonged take three.
        let tripartite = tuplet.attr("tripartite") == Some("true");
        let mut halves: u16 = if tripartite { 6 } else { 2 };
        let limit = u16::from(count) * 2;
        while tripartite && halves >= limit {
            halves /= 2;
        }
        while halves * 2 < limit {
            halves *= 2;
        }
        if tuplet.attr("prolong") == Some("true") {
            halves *= 2;
        }
        let Some(normal) = halves
            .is_multiple_of(2)
            .then(|| u8::try_from(halves / 2).ok())
            .flatten()
        else {
            return;
        };
        let info = TupletInfo {
            actual_notes: count,
            normal_notes: normal,
        };
        let (num, den) = note.duration.as_fraction();
        let plain = Fraction::new(num.into(), den.into());
        note.tuplet = Some(info.clone());
        let missing = match voice.tuplet.take() {
            Some((open, missing)) if open == info => missing,
            _ => {
                note.tuplet_boundary = Some(TupletBoundary::Start);
                Fraction::new(u64::from(num) * u64::from(count), den.into())
            }
        };
        if plain.less_than(missing) {
            voice.tuplet = Some((info, missing.minus(plain)));
        } else {
            note.tuplet_boundary = Some(if note.tuplet_boundary.is_some() {
                TupletBoundary::StartStop
            } else {
                TupletBoundary::Stop
            });
        }
    }

    fn lyrics(&mut self, object: &Node, voice: &mut Voice, note: &mut Note) {
        for verse in object
            .child("lyric")
            .into_iter()
            .flat_map(|l| l.children_named("verse"))
        {
            let number = verse
                .attr("i")
                .and_then(|i| i.parse::<u8>().ok())
                .unwrap_or(0)
                .saturating_add(1);
            let text = verse.text.trim();
            if text.is_empty() || number > VerseLyric::MAX_VERSE {
                continue;
            }
            let hyphen = verse.attr("hyphen") == Some("true");
            let joined = voice.hyphens.insert(number, hyphen).unwrap_or(false);
            let lyric = Lyric {
                placement_above: None,
                text: text.to_string(),
                syllabic: match (joined, hyphen) {
                    (false, false) => "single",
                    (false, true) => "begin",
                    (true, true) => "middle",
                    (true, false) => "end",
                }
                .to_string(),
                extend: verse.attr("extender") == Some("true"),
            };
            if number == 1 {
                note.lyric = Some(lyric);
            } else {
                note.additional_lyrics.push(VerseLyric {
                    verse: number,
                    lyric,
                });
            }
        }
    }
}

fn read_value(base: &str) -> Option<Duration> {
    Some(match base {
        "1/1" => Duration::Whole,
        "1/2" => Duration::Half,
        "1/4" => Duration::Quarter,
        "1/8" => Duration::Eighth,
        "1/16" => Duration::Sixteenth,
        "1/32" => Duration::ThirtySecond,
        "1/64" => Duration::SixtyFourth,
        "1/128" => Duration::HundredTwentyEighth,
        "2/1" => Duration::Breve,
        _ => return None,
    })
}

/// `C5` is middle C: Capella counts octaves one higher than scientific pitch notation.
fn read_pitch(name: &str, alter: i8) -> Option<Pitch> {
    let mut chars = name.chars();
    let step = Step::from_char(chars.next()?)?;
    let octave: i8 = chars.as_str().parse().ok()?;
    (0..=11)
        .contains(&octave)
        .then(|| Pitch::with_alter(step, octave - 1, alter))
}

/// `treble`, `bass`, … or sign, line and octave mark, such as `C3` or `G2-`.
fn read_clef(name: &str) -> Option<Clef> {
    match name {
        "treble" => return Some(Clef::Treble),
        "bass" => return Some(Clef::Bass),
        "alto" => return Some(Clef::Alto),
        "tenor" => return Some(Clef::Tenor),
        _ => {}
    }
    let mut chars = name.chars();
    let sign = chars.next()?;
    if sign == 'p' || sign == 'P' {
        return Some(Clef::Percussion);
    }
    let line = chars.next()?.to_digit(10)? as u8;
    let octave = match chars.next() {
        Some('+') => 1,
        Some('-') => -1,
        _ => 0,
    };
    Clef::from_sign(&sign.to_string(), Some(line), octave)
}

fn read_time(time: &str) -> Option<(Option<TimeSignature>, Option<TimeSymbol>)> {
    let meter = |numerator, denominator| TimeSignature {
        numerator,
        denominator,
    };
    Some(match time {
        "C" => (Some(meter(4, 4)), Some(TimeSymbol::Common)),
        "allaBreve" => (Some(meter(2, 2)), Some(TimeSymbol::Cut)),
        "infinite" => (None, None),
        _ => {
            let (numerator, denominator) = time.split_once('/')?;
            let numerator: u8 = numerator.parse().ok()?;
            let denominator: u8 = denominator.parse().ok()?;
            (numerator > 0 && denominator.is_power_of_two())
                .then(|| (Some(meter(numerator, denominator)), None))?
        }
    })
}
