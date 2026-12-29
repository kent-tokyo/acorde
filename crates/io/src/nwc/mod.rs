//! NoteWorthy Composer text (`.nwctxt`) import. The binary `.nwc` format is not read; NoteWorthy
//! Composer 2 saves the text form with "Export".

use crate::fraction::Fraction;
use crate::report::Diagnostic;
use crate::stream::{Bar, Item, MAX_NOTES, MAX_STAVES, StreamStaff, assemble};
use crate::{Error, ImportReport, MAX_INPUT_BYTES, REPORT_SCHEMA_VERSION};
use acorde_core::{
    Articulation, Clef, Duration, Dynamic, Lyric, Note, Pitch, Score, Step, TimeSignature,
    TimeSymbol, TupletBoundary, TupletInfo,
};
use std::collections::{BTreeMap, HashMap, VecDeque};

#[cfg(test)]
mod tests;

/// Parse a `.nwctxt` file into a Score, discarding diagnostics.
pub fn parse_nwctxt(data: &[u8]) -> Result<Score, Error> {
    parse_nwctxt_with_report(data).map(|report| report.score)
}

/// Parse a `.nwctxt` file, reporting what is not imported.
pub fn parse_nwctxt_with_report(data: &[u8]) -> Result<ImportReport, Error> {
    if data.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge(data.len()));
    }
    if data.starts_with(b"[NWZ]") || data.starts_with(b"[NoteWorthy") {
        return Err(Error::Nwc(
            "binary .nwc files are not read; export the song as .nwctxt".into(),
        ));
    }
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let text = match std::str::from_utf8(data) {
        Ok(text) => text.to_string(),
        Err(_) => data.iter().map(|&b| char::from(b)).collect(),
    };
    if !text.trim_start().starts_with("!NoteWorthyComposer") {
        return Err(Error::Nwc("missing the !NoteWorthyComposer header".into()));
    }
    let mut reader = Reader::default();
    for line in text.lines() {
        reader.line(line.trim())?;
    }
    reader.finish_staff();
    if reader.notes == 0 {
        return Err(Error::Empty);
    }
    let (score, dropped) = assemble(std::mem::take(&mut reader.streams), false);
    if dropped {
        reader.loss("nwc.too-many-voices", "a voice is left out");
    }
    Ok(ImportReport {
        schema_version: REPORT_SCHEMA_VERSION,
        format: "nwctxt".to_string(),
        score,
        diagnostics: reader
            .losses
            .iter()
            .map(|(code, (reason, count))| {
                Diagnostic::warning(*code, format!("{reason} ({count}×)"))
            })
            .collect(),
    })
}

type Fields<'a> = Vec<(&'a str, &'a str)>;

fn field<'a>(fields: &Fields<'a>, key: &str) -> Option<&'a str> {
    fields.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn unquote(value: &str) -> String {
    // Only the quotes around the field go: a text may itself end in an escaped quote.
    let value = value.strip_prefix('"').unwrap_or(value);
    value
        .strip_suffix('"')
        .unwrap_or(value)
        .replace("\\r", "")
        .replace("\\n", "\n")
        .replace("\\\"", "\"")
        .replace("\\'", "'")
}

/// What is being read of the current staff.
struct Staff {
    stream: StreamStaff,
    clef: Clef,
    /// Alteration of each step (C = 0) in the key.
    key: [i8; 7],
    /// Accidentals written in this bar, by staff position.
    accidentals: HashMap<i32, i8>,
    /// Positions tied to the next note, with their alteration.
    ties: HashMap<i32, i8>,
    lengths: [Fraction; 2],
    in_slur: bool,
    lyrics: String,
    dynamic: Option<Dynamic>,
    fermata: bool,
}

impl Default for Staff {
    fn default() -> Self {
        Self {
            stream: StreamStaff {
                voices: vec![Vec::new(), Vec::new()],
                ..StreamStaff::default()
            },
            clef: Clef::Treble,
            key: [0; 7],
            accidentals: HashMap::new(),
            ties: HashMap::new(),
            lengths: [Fraction::ZERO; 2],
            in_slur: false,
            lyrics: String::new(),
            dynamic: None,
            fermata: false,
        }
    }
}

