//! RomanText (`.rntxt`), the plain-text Roman numeral analysis format of
//! Tymoczko, Gotham, Cuthbert and Ariza that music21 reads and the
//! When-in-Rome corpus uses.
//!
//! [`parse_romantext`] builds the measures and chords that music21 10.5.2
//! builds (`converter.parse(..., format='romantext')`), including its
//! readings of beats (`b2.5`, `b1.66.5`, compound and `fast`/`slow` meters),
//! keys (`g:`, `Bb:`), pivot chords (`I G: IV` after a key), no-chord
//! rests (`NC`), measure copies (`m5-8 = m1-4`), gaps filled from the last
//! chord, repeat letters (`m12a`) and the pickup measure `m0`. Variant
//! measures (`m12var1`) are skipped, as music21 skips them. Chord pitches
//! come from [`roman_numeral_chord_with`], minor sixths and sevenths read
//! as `Sixth Minor` / `Seventh Minor` say (cautionary by default).
//!
//! Several music21 behaviours are kept because they shape its output: a
//! measure with no chord sets the previous chord's length to a whole bar; a
//! copied measure sets the key current at the copy on each chord, which
//! takes its pitches from the new key but keeps the figure as first read
//! (a `vi` read in a minor key stays raised, an augmented sixth read in a
//! major key loses its lowered degrees), and reads secondary numerals again;
//! a pickup cuts the last chord of the piece to no less than zero.
//!
//! [`write_romantext`] writes an analysis back as RomanText that reads back
//! to the same measures and chords, except copied chords whose pitches came
//! from such a key change.

use crate::chord_identity::{SpelledKey, pitch_name};
use crate::roman_figure::{
    Minor67Default, RomanNumeralChord, roman_numeral_chord_rekeyed, roman_numeral_chord_with,
};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

const EPSILON: f64 = 1e-9;

/// A RomanText file read the way music21 reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RomanTextAnalysis {
    /// Tagged lines other than measures (`Composer`, `Title`, `Analyst`,
    /// `Note`, `Pedal`, …) in file order, tag as written.
    pub metadata: Vec<(String, String)>,
    pub measures: Vec<RomanTextMeasure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RomanTextMeasure {
    pub number: i64,
    /// Repeat letter (`a` for `m12a`), empty when there is none.
    pub suffix: String,
    /// The meter, on the first measure after each `Time Signature` line
    /// (and on copies of such a measure).
    pub time_signature: Option<RomanTextMeter>,
    pub events: Vec<RomanTextEvent>,
    /// The meter the measure was read in (a copy keeps its source's).
    #[serde(skip)]
    meter: Option<RomanTextMeter>,
}

/// A meter as RomanText states it: `3/8`, `fast 6/8`, `slow 6/8`, `C`, `2+3/8`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RomanTextMeter {
    /// Numerator groups (`[2, 3]` for `2+3/8`); one entry otherwise.
    pub groups: Vec<u32>,
    pub denominator: u32,
    /// Quarter-note start and end of each beat in the bar.
    pub beats: Vec<(f64, f64)>,
}

impl RomanTextMeter {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        // music21 `TimeSignature.load` names two symbols.
        let text = match text.to_ascii_lowercase().as_str() {
            "common" | "c" => "4/4",
            "cut" | "allabreve" => "2/2",
            _ => text,
        };
        let (tempo, rest) = match text.split_once(char::is_whitespace) {
            Some((word, rest)) if word.eq_ignore_ascii_case("fast") => (Some(true), rest),
            Some((word, rest)) if word.eq_ignore_ascii_case("slow") => (Some(false), rest),
            _ => (None, text),
        };
        let rest = rest.trim();
        let (groups, denominator): (Vec<u32>, u32) = {
            let (numerator, denominator) = rest.split_once('/')?;
            let digits: String = denominator
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let groups = numerator
                .split('+')
                .map(|n| n.trim().parse::<u32>().ok().filter(|&n| n > 0))
                .collect::<Option<Vec<u32>>>()?;
            (groups, digits.parse().ok().filter(|&d: &u32| d > 0)?)
        };
        let unit = 4.0 / f64::from(denominator);
        let mut beats = Vec::new();
        let mut start = 0.0;
        let mut push = |length: f64| {
            beats.push((start, start + length));
            start += length;
        };
        if groups.len() > 1 {
            for &group in &groups {
                push(f64::from(group) * unit);
            }
        } else {
            let n = groups[0];
            let compound = n % 3 == 0
                && match tempo {
                    Some(fast) => fast,
                    None => n > 3 || denominator >= 8,
                };
            if compound {
                for _ in 0..n / 3 {
                    push(3.0 * unit);
                }
            } else {
                for _ in 0..n {
                    push(unit);
                }
            }
        }
        Some(Self {
            groups,
            denominator,
            beats,
        })
    }

    /// Length of a bar in quarter notes.
    pub fn bar_length(&self) -> f64 {
        self.beats.last().map_or(0.0, |b| b.1)
    }

    /// The time signature as RomanText writes it: `3/8`, `2+3/8`, with
    /// `fast` or `slow` when the beats differ from the plain reading.
    fn text(&self) -> String {
        let numerator: Vec<String> = self.groups.iter().map(u32::to_string).collect();
        let plain = format!("{}/{}", numerator.join("+"), self.denominator);
        for candidate in [
            plain.clone(),
            format!("fast {plain}"),
            format!("slow {plain}"),
        ] {
            if Self::parse(&candidate).is_some_and(|m| m.beats == self.beats) {
                return candidate;
            }
        }
        plain
    }

    /// `3/8`, `2/8+3/8`, as music21's `ratioString`.
    pub fn ratio(&self) -> String {
        let numerator: Vec<String> = self.groups.iter().map(u32::to_string).collect();
        if self.groups.len() > 1 {
            let parts: Vec<String> = numerator
                .iter()
                .map(|n| format!("{n}/{}", self.denominator))
                .collect();
            parts.join("+")
        } else {
            format!("{}/{}", numerator[0], self.denominator)
        }
    }

    /// Quarter-note offset of a beat number (1 = downbeat), as music21's
    /// `TimeSignature.getOffsetFromBeat`; 0 when the beat is past the bar.
    fn offset_of_beat(&self, beat: f64) -> f64 {
        let whole = beat.floor();
        let fraction = add_float_precision(beat - whole);
        let index = whole as i64 - 1;
        let beats = self.beats.len() as i64;
        // music21 indexes Python lists, so beat 0 reads the last beat.
        let index = if index < 0 { index + beats } else { index };
        match usize::try_from(index).ok().and_then(|i| self.beats.get(i)) {
            Some(&(start, end)) => start + (end - start) * fraction,
            None => 0.0,
        }
    }
}

