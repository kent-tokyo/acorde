//! MuseData (CCARH stage 2) import. One file holds one part; files joined with their `/END`
//! lines in place give several.

use crate::fraction::Fraction;
use crate::report::Diagnostic;
use crate::stream::{Bar, Item, MAX_NOTES, MAX_STAVES, StreamStaff, assemble};
use crate::{Error, ImportReport, MAX_INPUT_BYTES, REPORT_SCHEMA_VERSION};
use acorde_core::{
    Articulation, Clef, Duration, Dynamic, Lyric, Note, Pitch, Score, Step, TimeSignature,
    TimeSymbol, TupletInfo, VerseLyric,
};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

const MAX_PART_STAVES: usize = 4;

/// Parse a MuseData file into a Score, discarding diagnostics.
pub fn parse_musedata(data: &[u8]) -> Result<Score, Error> {
    parse_musedata_with_report(data).map(|report| report.score)
}

/// Parse a MuseData file, reporting what is not imported.
pub fn parse_musedata_with_report(data: &[u8]) -> Result<ImportReport, Error> {
    if data.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge(data.len()));
    }
    let text = match std::str::from_utf8(data) {
        Ok(text) => text.to_string(),
        Err(_) => data.iter().map(|&b| char::from(b)).collect(),
    };
    let mut reader = Reader::default();
    let mut part = Part::default();
    let mut header = Vec::new();
    let mut comment = false;
    for line in text.lines() {
        let line = line.trim_end();
        if line.starts_with('&') {
            comment = !comment;
            continue;
        }
        if comment || line.starts_with('@') {
            continue;
        }
        if line.starts_with("/END") || line.starts_with("/eof") {
            reader.finish(std::mem::take(&mut part))?;
            header.clear();
            continue;
        }
        if line.starts_with('$') {
            if !part.started {
                part.started = true;
                reader.header(&mut part, &header);
            }
            reader.attributes(&mut part, line)?;
        } else if part.started {
            reader.record(&mut part, line)?;
        } else if !line.starts_with('/') {
            header.push(line.to_string());
        }
    }
    reader.finish(part)?;
    if reader.written == 0 {
        return Err(Error::Empty);
    }
    let (score, dropped) = assemble(std::mem::take(&mut reader.streams), false);
    if dropped {
        reader.loss("musedata.too-many-voices", "a voice is left out");
    }
    let mut score = score;
    score.metadata.title = reader.title.take().unwrap_or_default();
    Ok(ImportReport {
        schema_version: REPORT_SCHEMA_VERSION,
        format: "musedata".to_string(),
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

/// One staff of the part being read.
struct StaffState {
    voices: Vec<Vec<Item>>,
    /// Where each voice has got to in the current bar.
    ends: Vec<Fraction>,
}

impl Default for StaffState {
    fn default() -> Self {
        Self {
            voices: vec![Vec::new()],
            ends: vec![Fraction::ZERO],
        }
    }
}

#[derive(Default)]
struct Part {
    started: bool,
    name: String,
    transpose: i8,
    divisions: u32,
    meter: Option<TimeSignature>,
    staves: Vec<StaffState>,
    cursor: Fraction,
    length: Fraction,
    bars: Vec<Fraction>,
    /// The staff, voice and index of the last written note, for chord tones.
    last: Option<(usize, usize, usize)>,
    open_tie: Vec<Pitch>,
}

#[derive(Default)]
struct Reader {
    streams: Vec<StreamStaff>,
    title: Option<String>,
    written: usize,
    /// Notes read plus rests added.
    total: usize,
    losses: BTreeMap<&'static str, (&'static str, usize)>,
}

fn column(line: &str, from: usize, to: usize) -> &str {
    let end = to.min(line.len());
    line.get(from.min(end)..end).unwrap_or("")
}

impl Reader {
    fn loss(&mut self, code: &'static str, reason: &'static str) {
        self.losses.entry(code).or_insert((reason, 0)).1 += 1;
    }

    fn header(&mut self, part: &mut Part, header: &[String]) {
        let Some(work) = header.iter().position(|l| l.starts_with("WK#")) else {
            return;
        };
        let line = |offset: usize| {
            header
                .get(work + offset)
                .map(|l| l.trim().to_string())
                .unwrap_or_default()
        };
        if self.title.is_none() {
            let title = [line(2), line(3)]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            self.title = Some(title);
        }
        part.name = line(4);
    }

    fn staff<'a>(&mut self, part: &'a mut Part, index: usize) -> &'a mut StaffState {
        while part.staves.len() <= index {
            let mut state = StaffState::default();
            for &length in &part.bars {
                pad(
                    &mut state.voices[0],
                    Fraction::ZERO,
                    length,
                    &mut self.total,
                );
                state.voices[0].push(Item::Bar(Bar::Single));
            }
            part.staves.push(state);
        }
        &mut part.staves[index]
    }

    /// `$  K:0   Q:6   T:3/4   X:-11   C:4`
    fn attributes(&mut self, part: &mut Part, line: &str) -> Result<(), Error> {
        let fields = line.get(1..).unwrap_or("");
        // `D:` takes the rest of the line.
        let fields = fields.split("D:").next().unwrap_or("");
        let mut clefs: Vec<(usize, Clef)> = Vec::new();
        let mut items: Vec<(Option<TimeSignature>, Option<TimeSymbol>, Option<i8>)> = Vec::new();
        for field in fields.split_whitespace() {
            let Some((key, value)) = field.split_once(':') else {
                continue;
            };
            match key {
                "Q" => part.divisions = value.parse().ok().filter(|q| *q <= 1 << 16).unwrap_or(0),
                "K" => {
                    if let Some(fifths) = value.parse::<i8>().ok().filter(|k| (-7..=7).contains(k))
                    {
                        items.push((None, None, Some(fifths)));
                    }
                }
                "T" => {
                    let meter = |numerator, denominator| TimeSignature {
                        numerator,
                        denominator,
                    };
                    let read = match value {
                        "1/1" => Some((meter(4, 4), Some(TimeSymbol::Common))),
                        "0/0" => Some((meter(2, 2), Some(TimeSymbol::Cut))),
                        _ => value.split_once('/').and_then(|(n, d)| {
                            let n: u8 = n.parse().ok()?;
                            let d: u8 = d.parse().ok()?;
                            (n > 0 && d.is_power_of_two()).then(|| (meter(n, d), None))
                        }),
                    };
                    match read {
                        Some((time, symbol)) => {
                            part.meter = Some(time.clone());
                            items.push((Some(time), symbol, None));
                        }
                        None => self.loss("musedata.unsupported-time", "unsupported meter"),
                    }
                }
                "X" => {
                    part.transpose = value
                        .parse::<i32>()
                        .ok()
                        .and_then(base40_semitones)
                        .unwrap_or(0);
                }
                _ if key.starts_with('C') => {
                    let staff = key[1..].parse::<usize>().unwrap_or(1).saturating_sub(1);
                    match value.parse().ok().and_then(read_clef) {
                        Some(clef) if staff < MAX_PART_STAVES => clefs.push((staff, clef)),
                        _ => self.loss(
                            "musedata.unsupported-clef",
                            "an unsupported clef is ignored",
                        ),
                    }
                }
                _ => {}
            }
        }
        for (staff, clef) in clefs {
            self.staff(part, staff).voices[0].push(Item::Clef(clef));
        }
        self.staff(part, 0);
        for state in &mut part.staves {
            for (time, symbol, key) in &items {
                if let Some(time) = time {
                    state.voices[0].push(Item::Time(Some(time.clone()), *symbol));
                }
                if let Some(key) = key {
                    state.voices[0].push(Item::Key(*key));
                }
            }
        }
        Ok(())
    }

    fn record(&mut self, part: &mut Part, line: &str) -> Result<(), Error> {
        let Some(first) = line.chars().next() else {
            return Ok(());
        };
        match first {
            'A'..='G' | 'r' => self.note(part, line, 0, false, false)?,
            'i' if line.starts_with("irest") => self.note(part, line, 0, false, false)?,
            'g' => self.note(part, line, 1, true, false)?,
            'c' => self.note(part, line, 1, false, true)?,
            ' ' if line.get(1..2).is_some_and(|c| "ABCDEFGgc".contains(c)) => {
                self.chord(part, line)
            }
            'b' if line.starts_with("back") => {
                part.cursor = part.cursor.minus(self.length(part, column(line, 5, 8)));
                part.last = None;
            }
            'f' if line.starts_with("forward") => {
                part.cursor = part.cursor.add(self.length(part, column(line, 8, 11)));
                part.last = None;
            }
            'm' => self.bar(part, line),
            '*' | 'P' | 'S' | 'f' => self.loss(
                "musedata.unsupported-direction",
                "directions, figures and print suggestions are not imported",
            ),
            _ => self.loss("musedata.unsupported-record", "a record is not imported"),
        }
        Ok(())
    }

    /// A duration in divisions of a quarter note.
    fn length(&self, part: &Part, field: &str) -> Fraction {
        match (field.trim().parse::<u32>(), part.divisions) {
            (Ok(units), q) if q > 0 && units <= 1 << 20 => {
                Fraction::new(units.into(), u64::from(q) * 4)
            }
            _ => Fraction::ZERO,
        }
    }

    fn note(
        &mut self,
        part: &mut Part,
        line: &str,
        offset: usize,
        grace: bool,
        cue: bool,
    ) -> Result<(), Error> {
        self.written += 1;
        self.total += 1;
        if self.total > MAX_NOTES {
            return Err(Error::MuseData(format!("more than {MAX_NOTES} notes")));
        }
        let rest = line.starts_with('r') || line.starts_with("irest");
        let duration = if grace {
            Fraction::ZERO
        } else {
            self.length(part, column(line, 5, 8))
        };
        let kind = column(line, 16, 17);
        let bar_rest = rest && kind.trim().is_empty() && {
            part.meter.as_ref().is_some_and(|m| {
                duration == Fraction::new(m.numerator.into(), m.denominator.into())
            })
        };
        let value = if bar_rest {
            Some((Duration::Whole, 0))
        } else {
            read_type(kind)
                .map(|value| {
                    let dots = match column(line, 17, 18) {
                        "." => 1,
                        ":" => 2,
                        _ => 0,
                    };
                    (value, dots)
                })
                .or_else(|| {
                    if grace {
                        Some((grace_type(column(line, 7, 8)), 0))
                    } else {
                        plain_value(duration)
                    }
                })
        };
        let Some((value, dots)) = value else {
            self.loss(
                "musedata.unsupported-duration",
                "a note without a supported value is left out",
            );
            part.cursor = part.cursor.add(duration);
            return Ok(());
        };
        let mut note = Note::rest(value);
        note.dot_count = dots;
        note.is_grace = grace;
        note.is_cue = cue;
        note.hidden = line.starts_with("irest");
        if !rest {
            let Some(pitch) = line.get(offset..).and_then(read_pitch) else {
                self.loss("musedata.invalid-pitch", "an invalid pitch is left out");
                part.cursor = part.cursor.add(duration);
                return Ok(());
            };
            note.is_rest = false;
            note.tie_end = part.open_tie.contains(&pitch);
            part.open_tie.retain(|p| *p != pitch);
            if column(line, 8, 9) == "-" {
                note.tie_start = true;
                part.open_tie.push(pitch.clone());
            }
            note.pitches.push(pitch);
        }
        self.marks(line, &mut note);
        // The time modification, such as `3` (in the time of 2) or `5:4`.
        let ratio = column(line, 19, 22).trim();
        if !ratio.is_empty() && !bar_rest {
            let (actual, normal) = ratio.split_once(':').unwrap_or((ratio, ""));
            if let Ok(actual @ 2..) = u8::from_str_radix(actual, 36) {
                let normal = u8::from_str_radix(normal, 36).unwrap_or_else(|_| {
                    let mut n = 1u8;
                    while n.checked_mul(2).is_some_and(|d| d < actual) {
                        n *= 2;
                    }
                    n
                });
                note.tuplet = Some(TupletInfo {
                    actual_notes: actual,
                    normal_notes: normal.max(1),
                });
            }
        }
        let staff = column(line, 23, 24)
            .parse::<usize>()
            .unwrap_or(1)
            .clamp(1, MAX_PART_STAVES)
            - 1;
        let length = if note.is_grace || note.is_cue {
            duration
        } else if duration == Fraction::ZERO {
            Fraction::of(&note)
        } else {
            duration
        };
        let cursor = part.cursor;
        let state = self.staff(part, staff);
        // The voice already standing here, else the one that ended last before it.
        let free = (0..state.voices.len())
            .filter(|&v| !cursor.less_than(state.ends[v]))
            .max_by(|&a, &b| {
                if state.ends[a].less_than(state.ends[b]) {
                    std::cmp::Ordering::Less
                } else if state.ends[b].less_than(state.ends[a]) {
                    std::cmp::Ordering::Greater
                } else {
                    b.cmp(&a)
                }
            });
        let voice = match free {
            Some(voice) => voice,
            None if state.voices.len() < 4 => {
                let mut items = Vec::new();
                for &length in &part.bars {
                    pad(&mut items, Fraction::ZERO, length, &mut self.total);
                    items.push(Item::Bar(Bar::Single));
                }
                let state = &mut part.staves[staff];
                state.voices.push(items);
                state.ends.push(Fraction::ZERO);
                state.voices.len() - 1
            }
            None => {
                self.loss("musedata.too-many-voices", "a voice is left out");
                part.cursor = cursor.add(length);
                return Ok(());
            }
        };
        let state = &mut part.staves[staff];
        pad(
            &mut state.voices[voice],
            state.ends[voice],
            cursor,
            &mut self.total,
        );
        let end = if grace { cursor } else { cursor.add(length) };
        state.ends[voice] = end;
        state.voices[voice].push(Item::Note(Box::new(note)));
        part.last = Some((staff, voice, state.voices[voice].len() - 1));
        part.cursor = end;
        if part.length.less_than(end) {
            part.length = end;
        }
        Ok(())
    }

    /// A further note on the stem of the one before.
    fn chord(&mut self, part: &mut Part, line: &str) {
        let offset = if line.get(1..2).is_some_and(|c| c == "g" || c == "c") {
            2
        } else {
            1
        };
        let Some(pitch) = line.get(offset..).and_then(read_pitch) else {
            self.loss("musedata.invalid-pitch", "an invalid pitch is left out");
            return;
        };
        let tied_in = part.open_tie.contains(&pitch);
        part.open_tie.retain(|p| *p != pitch);
        let tie = column(line, 8, 9) == "-";
        if tie {
            part.open_tie.push(pitch.clone());
        }
        let Some((staff, voice, index)) = part.last else {
            return;
        };
        let Some(Item::Note(note)) = part.staves[staff].voices[voice].get_mut(index) else {
            return;
        };
        let count = note.pitches.len();
        if count == 0 || count >= 32 {
            return;
        }
        let mut starts = note.pitch_tie_starts.clone();
        starts.resize(count, note.tie_start);
        let mut ends = note.pitch_tie_ends.clone();
        ends.resize(count, note.tie_end);
        starts.push(tie);
        ends.push(tied_in);
        note.pitches.push(pitch);
        note.tie_start = starts.contains(&true);
        note.tie_end = ends.contains(&true);
        note.pitch_tie_starts = if note.tie_start && starts.contains(&false) {
            starts
        } else {
            Vec::new()
        };
        note.pitch_tie_ends = if note.tie_end && ends.contains(&false) {
            ends
        } else {
            Vec::new()
        };
    }

    /// Slurs, articulations and dynamics (columns 32–43) and lyrics (from column 44).
    fn marks(&mut self, line: &str, note: &mut Note) {
        let marks = column(line, 31, 43);
        let mut dynamic = String::new();
        for mark in marks.chars() {
            match mark {
                '(' | '[' | '{' => note.slur_start = true,
                ')' | ']' | '}' => note.slur_end = true,
                '.' => note.articulations.push(Articulation::Staccato),
                '_' => note.articulations.push(Articulation::Tenuto),
                '>' => note.articulations.push(Articulation::Accent),
                'A' | 'V' => note.articulations.push(Articulation::Marcato),
                'F' | 'E' => note.articulations.push(Articulation::Fermata),
                'p' | 'm' | 'f' => dynamic.push(mark),
                ' ' | '&' | '0'..='9' | '+' => {}
                _ => self.loss(
                    "musedata.unsupported-notation",
                    "an ornament or technical mark is not imported",
                ),
            }
        }
        note.dynamic = match dynamic.as_str() {
            "pp" => Some(Dynamic::Pp),
            "p" => Some(Dynamic::P),
            "mp" => Some(Dynamic::Mp),
            "mf" => Some(Dynamic::Mf),
            "f" => Some(Dynamic::F),
            "ff" => Some(Dynamic::Ff),
            _ => None,
        };
        let text = line.get(43..).unwrap_or("");
        for (number, verse) in (1u8..=VerseLyric::MAX_VERSE).zip(text.split('|')) {
            let verse = verse.trim();
            if verse.is_empty() {
                continue;
            }
            let joined = verse.ends_with('-');
            let lyric = Lyric {
                placement_above: None,
                text: verse.trim_end_matches('-').to_string(),
                syllabic: if joined { "begin" } else { "single" }.to_string(),
                extend: false,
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

    /// `measure 3`, `mdouble`, `mheavy4 … :||:`
    fn bar(&mut self, part: &mut Part, line: &str) {
        let flags = column(line, 16, line.len());
        let end_repeat = flags.contains(":|");
        let start_repeat = flags.contains("|:");
        let passes: Option<Vec<u8>> = flags
            .split_once("start-end")
            .and_then(|(_, rest)| rest.chars().next())
            .and_then(|c| c.to_digit(10))
            .map(|n| vec![n as u8]);
        let length = part.length;
        let started = length != Fraction::ZERO;
        for index in 0..part.staves.len() {
            let state = &mut part.staves[index];
            if started {
                for voice in 0..state.voices.len() {
                    pad(
                        &mut state.voices[voice],
                        state.ends[voice],
                        length,
                        &mut self.total,
                    );
                    state.ends[voice] = Fraction::ZERO;
                }
            }
            let bar = match (column(line, 1, 7).trim(), end_repeat, start_repeat) {
                (_, true, true) => Bar::RepeatBoth,
                (_, true, false) => Bar::RepeatEnd,
                (_, false, true) => Bar::RepeatStart,
                ("double" | "heavy2", ..) => Bar::Double,
                ("heavy3" | "heavy4", ..) => Bar::Final,
                ("dotted", ..) => Bar::Dashed,
                _ => Bar::Single,
            };
            state.voices[0].push(Item::Bar(bar));
            for voice in 1..state.voices.len() {
                state.voices[voice].push(Item::Bar(Bar::Single));
            }
            if let Some(passes) = &passes {
                state.voices[0].push(Item::Volta(passes.clone()));
            }
        }
        if started {
            part.bars.push(length);
        }
        part.cursor = Fraction::ZERO;
        part.length = Fraction::ZERO;
        part.last = None;
    }

    fn finish(&mut self, mut part: Part) -> Result<(), Error> {
        if !part.started {
            return Ok(());
        }
        if part.length != Fraction::ZERO {
            self.bar(&mut part, "measure");
        }
        for state in part.staves {
            if self.streams.len() >= MAX_STAVES {
                return Err(Error::MuseData("too many staves".into()));
            }
            self.streams.push(StreamStaff {
                name: part.name.clone(),
                transpose_semitones: part.transpose,
                voices: state.voices,
                ..StreamStaff::default()
            });
        }
        Ok(())
    }
}

/// Fill a voice with hidden rests from `from` to `to`.
fn pad(items: &mut Vec<Item>, mut from: Fraction, to: Fraction, total: &mut usize) {
    for value in VALUES {
        let (num, den) = value.as_fraction();
        let unit = Fraction::new(num.into(), den.into());
        while *total < MAX_NOTES && !to.less_than(from.add(unit)) {
            let mut rest = Note::rest(value.clone());
            rest.hidden = true;
            items.push(Item::Note(Box::new(rest)));
            from = from.add(unit);
            *total += 1;
        }
    }
}

const VALUES: [Duration; 7] = [
    Duration::Whole,
    Duration::Half,
    Duration::Quarter,
    Duration::Eighth,
    Duration::Sixteenth,
    Duration::ThirtySecond,
    Duration::SixtyFourth,
];

/// The note value and dots of a plain duration, for rests written without a type.
fn plain_value(length: Fraction) -> Option<(Duration, u8)> {
    VALUES.into_iter().find_map(|value| {
        (0..=2u8).find_map(|dots| {
            let mut note = Note::rest(value.clone());
            note.dot_count = dots;
            (Fraction::of(&note) == length).then_some((value.clone(), dots))
        })
    })
}

fn read_type(code: &str) -> Option<Duration> {
    Some(match code {
        "b" => Duration::Breve,
        "w" => Duration::Whole,
        "h" => Duration::Half,
        "q" => Duration::Quarter,
        "e" => Duration::Eighth,
        "s" => Duration::Sixteenth,
        "t" => Duration::ThirtySecond,
        "x" => Duration::SixtyFourth,
        "y" => Duration::HundredTwentyEighth,
        _ => return None,
    })
}

fn grace_type(code: &str) -> Duration {
    match code {
        "3" => Duration::SixtyFourth,
        "4" => Duration::ThirtySecond,
        "5" => Duration::Sixteenth,
        "7" => Duration::Quarter,
        "8" => Duration::Half,
        _ => Duration::Eighth,
    }
}

/// `C5`, `Bf4`, `F##3`: step, sharps or flats, octave.
fn read_pitch(text: &str) -> Option<Pitch> {
    let mut chars = text.chars();
    let step = Step::from_char(chars.next()?)?;
    let mut alter = 0i8;
    for c in chars {
        match c {
            '#' => alter = alter.saturating_add(1),
            'f' => alter = alter.saturating_sub(1),
            '0'..='9' => {
                return (-3..=3)
                    .contains(&alter)
                    .then(|| Pitch::with_alter(step, (c as u8 - b'0') as i8, alter));
            }
            _ => return None,
        }
    }
    None
}

/// Tens: the sign (G, C, F, G an octave down); units: the line counted from the top.
fn read_clef(code: u8) -> Option<Clef> {
    let line = 6u8.checked_sub(code % 10)?;
    let (sign, octave) = match code / 10 {
        0 => ("G", 0),
        1 => ("C", 0),
        2 => ("F", 0),
        3 => ("G", -1),
        _ => return None,
    };
    Clef::from_sign(sign, Some(line), octave)
}

/// The semitones of a base-40 interval (CCARH's transposition code).
fn base40_semitones(interval: i32) -> Option<i8> {
    if !(-160..=160).contains(&interval) {
        return None;
    }
    // C is 3 in base 40; find the natural whose pitch class is within two of the target.
    let code = 3 + interval;
    let (octave, class) = ((code - 1).div_euclid(40), (code - 1).rem_euclid(40) + 1);
    let (natural, semitones) = [(3, 0), (9, 2), (15, 4), (20, 5), (26, 7), (32, 9), (38, 11)]
        .into_iter()
        .find(|(natural, _)| (class - natural).abs() <= 2)?;
    i8::try_from(12 * octave + semitones + class - natural).ok()
}