impl Staff {
    fn push(&mut self, voice: usize, note: Note) {
        if !note.is_grace {
            self.lengths[voice] = self.lengths[voice].add(Fraction::of(&note));
        }
        self.stream.voices[voice].push(Item::Note(Box::new(note)));
    }

    /// Bring the second voice up to where the first one is.
    fn catch_up(&mut self, end: Fraction) {
        for value in [
            Duration::Whole,
            Duration::Half,
            Duration::Quarter,
            Duration::Eighth,
            Duration::Sixteenth,
            Duration::ThirtySecond,
            Duration::SixtyFourth,
        ] {
            let (num, den) = value.as_fraction();
            let unit = Fraction::new(num.into(), den.into());
            while !end.less_than(self.lengths[1].add(unit))
                && self.stream.voices[1].len() < MAX_NOTES
            {
                let mut rest = Note::rest(value.clone());
                rest.hidden = true;
                self.push(1, rest);
            }
        }
    }

    fn add(&mut self, item: Item) {
        self.stream.voices[0].push(item);
    }
}

#[derive(Default)]
struct Reader {
    streams: Vec<StreamStaff>,
    staff: Option<Staff>,
    notes: usize,
    losses: BTreeMap<&'static str, (&'static str, usize)>,
}

impl Reader {
    fn loss(&mut self, code: &'static str, reason: &'static str) {
        self.losses.entry(code).or_insert((reason, 0)).1 += 1;
    }

    fn finish_staff(&mut self) {
        let Some(mut staff) = self.staff.take() else {
            return;
        };
        let [first, second] = staff.lengths;
        if second != Fraction::ZERO && second.less_than(first) {
            staff.catch_up(first);
        }
        if !staff.lyrics.is_empty() {
            apply_lyrics(&mut staff.stream.voices[0], &staff.lyrics);
        }
        self.streams.push(staff.stream);
    }