/// music21 `common.addFloatPrecision`: values within 0.01 of 1/3, 2/3, 1/6
/// or 5/6 become those thirds or sixths.
fn add_float_precision(value: f64) -> f64 {
    for exact in [1.0 / 3.0, 2.0 / 3.0, 1.0 / 6.0, 5.0 / 6.0] {
        if (value - exact).abs() <= 1e-2 {
            return exact;
        }
    }
    value
}

/// Denominator of a fraction music21 builds from a beat's decimal part:
/// 3 or 6 for thirds and sixths, otherwise that of the exact binary value.
fn fraction_denominator(value: f64) -> f64 {
    for (exact, denominator) in [
        (1.0 / 3.0, 3.0),
        (2.0 / 3.0, 3.0),
        (1.0 / 6.0, 6.0),
        (5.0 / 6.0, 6.0),
    ] {
        if value == exact {
            return denominator;
        }
    }
    let mut denominator = 1.0;
    let mut scaled = value;
    while scaled.fract() != 0.0 && denominator < 2f64.powi(80) {
        scaled *= 2.0;
        denominator *= 2.0;
    }
    denominator
}

/// One chord or no-chord rest in a measure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RomanTextEvent {
    /// Quarter notes from the start of the measure.
    pub offset: f64,
    /// Length in quarter notes.
    pub length: f64,
    /// `None` for a no-chord rest (`NC`).
    pub chord: Option<RomanTextChord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RomanTextChord {
    /// The figure as written, or empty when music21 cannot read it.
    pub figure: String,
    /// `None` only for a figure that cannot be read.
    pub key: Option<SpelledKey>,
    /// The realized chord; `None` when the figure cannot be read.
    pub realized: Option<RomanNumeralChord>,
    /// The second reading of a pivot chord (`I G: IV`).
    pub pivot: Option<Box<RomanTextChord>>,
    /// Whether a key was named just before this chord.
    pub follows_key_change: bool,
    /// The key and minor-degree rules the figure was first read with.
    #[serde(skip)]
    parsed: Option<(SpelledKey, (Minor67Default, Minor67Default))>,
}

impl RomanTextChord {
    fn read(
        source: &str,
        key: &SpelledKey,
        minor67: (Minor67Default, Minor67Default),
        follows_key_change: bool,
    ) -> Self {
        match roman_numeral_chord_with(source, key, minor67.0, minor67.1) {
            Ok(realized) => Self {
                figure: realized.figure.clone(),
                key: Some(key.clone()),
                realized: Some(realized),
                pivot: None,
                follows_key_change,
                parsed: Some((key.clone(), minor67)),
            },
            Err(_) => Self {
                figure: String::new(),
                key: None,
                realized: None,
                pivot: None,
                follows_key_change,
                parsed: None,
            },
        }
    }

    /// Pitches with octaves (`C4`, `B-3`), as music21 names them.
    pub fn pitch_names(&self) -> Vec<String> {
        self.realized.as_ref().map_or_else(Vec::new, |chord| {
            chord
                .pitches
                .iter()
                .map(|p| format!("{}{}", pitch_name(p), p.octave))
                .collect()
        })
    }

    /// `G major`, `b- minor`.
    pub fn key_name(&self) -> Option<String> {
        self.key.as_ref().map(SpelledKey::name)
    }
}

/// Why a RomanText file cannot be read; music21 raises for the same files.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("RomanText line {line}: {message}")]
pub struct RomanTextError {
    /// 1-based line number, or 0 for the whole file.
    pub line: usize,
    pub message: String,
}

fn error(line: usize, message: impl Into<String>) -> RomanTextError {
    RomanTextError {
        line,
        message: message.into(),
    }
}