    fn line(&mut self, line: &str) -> Result<(), Error> {
        let Some(rest) = line.strip_prefix('|') else {
            return Ok(());
        };
        let mut parts = rest.split('|');
        let command = parts.next().unwrap_or_default();
        let fields: Fields = parts.filter_map(|p| p.split_once(':')).collect();
        if command == "AddStaff" {
            self.finish_staff();
            if self.streams.len() >= MAX_STAVES {
                return Err(Error::Nwc("too many staves".into()));
            }
            let mut staff = Staff::default();
            staff.stream.name = field(&fields, "Name").map(unquote).unwrap_or_default();
            staff.stream.short_name = field(&fields, "Label").map(unquote).unwrap_or_default();
            self.staff = Some(staff);
            return Ok(());
        }
        let Some(staff) = self.staff.as_mut() else {
            return Ok(());
        };
        match command {
            "StaffInstrument" => {
                staff.stream.midi_program = field(&fields, "Patch").and_then(|p| p.parse().ok());
                staff.stream.transpose_semitones = field(&fields, "Trans")
                    .and_then(|t| t.parse::<i8>().ok())
                    .filter(|t| (-48..=48).contains(t))
                    .unwrap_or(0);
            }
            "Lyric1" => {
                staff.lyrics = field(&fields, "Text").map(unquote).unwrap_or_default();
            }
            "Clef" => {
                let sign = match field(&fields, "Type") {
                    Some("Bass") => ("F", 4),
                    Some("Alto") => ("C", 3),
                    Some("Tenor") => ("C", 4),
                    Some("Percussion") => ("percussion", 3),
                    _ => ("G", 2),
                };
                let octave = match field(&fields, "OctaveShift") {
                    Some("Octave Up") => 1,
                    Some("Octave Down") => -1,
                    _ => 0,
                };
                match Clef::from_sign(sign.0, Some(sign.1), octave) {
                    Some(clef) => {
                        staff.clef = clef.clone();
                        staff.add(Item::Clef(clef));
                    }
                    None => self.loss("nwc.unsupported-clef", "an unsupported clef is ignored"),
                }
            }
            "Key" => {
                staff.key = [0; 7];
                let mut fifths: i8 = 0;
                for name in field(&fields, "Signature").unwrap_or_default().split(',') {
                    let mut chars = name.chars();
                    let Some(step) = chars.next().and_then(Step::from_char) else {
                        continue;
                    };
                    let alter = match chars.as_str() {
                        "#" => 1,
                        "b" => -1,
                        _ => continue,
                    };
                    staff.key[step_index(&step)] = alter;
                    fifths = fifths.saturating_add(alter).clamp(-7, 7);
                }
                staff.add(Item::Key(fifths));
            }
            "TimeSig" => {
                let meter = |numerator, denominator| TimeSignature {
                    numerator,
                    denominator,
                };
                let signature = field(&fields, "Signature").unwrap_or_default();
                let item = match signature {
                    "Common" => Some(Item::Time(Some(meter(4, 4)), Some(TimeSymbol::Common))),
                    "AllaBreve" => Some(Item::Time(Some(meter(2, 2)), Some(TimeSymbol::Cut))),
                    _ => signature.split_once('/').and_then(|(n, d)| {
                        let n: u8 = n.parse().ok()?;
                        let d: u8 = d.parse().ok()?;
                        (n > 0 && d.is_power_of_two()).then(|| Item::Time(Some(meter(n, d)), None))
                    }),
                };
                match item {
                    Some(item) => staff.add(item),
                    None => self.loss("nwc.unsupported-time", "unsupported meter"),
                }
            }
            "Bar" => {
                let end = staff.lengths[0];
                if staff.lengths[1] != Fraction::ZERO {
                    staff.catch_up(end);
                }
                staff.accidentals.clear();
                let bar = match field(&fields, "Style") {
                    Some("Double" | "SectionOpen") => Bar::Double,
                    Some("SectionClose") => Bar::Final,
                    Some("BrokenSingle" | "BrokenDouble") => Bar::Dashed,
                    Some("LocalRepeatOpen" | "MasterRepeatOpen") => Bar::RepeatStart,
                    Some("LocalRepeatClose" | "MasterRepeatClose") => Bar::RepeatEnd,
                    _ => Bar::Single,
                };
                staff.stream.voices[0].push(Item::Bar(bar));
                staff.stream.voices[1].push(Item::Bar(Bar::Single));
            }
            "Ending" => {
                let passes: Vec<u8> = field(&fields, "Endings")
                    .unwrap_or_default()
                    .split(',')
                    .filter_map(|n| n.parse().ok())
                    .collect();
                if !passes.is_empty() {
                    staff.add(Item::Volta(passes));
                }
            }
            "Tempo" => {
                let beats = match field(&fields, "Base") {
                    Some("Eighth") => 0.5,
                    Some("Eighth Dotted") => 0.75,
                    Some("Quarter Dotted") => 1.5,
                    Some("Half") => 2.0,
                    Some("Half Dotted") => 3.0,
                    _ => 1.0,
                };
                if let Some(bpm) = field(&fields, "Tempo").and_then(|t| t.parse::<f64>().ok()) {
                    let quarters = bpm * beats;
                    if (1.0..=f64::from(u16::MAX)).contains(&quarters) {
                        staff.add(Item::Tempo(quarters.round() as u16));
                    }
                }
            }
            "Flow" => {
                let mark = match field(&fields, "Style") {
                    Some("Segno") => "Segno",
                    Some("Coda") => "Coda",
                    Some("Fine") => "Fine",
                    Some("ToCoda") => "ToCoda",
                    Some("DaCapo") => "DaCapo",
                    Some("DCalFine") => "DaCapoAlFine",
                    Some("DCalCoda") => "DaCapoAlCoda",
                    Some("DalSegno") => "DalSegno",
                    Some("DSalFine") => "DalSegnoAlFine",
                    Some("DSalCoda") => "DalSegnoAlCoda",
                    _ => return Ok(()),
                };
                staff.add(Item::Navigation(mark));
            }
            "Dynamic" => {
                staff.dynamic = match field(&fields, "Style") {
                    Some("ppp") => Some(Dynamic::Ppp),
                    Some("pp") => Some(Dynamic::Pp),
                    Some("p") => Some(Dynamic::P),
                    Some("mp") => Some(Dynamic::Mp),
                    Some("mf") => Some(Dynamic::Mf),
                    Some("f") => Some(Dynamic::F),
                    Some("ff") => Some(Dynamic::Ff),
                    Some("fff") => Some(Dynamic::Fff),
                    _ => None,
                };
            }
            "TempoVariance" if field(&fields, "Style") == Some("Fermata") => staff.fermata = true,
            "Note" | "Chord" | "Rest" | "RestChord" => self.event(command, &fields)?,
            "SongInfo" | "PgSetup" | "PgMargins" | "Font" | "Editor" | "Locale"
            | "StaffProperties" | "Lyrics" | "Spacer" | "MPC" => {}
            _ => self.loss(
                "nwc.unsupported-object",
                "texts, hairpins, tempo changes and other objects are not imported",
            ),
        }
        Ok(())
    }