/// `m12`, `m3a`, `m1-4`, `m5b-6`: music21's `reMeasureTag`, matched at the
/// start. Returns the byte length of the tag.
fn measure_tag_length(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    if bytes.first() != Some(&b'm') {
        return None;
    }
    let mut i = 1;
    let digits_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return None;
    }
    while i < bytes.len() && (b'a'..=b'h').contains(&bytes[i]) {
        i += 1;
    }
    while i < bytes.len() && bytes[i] == b'-' {
        i += 1;
    }
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    while i < bytes.len() && (b'a'..=b'h').contains(&bytes[i]) {
        i += 1;
    }
    Some(i)
}

/// Measure numbers and repeat letters of `m3a` or `m1-4` (music21
/// `_getMeasureNumberData`: digits anywhere, the other characters but `m`
/// as the letter).
fn measure_numbers(tag: &str, line: usize) -> Result<Vec<(i64, String)>, RomanTextError> {
    let parts: Vec<&str> = tag.split('-').collect();
    let parts = match parts.as_slice() {
        [one] => vec![*one],
        [a, b] => vec![*a, *b],
        _ => return Err(error(line, format!("cannot read measure range {tag:?}"))),
    };
    parts
        .into_iter()
        .map(|part| {
            let digits: String = part.chars().filter(char::is_ascii_digit).collect();
            let letters: String = part
                .chars()
                .filter(|c| !c.is_ascii_digit() && *c != 'm')
                .collect();
            digits
                .parse::<i64>()
                .map(|n| (n, letters))
                .map_err(|_| error(line, format!("cannot read measure number {tag:?}")))
        })
        .collect()
}

enum Atom {
    Beat(f64),
    Key(SpelledKey),
    NoChord,
    RepeatOrOther,
    Chord(String),
}