    fn event(&mut self, command: &str, fields: &Fields) -> Result<(), Error> {
        self.notes += 1;
        if self.notes > MAX_NOTES {
            return Err(Error::Nwc(format!("more than {MAX_NOTES} notes")));
        }
        let Some(staff) = self.staff.as_mut() else {
            return Ok(());
        };
        let start = staff.lengths[0];
        let duration = field(fields, "Dur").unwrap_or_default();
        let positions = match command {
            "Note" | "Chord" => field(fields, "Pos"),
            _ => None,
        };
        let Some(mut note) = read_note(staff, duration, positions) else {
            self.loss(
                "nwc.unsupported-duration",
                "a note without a supported value is left out",
            );
            return Ok(());
        };
        if !note.is_grace {
            note.dynamic = staff.dynamic.take();
            if std::mem::take(&mut staff.fermata) {
                note.articulations.push(Articulation::Fermata);
            }
        }
        // A second stem of a chord sounds beside the first one.
        let second = field(fields, "Dur2").and_then(|d| read_note(staff, d, field(fields, "Pos2")));
        staff.push(0, note);
        if let Some(second) = second {
            if start.less_than(staff.lengths[1]) {
                self.loss(
                    "nwc.overlapping-voice",
                    "a second-stem note that overlaps another is left out",
                );
            } else {
                staff.catch_up(start);
                staff.push(1, second);
            }
        }
        Ok(())
    }
}

fn step_index(step: &Step) -> usize {
    "CDEFGAB"
        .chars()
        .position(|c| Step::from_char(c).as_ref() == Some(step))
        .unwrap_or(0)
}