fn key_atom(word: &str) -> Option<&str> {
    // `[A-Ga-g]+[b#]*:` or `…;:`, matched at the start of the word.
    let bytes = word.as_bytes();
    let mut i = 0;
    while i < bytes.len() && matches!(bytes[i].to_ascii_uppercase(), b'A'..=b'G') {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    while i < bytes.len() && matches!(bytes[i], b'b' | b'#') {
        i += 1;
    }
    let rest = &word[i..];
    (rest.starts_with(':') || rest.starts_with(";:")).then_some(word)
}

fn parse_beat(word: &str, line: usize) -> Result<f64, RomanTextError> {
    let bad = || error(line, format!("cannot read beat {word:?}"));
    let text = word.replace('b', "");
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() > 3 {
        return Err(bad());
    }
    let main: f64 = parts[0].parse::<u32>().map_err(|_| bad())?.into();
    let fraction = match parts.get(1) {
        Some(digits) if !digits.is_empty() => {
            add_float_precision(format!("0.{digits}").parse().map_err(|_| bad())?)
        }
        Some(_) => return Err(bad()),
        None => 0.0,
    };
    let extra = match parts.get(2) {
        Some(digits) if !digits.is_empty() => {
            let divisor: f64 = format!("0.{digits}").parse().map_err(|_| bad())?;
            divisor / fraction_denominator(fraction)
        }
        Some(_) => return Err(bad()),
        None => 0.0,
    };
    Ok(main + fraction + extra)
}

fn classify(word: &str, line: usize) -> Result<Atom, RomanTextError> {
    let bytes = word.as_bytes();
    if word == "||" || word == "(" || word == ")" {
        return Ok(Atom::RepeatOrOther);
    }
    if bytes.first() == Some(&b'b') && bytes.get(1).is_some_and(|c| b"123456789.".contains(c)) {
        return parse_beat(word, line).map(Atom::Beat);
    }
    if word.starts_with("?(") || word.starts_with("?)") {
        return Ok(Atom::RepeatOrOther);
    }
    if let Some(word) = key_atom(word) {
        let name = word.trim_end_matches([';', ':']);
        return SpelledKey::parse(name)
            .map(Atom::Key)
            .ok_or_else(|| error(line, format!("cannot read key {word:?}")));
    }
    let is_key_signature = word.strip_prefix("KS").is_some_and(|rest| {
        let rest = rest.strip_prefix('-').unwrap_or(rest);
        rest.as_bytes()
            .first()
            .is_some_and(|c| (b'0'..=b'7').contains(c))
    });
    if is_key_signature || word.starts_with("||:") || word.starts_with(":||") {
        return Ok(Atom::RepeatOrOther);
    }
    let no_chord = word.starts_with("NC")
        || word.starts_with("nc")
        || (bytes.len() >= 4 && bytes[0] == b'N' && bytes[2] == b'C');
    if no_chord {
        return Ok(Atom::NoChord);
    }
    Ok(Atom::Chord(word.to_string()))
}

/// Where the last chord or rest lives: (measure index, event index).
type EventRef = (usize, usize);

struct Translator {
    measures: Vec<RomanTextMeasure>,
    /// Zero-length `NoChord` markers per measure, by offset (music21 keeps a
    /// `harmony.NoChord` even when no rest is added).
    no_chord_markers: Vec<Vec<f64>>,
    meter: RomanTextMeter,
    meter_at_last_chord: RomanTextMeter,
    meter_pending: bool,
    last_number: i64,
    last_letter: String,
    previous: Option<EventRef>,
    key: SpelledKey,
    /// `Sixth Minor` and `Seventh Minor` settings; RomanText defaults to cautionary.
    minor67: (Minor67Default, Minor67Default),
}

impl Translator {
    fn event(&mut self, at: EventRef) -> &mut RomanTextEvent {
        &mut self.measures[at.0].events[at.1]
    }

    fn push_measure(&mut self, measure: RomanTextMeasure, markers: Vec<f64>) -> usize {
        self.measures.push(measure);
        self.no_chord_markers.push(markers);
        self.measures.len() - 1
    }

    /// A copy of the last chord over a whole bar (music21 `fillMeasureFromPreviousRn`).
    fn fill(&mut self, measure: usize) {
        if let Some(previous) = self.previous {
            let mut copy = self.event(previous).clone();
            copy.offset = 0.0;
            copy.length = self.meter_at_last_chord.bar_length();
            self.measures[measure].events.push(copy);
            self.previous = Some((measure, self.measures[measure].events.len() - 1));
        }
    }

    /// Re-reads the chords of a copied measure in the current key, as music21's
    /// `_copySingleMeasure` does.
    fn rekey(&mut self, measure: &mut RomanTextMeasure) {
        for event in &mut measure.events {
            let Some(chord) = event.chord.as_mut() else {
                continue;
            };
            if chord.follows_key_change {
                if let Some(key) = &chord.key {
                    self.key = key.clone();
                }
            } else if let Some(pivot) = &chord.pivot {
                if let Some(key) = &pivot.key {
                    self.key = key.clone();
                }
            } else if chord.key.as_ref() == Some(&self.key) {
                // music21's key setter does nothing for the key already set.
            } else if let Some((parsed_key, minor67)) = chord.parsed.clone() {
                // music21 sets the copied numeral's key, which takes its
                // pitches again without reading the figure again.
                if let Ok(realized) =
                    roman_numeral_chord_rekeyed(&chord.figure, &parsed_key, &self.key, minor67)
                {
                    chord.realized = Some(realized);
                    chord.key = Some(self.key.clone());
                }
            }
            // music21 replaces every secondary numeral with a new one read in
            // the current key, which drops its pivot.
            let secondary = chord
                .realized
                .as_ref()
                .is_some_and(|r| r.secondary_key.is_some());
            if secondary {
                let figure = chord.figure.clone();
                *chord = RomanTextChord::read(
                    &figure,
                    &self.key,
                    (Minor67Default::Quality, Minor67Default::Quality),
                    false,
                );
            }
        }
    }

    fn last_roman(&self, measure: usize) -> Option<EventRef> {
        self.measures[measure]
            .events
            .iter()
            .rposition(|e| e.chord.is_some())
            .map(|i| (measure, i))
    }

    fn copy_measures(
        &mut self,
        numbers: &[(i64, String)],
        target: &str,
        line: usize,
    ) -> Result<(), RomanTextError> {
        let target = measure_numbers(target.replace('=', "").trim(), line)?;
        let copies: Vec<usize> = if numbers.len() == 1 {
            if target.len() > 1 {
                return Err(error(line, "one measure cannot copy several"));
            }
            let index = self
                .measures
                .iter()
                .position(|m| m.number == target[0].0)
                .ok_or_else(|| error(line, format!("no measure {} to copy", target[0].0)))?;
            vec![index]
        } else {
            if target.len() == 1 {
                return Err(error(line, "a measure range cannot copy one measure"));
            }
            let (start, end) = (target[0].0, target[1].0);
            if numbers[1].0 - numbers[0].0 != end - start || numbers[0].0 < end {
                return Err(error(line, "copied ranges must match and not overlap"));
            }
            let mut indices = Vec::new();
            for (index, measure) in self.measures.iter().enumerate() {
                if (start..=end).contains(&measure.number) {
                    indices.push(index);
                }
                if measure.number == end {
                    break;
                }
            }
            if indices.is_empty() {
                return Err(error(line, "no measures to copy"));
            }
            indices
        };
        let start = target[0].0;
        for index in copies {
            let mut copy = self.measures[index].clone();
            let markers = self.no_chord_markers[index].clone();
            copy.number = if numbers.len() == 1 {
                numbers[0].0
            } else {
                numbers[0].0 + copy.number - start
            };
            self.rekey(&mut copy);
            let number = copy.number;
            let at = self.push_measure(copy, markers);
            self.last_number = number;
            if let Some(last) = self.last_roman(at) {
                self.previous = Some(last);
            }
        }
        self.last_letter = numbers[0].1.clone();
        Ok(())
    }

    fn translate_measure(
        &mut self,
        numbers: &[(i64, String)],
        data: &str,
        line: usize,
    ) -> Result<(), RomanTextError> {
        let mut measure = RomanTextMeasure {
            number: numbers[0].0,
            suffix: numbers[0].1.clone(),
            time_signature: None,
            events: Vec::new(),
            meter: Some(self.meter.clone()),
        };
        self.last_number = numbers[0].0;
        self.last_letter = numbers[0].1.clone();
        if self.meter_pending {
            measure.time_signature = Some(self.meter.clone());
            self.meter_pending = false;
        }
        let at = self.push_measure(measure, Vec::new());
        let mut offset = 0.0;
        let mut previous_in_measure: Option<usize> = None;
        let mut pivot_possible = false;
        let mut follows_key_change = false;
        for word in data.split(' ') {
            let word = word.trim();
            if word.is_empty() {
                continue;
            }
            if word == "=" {
                break;
            }
            match classify(word, line)? {
                Atom::Key(key) => {
                    self.key = key;
                    follows_key_change = true;
                }
                Atom::Beat(beat) => {
                    let new_offset = self.meter.offset_of_beat(beat);
                    if previous_in_measure.is_none()
                        && new_offset > 0.0
                        && let Some(previous) = self.previous
                    {
                        let mut first = self.event(previous).clone();
                        first.offset = 0.0;
                        first.length = new_offset;
                        self.measures[at].events.insert(0, first);
                        self.previous = Some((at, 0));
                        previous_in_measure = Some(0);
                    }
                    pivot_possible = false;
                    offset = new_offset;
                }
                Atom::NoChord => {
                    self.meter_at_last_chord = self.meter.clone();
                    self.no_chord_markers[at].push(offset);
                    if !pivot_possible {
                        self.close_previous(at, previous_in_measure, offset, line)?;
                        self.measures[at].events.push(RomanTextEvent {
                            offset,
                            length: 1.0,
                            chord: None,
                        });
                        let index = self.measures[at].events.len() - 1;
                        previous_in_measure = Some(index);
                        self.previous = Some((at, index));
                    }
                }
                Atom::Chord(source) => {
                    self.meter_at_last_chord = self.meter.clone();
                    let chord =
                        RomanTextChord::read(&source, &self.key, self.minor67, follows_key_change);
                    follows_key_change = false;
                    if pivot_possible {
                        if let Some(index) = previous_in_measure
                            && let Some(previous) = self.measures[at].events[index].chord.as_mut()
                        {
                            previous.pivot = Some(Box::new(chord));
                        }
                        pivot_possible = false;
                    } else {
                        self.close_previous(at, previous_in_measure, offset, line)?;
                        self.measures[at].events.push(RomanTextEvent {
                            offset,
                            length: 1.0,
                            chord: Some(chord),
                        });
                        let index = self.measures[at].events.len() - 1;
                        previous_in_measure = Some(index);
                        self.previous = Some((at, index));
                        pivot_possible = true;
                    }
                }
                Atom::RepeatOrOther => {}
            }
        }
        // music21 stretches the last chord to the bar line, even when it
        // belongs to an earlier measure.
        let bar = self.meter.bar_length();
        let previous = self
            .previous
            .ok_or_else(|| error(line, "a measure before any chord"))?;
        self.event(previous).length = bar - offset;
        let highest = self.highest_time(at);
        if highest == 0.0 {
            self.fill(at);
        }
        Ok(())
    }

    /// The previous chord of the measure ends where the next one starts.
    fn close_previous(
        &mut self,
        at: usize,
        previous_in_measure: Option<usize>,
        offset: f64,
        line: usize,
    ) -> Result<(), RomanTextError> {
        if let Some(index) = previous_in_measure {
            let event = &mut self.measures[at].events[index];
            let length = offset - event.offset;
            if length <= 0.0 {
                return Err(error(line, "too many chords in this measure"));
            }
            event.length = length;
        }
        Ok(())
    }

    /// music21 `Measure.highestTime` over the chords, rests and no-chord markers.
    fn highest_time(&self, at: usize) -> f64 {
        self.measures[at]
            .events
            .iter()
            .map(|e| e.offset + e.length)
            .chain(self.no_chord_markers[at].iter().copied())
            .fold(0.0, f64::max)
    }

    /// music21 `fixPickupMeasure`: a measure 0 whose first chord is not on
    /// the downbeat starts at that chord, and the last chord of the piece
    /// gives the pickup's length back.
    fn fix_pickup(&mut self) {
        let Some(m0) = self.measures.iter().position(|m| m.number == 0) else {
            return;
        };
        let first = self.measures[m0]
            .events
            .iter()
            .filter(|e| e.chord.is_some())
            .map(|e| e.offset)
            .chain(self.no_chord_markers[m0].iter().copied())
            .fold(f64::INFINITY, f64::min);
        if !first.is_finite() || first == 0.0 {
            return;
        }
        let padding = first;
        for event in &mut self.measures[m0].events {
            if event.offset >= padding - EPSILON {
                event.offset -= padding;
            }
        }
        for marker in &mut self.no_chord_markers[m0] {
            if *marker >= padding - EPSILON {
                *marker -= padding;
            }
        }
        let last = self.measures.len() - 1;
        if last == m0 {
            return;
        }
        let highest = self.highest_time(last);
        // The last Roman numeral or no-chord marker; a marker has no length.
        let last_roman = self.measures[last]
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| e.chord.is_some())
            .map(|(i, e)| (e.offset, Some(i)))
            .chain(self.no_chord_markers[last].iter().map(|&o| (o, None)))
            .fold(
                None,
                |best: Option<(f64, Option<usize>)>, item| match best {
                    Some(b) if b.0 > item.0 => Some(b),
                    _ => Some(item),
                },
            );
        if let Some((_, Some(index))) = last_roman {
            let event = &mut self.measures[last].events[index];
            if event.length > padding {
                // A negative length becomes a zero duration when music21
                // copies the stream.
                event.length = (event.length - (highest - padding)).max(0.0);
            }
        }
    }
}

/// Reads a RomanText file as music21 10.5.2 does.
pub fn parse_romantext(text: &str) -> Result<RomanTextAnalysis, RomanTextError> {
    // music21 reads files with universal newlines: a lone `\r` ends a line too.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let body_start = lines
        .iter()
        .position(|line| measure_tag_length(line.trim()).is_some())
        .ok_or_else(|| error(0, "no measure line (m1 …) in the file"))?;
    let mut translator = Translator {
        measures: Vec::new(),
        no_chord_markers: Vec::new(),
        meter: RomanTextMeter::parse("4/4").expect("4/4 parses"),
        meter_at_last_chord: RomanTextMeter::parse("4/4").expect("4/4 parses"),
        meter_pending: true,
        last_number: 0,
        last_letter: String::new(),
        previous: None,
        key: SpelledKey::parse("C").expect("C parses"),
        minor67: (Minor67Default::Cautionary, Minor67Default::Cautionary),
    };
    let mut metadata = Vec::new();
    for (index, raw) in lines.iter().enumerate() {
        let line_number = index + 1;
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let tag_length = if index >= body_start {
            measure_tag_length(line)
        } else {
            None
        };
        let Some(tag_length) = tag_length else {
            let (tag, data) = match line.split_once(':') {
                Some((tag, data)) => (tag.trim(), data.trim()),
                None => ("", line),
            };
            let lower = tag.to_ascii_lowercase();
            if lower == "timesignature" || lower == "time signature" {
                if let Some(meter) = RomanTextMeter::parse(data) {
                    translator.meter = meter;
                    translator.meter_pending = true;
                }
            } else if matches!(
                lower.as_str(),
                "sixthminor" | "sixth minor" | "seventhminor" | "seventh minor"
            ) {
                let sixth = lower.starts_with("sixth");
                let rule = match data.to_ascii_lowercase().as_str() {
                    "flat" => Minor67Default::Flat,
                    "sharp" => Minor67Default::Sharp,
                    "quality" => Minor67Default::Quality,
                    "courtesy" | "cautionary" => Minor67Default::Cautionary,
                    "harmonic" if sixth => Minor67Default::Flat,
                    "harmonic" => Minor67Default::Sharp,
                    _ => {
                        return Err(error(line_number, format!("cannot read {tag}: {data}")));
                    }
                };
                if sixth {
                    translator.minor67.0 = rule;
                } else {
                    translator.minor67.1 = rule;
                }
            }
            metadata.push((tag.to_string(), data.to_string()));
            continue;
        };
        let numbers = measure_numbers(line[..tag_length].trim(), line_number)?;
        let mut data = line[tag_length..].trim();
        if let Some(rest) = data.strip_prefix("var")
            && rest.starts_with(|c: char| c.is_ascii_digit() || c.is_ascii_uppercase())
        {
            continue;
        }
        let is_copy = data.starts_with('=');
        if numbers[0].0 > translator.last_number + 1 && translator.previous.is_some() {
            for number in translator.last_number + 1..numbers[0].0 {
                let measure = RomanTextMeasure {
                    number,
                    suffix: translator.last_letter.clone(),
                    time_signature: None,
                    events: Vec::new(),
                    meter: Some(translator.meter_at_last_chord.clone()),
                };
                let at = translator.push_measure(measure, Vec::new());
                translator.fill(at);
            }
            translator.last_number = numbers[0].0 - 1;
            translator.last_letter = numbers[0].1.clone();
        }
        if numbers.len() > 1 || is_copy {
            translator.copy_measures(&numbers, data, line_number)?;
        } else {
            data = data.trim();
            translator.translate_measure(&numbers, data, line_number)?;
        }
    }
    translator.fix_pickup();
    Ok(RomanTextAnalysis {
        metadata,
        measures: translator.measures,
    })
}