/// Read one stem: its value with modifiers, and its staff positions (none for a rest).
fn read_note(staff: &mut Staff, duration: &str, positions: Option<&str>) -> Option<Note> {
    let mut modifiers = duration.split(',');
    let value = match modifiers.next()? {
        "Whole" => Duration::Whole,
        "Half" => Duration::Half,
        "4th" => Duration::Quarter,
        "8th" => Duration::Eighth,
        "16th" => Duration::Sixteenth,
        "32nd" => Duration::ThirtySecond,
        "64th" => Duration::SixtyFourth,
        _ => return None,
    };
    let mut note = Note::rest(value);
    let mut slurred = false;
    for modifier in modifiers {
        match modifier {
            "Dotted" => note.dot_count = 1,
            "DblDotted" => note.dot_count = 2,
            "Grace" => note.is_grace = true,
            "Slur" => slurred = true,
            "Staccato" => note.articulations.push(Articulation::Staccato),
            "Accent" => note.articulations.push(Articulation::Accent),
            "Tenuto" => note.articulations.push(Articulation::Tenuto),
            "Triplet" | "Triplet=First" | "Triplet=End" => {
                note.tuplet = Some(TupletInfo {
                    actual_notes: 3,
                    normal_notes: 2,
                });
                note.tuplet_boundary = match modifier {
                    "Triplet=First" => Some(TupletBoundary::Start),
                    "Triplet=End" => Some(TupletBoundary::Stop),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    let Some(positions) = positions else {
        return Some(note);
    };
    let middle = Pitch::from_midi(staff.clef.middle_line_midi(), false);
    let middle_index = i32::from(middle.octave) * 7 + step_index(&middle.step) as i32;
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    let mut tied = HashMap::new();
    for position in positions.split(',') {
        let accidental = position.chars().next().and_then(|c| match c {
            '#' => Some(1),
            'b' => Some(-1),
            'n' => Some(0),
            'x' => Some(2),
            'v' => Some(-2),
            _ => None,
        });
        let number = &position[usize::from(accidental.is_some())..];
        let digits: String = number
            .chars()
            .take_while(|c| *c == '-' || c.is_ascii_digit())
            .collect();
        let Some(place) = digits
            .parse::<i32>()
            .ok()
            .filter(|p| (-40..=40).contains(p))
        else {
            continue;
        };
        let index = middle_index + place;
        let step = "CDEFGAB"
            .chars()
            .nth(index.rem_euclid(7) as usize)
            .and_then(Step::from_char)?;
        let carried = staff.ties.get(&place).copied();
        if let Some(alter) = accidental {
            staff.accidentals.insert(place, alter);
        }
        let alter = accidental
            .or(carried)
            .or_else(|| staff.accidentals.get(&place).copied())
            .unwrap_or(staff.key[step_index(&step)]);
        let octave = i8::try_from(index.div_euclid(7)).ok()?;
        note.pitches.push(Pitch::with_alter(step, octave, alter));
        ends.push(carried.is_some());
        let tie = number.contains('^');
        starts.push(tie);
        if tie {
            tied.insert(place, alter);
        }
    }
    if note.pitches.is_empty() {
        return None;
    }
    staff.ties = tied;
    note.is_rest = false;
    note.tie_start = starts.contains(&true);
    note.tie_end = ends.contains(&true);
    if note.tie_start && starts.contains(&false) {
        note.pitch_tie_starts = starts;
    }
    if note.tie_end && ends.contains(&false) {
        note.pitch_tie_ends = ends;
    }
    if !note.is_grace {
        note.slur_start = slurred && !staff.in_slur;
        note.slur_end = !slurred && staff.in_slur;
        staff.in_slur = slurred;
    }
    Some(note)
}

/// Hand out syllables to the notes that start a sound: words are split at spaces and hyphens,
/// and each `_` holds the syllable for one more note.
fn apply_lyrics(items: &mut [Item], text: &str) {
    let mut syllables: VecDeque<Option<Lyric>> = VecDeque::new();
    let mut joined = false;
    for word in text.split_whitespace() {
        let mut current = String::new();
        let mut flush = |current: &mut String, hyphen: bool, syllables: &mut VecDeque<_>| {
            if !current.is_empty() {
                syllables.push_back(Some(Lyric {
                    placement_above: None,
                    text: std::mem::take(current),
                    syllabic: match (joined, hyphen) {
                        (false, false) => "single",
                        (false, true) => "begin",
                        (true, true) => "middle",
                        (true, false) => "end",
                    }
                    .to_string(),
                    extend: false,
                }));
                joined = hyphen;
            }
        };
        for c in word.chars() {
            match c {
                '-' => flush(&mut current, true, &mut syllables),
                '_' => {
                    flush(&mut current, false, &mut syllables);
                    if let Some(Some(previous)) = syllables.iter_mut().rev().find(|s| s.is_some()) {
                        previous.extend = true;
                    }
                    syllables.push_back(None);
                }
                _ => current.push(c),
            }
        }
        flush(&mut current, false, &mut syllables);
    }
    let mut in_slur = false;
    for item in items {
        let Item::Note(note) = item else { continue };
        if note.is_rest || note.is_grace {
            continue;
        }
        let held = note.tie_end || in_slur;
        in_slur = (in_slur || note.slur_start) && !note.slur_end;
        if held {
            continue;
        }
        match syllables.pop_front() {
            Some(lyric) => note.lyric = lyric,
            None => break,
        }
    }
}