/// Writes an analysis as RomanText: its metadata, a `Time Signature` line
/// before each measure that states one, and in each measure the beat of
/// every chord after the first (`b2.5`), the key whenever it changes
/// (`G:`), the figure, and a pivot's second reading after its key.
pub fn write_romantext(analysis: &RomanTextAnalysis) -> String {
    let mut out = String::new();
    let mut header_done = false;
    for (tag, data) in &analysis.metadata {
        if tag.eq_ignore_ascii_case("time signature") || tag.eq_ignore_ascii_case("timesignature") {
            continue;
        }
        if tag.is_empty() {
            let _ = writeln!(out, "{data}");
        } else {
            let _ = writeln!(out, "{tag}: {data}");
        }
    }
    let mut meter = RomanTextMeter::parse("4/4").expect("4/4 parses");
    let mut key: Option<SpelledKey> = None;
    let mut pickup = false;
    let mut previous_end = 0.0;
    let mut previous_bar = f64::INFINITY;
    let last_measure = analysis.measures.len().saturating_sub(1);
    for (measure_index, measure) in analysis.measures.iter().enumerate() {
        let read_in = measure.meter.as_ref().or(measure.time_signature.as_ref());
        if let Some(stated) = read_in
            && (stated != &meter || measure.time_signature.is_some() || !header_done)
        {
            meter = stated.clone();
            let _ = writeln!(out, "Time Signature: {}", meter.text());
        } else if !header_done {
            let _ = writeln!(out, "Time Signature: {}", meter.text());
        }
        header_done = true;
        let mut line = format!("m{}{}", measure.number, measure.suffix);
        // A measure with no chord stretches the chord before it over a whole
        // bar and repeats it; that chord now runs past its own bar.
        let stretched =
            measure_index > 0 && previous_end > previous_bar + EPSILON && measure.events.len() == 1;
        previous_end = measure.events.last().map_or(0.0, |e| e.offset + e.length);
        if stretched {
            previous_bar = meter.bar_length();
            let _ = writeln!(out, "{line}");
            continue;
        }
        // music21 moves a pickup's chords to the start of measure 0; put
        // them back on their beats.
        let shift = if measure.number == 0 {
            let end = measure
                .events
                .iter()
                .map(|e| e.offset + e.length)
                .fold(0.0, f64::max);
            (meter.bar_length() - end).max(0.0)
        } else {
            0.0
        };
        pickup |= shift > EPSILON;
        for (index, event) in measure.events.iter().enumerate() {
            let offset = event.offset + shift;
            if index > 0 || offset > EPSILON {
                let _ = write!(line, " {}", beat_label(&meter, offset));
            }
            match &event.chord {
                None => line.push_str(" NC"),
                Some(chord) => {
                    write_chord(&mut line, chord, &mut key);
                    if let Some(pivot) = &chord.pivot {
                        write_chord(&mut line, pivot, &mut key);
                    }
                }
            }
        }
        previous_bar = meter.bar_length();
        // The last chord lasts to the end of the bar from the last beat
        // named, which may come after the chord (`m7 V b2`).
        if let Some(last) = measure.events.last()
            && !(pickup && measure_index == last_measure)
        {
            let from = meter.bar_length() - last.length;
            if from >= -EPSILON && (from - (last.offset + shift)).abs() > EPSILON {
                let _ = write!(line, " {}", beat_label(&meter, from));
            }
        }
        let _ = writeln!(out, "{line}");
    }
    out
}

fn write_chord(line: &mut String, chord: &RomanTextChord, key: &mut Option<SpelledKey>) {
    if let Some(chord_key) = &chord.key
        && key.as_ref() != Some(chord_key)
    {
        let tonic = pitch_name(&chord_key.tonic).replace('-', "b");
        let tonic = if chord_key.minor {
            tonic.to_lowercase()
        } else {
            tonic
        };
        let _ = write!(line, " {tonic}:");
        *key = Some(chord_key.clone());
    }
    let _ = write!(line, " {}", chord.figure);
}

/// The beat label of an offset: `b2`, `b2.5`, `b1.33`, `b1.67`.
fn beat_label(meter: &RomanTextMeter, offset: f64) -> String {
    let (index, &(start, end)) = meter
        .beats
        .iter()
        .enumerate()
        .rev()
        .find(|(_, beat)| beat.0 <= offset + EPSILON)
        .unwrap_or((0, &(0.0, 1.0)));
    let mut fraction = (offset - start) / (end - start);
    let mut whole = index as i64 + 1;
    if fraction > 1.0 - 1e-6 {
        whole += 1;
        fraction = 0.0;
    }
    if fraction < 1e-6 {
        return format!("b{whole}");
    }
    // Thirds and sixths as music21's `addFloatPrecision` reads them back.
    for (exact, text) in [
        (1.0 / 3.0, "33"),
        (2.0 / 3.0, "67"),
        (1.0 / 6.0, "17"),
        (5.0 / 6.0, "83"),
    ] {
        if (fraction - exact).abs() < 1e-6 {
            return format!("b{whole}.{text}");
        }
    }
    let text = format!("{fraction:.6}");
    format!("b{whole}.{}", text[2..].trim_end_matches('0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Offset, length, figure (`NC` for a rest) and key name.
    type Row = (f64, f64, String, Option<String>);

    fn summary(analysis: &RomanTextAnalysis) -> Vec<(i64, Vec<Row>)> {
        analysis
            .measures
            .iter()
            .map(|m| {
                (
                    m.number,
                    m.events
                        .iter()
                        .map(|e| {
                            let chord = e.chord.as_ref();
                            (
                                e.offset,
                                e.length,
                                chord.map_or("NC".into(), |c| c.figure.clone()),
                                chord.and_then(RomanTextChord::key_name),
                            )
                        })
                        .collect(),
                )
            })
            .collect()
    }

    /// music21 10.5.2 output for the same text (see the module docs for
    /// the empty-measure and copy behaviours it shows).
    #[test]
    fn reads_beats_keys_copies_gaps_and_no_chords_as_music21_does() {
        let text = "Time Signature: 4/4\nm1 C: I b3 I6\nm2 b3 G: V\nm3\nm4 = m2\nm6 I b2 NC b3 V\nm7 b2.5 I b4.33 V";
        let analysis = parse_romantext(text).unwrap();
        let g = Some("G major".to_string());
        let c = Some("C major".to_string());
        let rows = summary(&analysis);
        assert_eq!(
            rows[0].1,
            vec![
                (0.0, 2.0, "I".into(), c.clone()),
                (2.0, 2.0, "I6".into(), c.clone())
            ]
        );
        assert_eq!(
            rows[1].1,
            vec![
                (0.0, 2.0, "I6".into(), c.clone()),
                (2.0, 4.0, "V".into(), g.clone())
            ]
        );
        assert_eq!(rows[2].1, vec![(0.0, 4.0, "V".into(), g.clone())]);
        // The copy re-reads I6 in G.
        assert_eq!(
            rows[3].1,
            vec![
                (0.0, 2.0, "I6".into(), g.clone()),
                (2.0, 4.0, "V".into(), g.clone())
            ]
        );
        assert_eq!(rows[4], (5, vec![(0.0, 4.0, "V".into(), g.clone())]));
        assert_eq!(
            rows[5].1,
            vec![
                (0.0, 1.0, "I".into(), g.clone()),
                (1.0, 1.0, "NC".into(), None),
                (2.0, 2.0, "V".into(), g.clone())
            ]
        );
        let m7 = &rows[6].1;
        assert_eq!((m7[0].0, m7[0].1), (0.0, 1.5));
        assert!((m7[1].1 - 11.0 / 6.0).abs() < 1e-12);
        assert!((m7[2].0 - 10.0 / 3.0).abs() < 1e-12 && (m7[2].1 - 2.0 / 3.0).abs() < 1e-12);
        let pitches = analysis.measures[1].events[1]
            .chord
            .as_ref()
            .unwrap()
            .pitch_names();
        assert_eq!(pitches, vec!["D5", "F#5", "A5"]);
    }

    #[test]
    fn pivot_chords_pickups_and_compound_meters() {
        let text = "Title: test\nTime Signature: 6/8\nm0 b2 D: I\nm1 V b2 I G: IV\nm2 V b2.5 I";
        let analysis = parse_romantext(text).unwrap();
        let m0 = &analysis.measures[0];
        assert_eq!((m0.events[0].offset, m0.events[0].length), (0.0, 1.5));
        let pivot = analysis.measures[1].events[1].chord.as_ref().unwrap();
        assert_eq!(pivot.figure, "I");
        let second = pivot.pivot.as_ref().unwrap();
        assert_eq!(
            (second.figure.as_str(), second.key_name().unwrap().as_str()),
            ("IV", "G major")
        );
        // b2.5 in 6/8 is halfway through the second dotted quarter.
        let last = &analysis.measures[2].events[1];
        assert_eq!((last.offset, last.length), (2.25, 0.75));
        assert_eq!(
            analysis.metadata[0],
            ("Title".to_string(), "test".to_string())
        );
        // A last chord longer than the pickup gives the pickup's length back.
        let analysis = parse_romantext("Time Signature: 6/8\nm0 b2 D: I\nm1 V b2 I\nm2 V").unwrap();
        assert_eq!(analysis.measures[2].events[0].length, 1.5);
    }

    #[test]
    fn written_romantext_reads_back_the_same() {
        let text = "Composer: Someone\nTime Signature: 3/4\nm1 g: i b2 V6 b3 i\nm2 Bb: V7 b2.5 I G: IV\nm3 NC b2 I\nTime Signature: 6/8\nm4 V b2 I";
        let analysis = parse_romantext(text).unwrap();
        let written = write_romantext(&analysis);
        assert_eq!(
            summary(&parse_romantext(&written).unwrap()),
            summary(&analysis)
        );
    }

    #[test]
    fn meters_follow_music21_beat_groups() {
        let beats = |s: &str| RomanTextMeter::parse(s).unwrap().beats;
        assert_eq!(beats("3/8"), vec![(0.0, 1.5)]);
        assert_eq!(beats("slow 3/8").len(), 3);
        assert_eq!(beats("fast 3/4"), vec![(0.0, 3.0)]);
        assert_eq!(beats("2+3/8"), vec![(0.0, 1.0), (1.0, 2.5)]);
        assert_eq!(beats("C").len(), 4);
        assert_eq!(beats("4/4?").len(), 4);
        assert!(RomanTextMeter::parse("C|").is_none());
        assert!(parse_romantext("Title: no measures").is_err());
    }

    /// music21 10.5.2: a copied numeral keeps its first reading of the minor
    /// sixth degree and takes its pitches from the new key as it is.
    #[test]
    fn copies_keep_their_first_reading_as_music21_does() {
        let text = "Time Signature: Cut\nm0 b2 c: i\nm1 vi b2 Fr43\nm2 C: vi b2 Ger65\nm3 = m1\nm4 c: i\nm5 = m2\nm6 b1.5 I6 b2 V\n";
        let analysis = parse_romantext(text).unwrap();
        let meter = analysis.measures[0].time_signature.as_ref().unwrap();
        assert_eq!((meter.groups.clone(), meter.denominator), (vec![2], 2));
        let pitches = |m: usize, e: usize| {
            analysis.measures[m].events[e]
                .chord
                .as_ref()
                .unwrap()
                .pitch_names()
        };
        assert_eq!(pitches(1, 0), ["A4", "C5", "E5"]);
        assert_eq!(pitches(3, 0), ["A#4", "C#5", "E#5"]);
        assert_eq!(pitches(3, 1), ["A4", "C5", "D5", "F#5"]);
        // The key already set leaves the copy as it was.
        assert_eq!(pitches(5, 1), ["A-4", "C5", "E-5", "F#5"]);
    }

    /// music21 10.5.2 cuts the last chord of a piece with a pickup to a zero
    /// length when it is shorter than the cut.
    #[test]
    fn a_pickup_cuts_the_last_chord_to_no_less_than_zero() {
        let analysis =
            parse_romantext("Time Signature: 2/4\nm0 b1.5 A: I\nm1 V b1.5 I6 b2 V\n").unwrap();
        let lengths: Vec<f64> = analysis.measures[1]
            .events
            .iter()
            .map(|e| e.length)
            .collect();
        assert_eq!(lengths, [0.5, 0.5, 0.0]);
    }
}
