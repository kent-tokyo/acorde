//! Figured-bass realization as music21 10.5.2's `figuredBass` package does
//! it: `FiguredBassLine(key).realize(rules, numParts, maxPitch)`, then
//! `getNumSolutions()` and `getAllPossibilityProgressions()`.
//!
//! Each bass note with its figures (`6,4`, `7`, `#6,5`, `b`) becomes a
//! segment: the figures are read as music21's `Notation` (shorthand such as
//! `6` means `6,3`, a lone accidental alters the third), turned into pitch
//! names over the bass in the key's scale, and every pitch with one of those
//! names from the bass up to the highest pitch is a candidate for each upper
//! part. A possibility is one pitch per part, highest part first and the
//! bass last. Possibilities are kept or dropped by the single-possibility
//! rules (complete chord, upper parts within an octave, no voice crossing),
//! and pairs of possibilities in neighbouring segments by the consecutive
//! rules (no voice overlap, parallel or hidden fifths and octaves, part
//! movement limits). Dominant sevenths, diminished sevenths and augmented
//! sixths that move to a fitting chord are resolved the way music21's
//! `resolution` module voices them instead.
//!
//! The order of possibilities and of the realizations follows music21, and
//! so do its quirks: the bass of a special resolution moves with the chord
//! even when the next segment's bass differs, a dominant seventh in root
//! position allows an incomplete tonic after it, and a pair of parts in
//! unison moving in parallel is not a parallel octave.
//!
//! Microtonal figure accidentals (`~`, `half-flat`) are refused, and the
//! hypophrygian mode is not offered, because music21's key signature for it
//! does not match the scale.

use crate::chord_identity::{SpelledChord, SpelledInterval, SpelledQuartet};
use crate::scale::{ConcreteScale, PitchComparison, ScaleDirection, ScaleKind};
use acorde_core::{Pitch, Step};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const STEPS: [Step; 7] = [
    Step::C,
    Step::D,
    Step::E,
    Step::F,
    Step::G,
    Step::A,
    Step::B,
];
const NATURAL_SEMITONES: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const LETTERS: [char; 7] = ['C', 'D', 'E', 'F', 'G', 'A', 'B'];

/// Why a figured-bass line could not be realized.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
#[non_exhaustive]
pub enum FiguredBassError {
    /// A figure holds more than one number and more than one modifier.
    InvalidNotation(String),
    /// A figure modifier music21 does not know, or an alteration beyond
    /// four sharps or flats.
    UnsupportedModifier(String),
    /// A modifier that maps to an accidental music21 cannot build, such as
    /// `bbbb` (five flats).
    InvalidAccidental(String),
    /// A figure number music21 cannot read as an integer, such as `6__5`.
    InvalidNumber(String),
    /// A figure that is only an extender line (`_`), which music21 cannot
    /// turn into a pitch.
    ExtenderWithoutNumber(String),
    /// A quarter-tone modifier; music21 accepts it, Acorde does not.
    MicrotonalModifier(String),
    /// A mode other than major, minor, dorian or phrygian.
    UnsupportedMode(String),
    /// The line has no bass notes.
    EmptyLine,
    /// The number of parts is zero.
    NoParts,
    /// A part-movement limit names a part the realization does not have.
    InvalidPartNumber(usize),
}

impl FiguredBassError {
    /// The music21 exception raised for the same input, when it raises one.
    pub fn music21_exception(&self) -> Option<&'static str> {
        Some(match self {
            Self::InvalidNotation(_) => "NotationException",
            Self::UnsupportedModifier(_) => "ModifierException",
            Self::InvalidAccidental(_) => "AccidentalException",
            Self::InvalidNumber(_) => "ValueError",
            Self::ExtenderWithoutNumber(_) => "TypeError",
            Self::UnsupportedMode(_) => "FiguredBassScaleException",
            Self::EmptyLine | Self::InvalidPartNumber(_) => "IndexError",
            Self::MicrotonalModifier(_) | Self::NoParts => return None,
        })
    }
}

impl std::fmt::Display for FiguredBassError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidNotation(figure) => write!(f, "invalid figure notation: {figure}"),
            Self::UnsupportedModifier(text) => write!(f, "unsupported figure modifier: {text}"),
            Self::InvalidAccidental(text) => write!(f, "{text} is not a supported accidental"),
            Self::InvalidNumber(text) => write!(f, "invalid figure number: {text}"),
            Self::ExtenderWithoutNumber(text) => {
                write!(f, "figure {text} is an extender without a number")
            }
            Self::MicrotonalModifier(text) => {
                write!(f, "microtonal figure modifier {text} is not supported")
            }
            Self::UnsupportedMode(mode) => write!(f, "unsupported figured-bass mode: {mode}"),
            Self::EmptyLine => write!(f, "no bass notes to realize"),
            Self::NoParts => write!(f, "a realization needs at least one part"),
            Self::InvalidPartNumber(part) => {
                write!(f, "part {part} is outside the realization")
            }
        }
    }
}

impl std::error::Error for FiguredBassError {}

/// The voice-leading rules of music21's `figuredBass.rules.Rules`, with its
/// defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FiguredBassRules {
    /// Every pitch name of the chord must sound.
    pub forbid_incomplete_possibilities: bool,
    /// Largest distance in semitones between any two upper parts; `None`
    /// for no limit.
    pub upper_parts_max_semitone_separation: Option<i32>,
    pub forbid_voice_crossing: bool,
    pub forbid_parallel_fifths: bool,
    pub forbid_parallel_octaves: bool,
    pub forbid_hidden_fifths: bool,
    pub forbid_hidden_octaves: bool,
    pub forbid_voice_overlap: bool,
    /// `(part, semitones)`: part 1 is the highest part (0 is the bass,
    /// as music21 indexes it); it may move at most that many semitones
    /// between segments.
    pub part_movement_limits: Vec<(usize, i32)>,
    /// Keep every upper part on the same pitch between segments
    /// (music21's `_upperPartsRemainSame`).
    pub upper_parts_remain_same: bool,
    pub resolve_dominant_seventh_properly: bool,
    pub resolve_diminished_seventh_properly: bool,
    pub resolve_augmented_sixth_properly: bool,
    /// Double the root when a diminished seventh resolves to the tonic.
    pub doubled_root_in_dim7: bool,
    /// Check the resolved chord of a special resolution against the next
    /// segment's single-possibility rules.
    pub apply_single_possib_rules_to_resolution: bool,
    pub restrict_doublings_in_italian_a6_resolution: bool,
}

impl Default for FiguredBassRules {
    fn default() -> Self {
        Self {
            forbid_incomplete_possibilities: true,
            upper_parts_max_semitone_separation: Some(12),
            forbid_voice_crossing: true,
            forbid_parallel_fifths: true,
            forbid_parallel_octaves: true,
            forbid_hidden_fifths: true,
            forbid_hidden_octaves: true,
            forbid_voice_overlap: true,
            part_movement_limits: Vec::new(),
            upper_parts_remain_same: false,
            resolve_dominant_seventh_properly: true,
            resolve_diminished_seventh_properly: true,
            resolve_augmented_sixth_properly: true,
            doubled_root_in_dim7: false,
            apply_single_possib_rules_to_resolution: false,
            restrict_doublings_in_italian_a6_resolution: true,
        }
    }
}

/// A bass note and its figures, such as `6,4` or `#6,5`; an empty string
/// is a root-position triad.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FiguredBassNote {
    pub bass: Pitch,
    pub figures: String,
}

impl FiguredBassNote {
    pub fn new(bass: Pitch, figures: impl Into<String>) -> Self {
        Self {
            bass,
            figures: figures.into(),
        }
    }
}

/// A spelled pitch with an octave, small enough to hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Fp {
    step: i32,
    alter: i32,
    octave: i32,
}

impl Fp {
    fn of(pitch: &Pitch) -> Self {
        Self {
            step: crate::chord_identity::step_index(&pitch.step),
            alter: i32::from(pitch.alter),
            octave: i32::from(pitch.octave),
        }
    }

    fn ps(self) -> i32 {
        (self.octave + 1) * 12 + NATURAL_SEMITONES[self.step as usize] + self.alter
    }

    fn same_name(self, other: Self) -> bool {
        self.step == other.step && self.alter == other.alter
    }

    fn pitch(self) -> Pitch {
        Pitch::with_alter(
            STEPS[self.step as usize].clone(),
            self.octave as i8,
            self.alter as i8,
        )
    }

    /// music21 `Pitch.transpose` by an interval given as a directed
    /// generic size and a semitone count.
    fn transpose(self, generic: i32, semitones: i32) -> Self {
        let offset = if generic > 0 {
            generic - 1
        } else {
            generic + 1
        };
        let diatonic = self.octave * 7 + self.step + offset;
        let octave = diatonic.div_euclid(7);
        let step = diatonic.rem_euclid(7);
        let natural = (octave + 1) * 12 + NATURAL_SEMITONES[step as usize];
        Self {
            step,
            alter: self.ps() + semitones - natural,
            octave,
        }
    }
}

fn name_of(step: i32, alter: i32) -> String {
    let accidental = if alter >= 0 { "#" } else { "-" };
    format!(
        "{}{}",
        LETTERS[step as usize],
        accidental.repeat(alter.unsigned_abs() as usize)
    )
}

/// One figure of a notation column: its number (`None` when only an
/// accidental is written) and modifier text.
#[derive(Debug, Clone, PartialEq)]
enum FigureNumber {
    Missing,
    Extender,
    Value(u64),
}

/// music21 `Accidental.set(name)`: the alteration, or `None` for a name it
/// does not know. Quarter tones are an error.
fn accidental_alter(text: &str) -> Option<Result<i32, FiguredBassError>> {
    let name = text.to_lowercase();
    let alter = match name.as_str() {
        "natural" | "n" => 0,
        "sharp" | "#" | "is" => 1,
        "double-sharp" | "##" | "isis" => 2,
        "flat" | "-" | "es" | "b" => -1,
        "double-flat" | "--" | "eses" => -2,
        "triple-sharp" | "###" | "isisis" => 3,
        "quadruple-sharp" | "####" | "isisisis" => 4,
        "triple-flat" | "---" | "eseses" => -3,
        "quadruple-flat" | "----" | "eseseses" => -4,
        "half-sharp"
        | "~"
        | "quarter-sharp"
        | "ih"
        | "semisharp"
        | "one-and-a-half-sharp"
        | "#~"
        | "three-quarter-sharp"
        | "three-quarters-sharp"
        | "isih"
        | "sesquisharp"
        | "half-flat"
        | "`"
        | "quarter-flat"
        | "eh"
        | "semiflat"
        | "one-and-a-half-flat"
        | "-`"
        | "three-quarter-flat"
        | "three-quarters-flat"
        | "eseh"
        | "sesquiflat" => {
            return Some(Err(FiguredBassError::MicrotonalModifier(text.to_string())));
        }
        _ => return None,
    };
    Some(Ok(alter))
}

/// music21 `figuredBass.notation.specialModifiers`.
fn special_modifier(text: &str) -> Option<&'static str> {
    Some(match text {
        "+" | "\\" | "\u{266f}" | "\u{20e5}" | "\u{338}" => "#",
        "/" | "b" => "-",
        "bb" => "--",
        "bbb" => "---",
        "bbbb" => "-----",
        "++" => "##",
        "+++" => "###",
        "++++" => "####",
        "\u{266e}" => "n",
        "\u{266d}" => "b",
        "\u{1d12a}" => "##",
        "\u{1d12b}" => "--",
        _ => return None,
    })
}

/// music21 `Modifier(modifierString).accidental` as an alteration.
fn modifier_alter(text: Option<&str>) -> Result<Option<i32>, FiguredBassError> {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if let Some(alter) = accidental_alter(text) {
        return alter.map(Some);
    }
    let Some(replacement) = special_modifier(text) else {
        return Err(FiguredBassError::UnsupportedModifier(text.to_string()));
    };
    match accidental_alter(replacement) {
        Some(alter) => alter.map(Some),
        None => Err(FiguredBassError::InvalidAccidental(replacement.to_string())),
    }
}

/// Python's `int(text)` for a run of digits and underscores.
fn python_int(text: &str) -> Result<u64, FiguredBassError> {
    let trimmed = text.trim();
    let valid = !trimmed.is_empty()
        && !trimmed.starts_with('_')
        && !trimmed.ends_with('_')
        && !trimmed.contains("__");
    if !valid {
        return Err(FiguredBassError::InvalidNumber(text.to_string()));
    }
    let digits: String = trimmed.chars().filter(|c| *c != '_').collect();
    Ok(digits.parse::<u64>().unwrap_or(u64::MAX))
}

/// Runs of characters that do (`true`) or do not belong to `[0-9_]`.
fn runs(text: &str, digits: bool) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (index, c) in text.char_indices() {
        let member = c.is_ascii_digit() || c == '_';
        match (member == digits, start) {
            (true, None) => start = Some(index),
            (false, Some(s)) => {
                out.push(&text[s..index]);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(&text[s..]);
    }
    out
}

/// Stands for a figure written without a number in the shorthand table.
const MISSING: u64 = u64::MAX - 1;

/// music21 `Notation(notationColumn)`: the expanded numbers with the
/// alteration of each.
fn parse_notation(column: &str) -> Result<Vec<(FigureNumber, Option<i32>)>, FiguredBassError> {
    let mut numbers = Vec::new();
    let mut modifiers: Vec<Option<String>> = Vec::new();
    for figure in column.split(',') {
        let figure = figure.trim();
        let m1 = runs(figure, true);
        let m2 = runs(figure, false);
        if m1.len() > 1 && m2.len() > 1 {
            return Err(FiguredBassError::InvalidNotation(figure.to_string()));
        }
        let number = match m1.first() {
            None => FigureNumber::Missing,
            Some(_) if m1.contains(&"_") => FigureNumber::Extender,
            Some(first) => {
                let stripped = if first.contains('_') {
                    first.trim_matches('_')
                } else {
                    first
                };
                FigureNumber::Value(python_int(stripped)?)
            }
        };
        numbers.push(number);
        modifiers.push(m2.first().map(|m| m.trim().to_string()));
    }
    let shorthand: Option<&[u64]> = {
        let key: Vec<Option<u64>> = numbers
            .iter()
            .map(|n| match n {
                FigureNumber::Missing => Some(MISSING),
                FigureNumber::Value(v) => Some(*v),
                FigureNumber::Extender => None,
            })
            .collect();
        match key.as_slice() {
            [Some(MISSING)] | [Some(5)] => Some(&[5, 3]),
            [Some(6)] => Some(&[6, 3]),
            [Some(7)] => Some(&[7, 5, 3]),
            [Some(9)] => Some(&[9, 7, 5, 3]),
            [Some(11)] => Some(&[11, 9, 7, 5, 3]),
            [Some(13)] => Some(&[13, 11, 9, 7, 5, 3]),
            [Some(6), Some(5)] => Some(&[6, 5, 3]),
            [Some(4), Some(3)] => Some(&[6, 4, 3]),
            [Some(4), Some(2)] | [Some(2)] => Some(&[6, 4, 2]),
            _ => None,
        }
    };
    let filled: Vec<FigureNumber> = numbers
        .into_iter()
        .map(|n| match n {
            FigureNumber::Missing => FigureNumber::Value(3),
            other => other,
        })
        .collect();
    let (numbers, modifiers) = match shorthand {
        Some(expanded) => {
            let mods = expanded
                .iter()
                .map(|value| {
                    filled
                        .iter()
                        .position(|n| *n == FigureNumber::Value(*value))
                        .and_then(|index| modifiers[index].clone())
                })
                .collect::<Vec<_>>();
            let nums = expanded
                .iter()
                .map(|v| FigureNumber::Value(*v))
                .collect::<Vec<_>>();
            (nums, mods)
        }
        None => (filled, modifiers),
    };
    let mut out = Vec::new();
    for (number, modifier) in numbers.into_iter().zip(&modifiers) {
        out.push((number, modifier_alter(modifier.as_deref())?));
    }
    // music21 also builds a Modifier for every figure as written; those are
    // the same strings, so they raise nothing new.
    Ok(out)
}

/// The scale used for the pitch names of a key (music21's
/// `FiguredBassScale`).
struct FbScale {
    scale: ConcreteScale,
    /// Alteration of each step in the key signature.
    signature: [i32; 7],
}

impl FbScale {
    fn new(tonic: &Pitch, mode: ScaleKind) -> Result<Self, FiguredBassError> {
        if !matches!(
            mode,
            ScaleKind::Major | ScaleKind::Minor | ScaleKind::Dorian | ScaleKind::Phrygian
        ) {
            return Err(FiguredBassError::UnsupportedMode(mode.name().to_string()));
        }
        let mut tonic = tonic.clone();
        tonic.octave = 4;
        let scale = ConcreteScale::new(mode, tonic);
        let mut signature = [0; 7];
        for pitch in scale.pitches(None, None, None).unwrap_or_default() {
            let fp = Fp::of(&pitch);
            signature[fp.step as usize] = fp.alter;
        }
        Ok(Self { scale, signature })
    }

    fn degree(&self, step: i32, alter: i32) -> Option<i32> {
        let pitch = Fp {
            step,
            alter,
            octave: 4,
        }
        .pitch();
        self.scale
            .scale_degree_from_pitch(&pitch, ScaleDirection::Ascending, PitchComparison::Name)
            .ok()
            .flatten()
    }

    fn name_of_degree(&self, degree: i32) -> Option<(i32, i32)> {
        let degree = if degree == 0 { 7 } else { degree };
        let pitch = self
            .scale
            .pitch_from_degree(degree, ScaleDirection::Ascending, true)
            .ok()
            .flatten()?;
        let fp = Fp::of(&pitch);
        Some((fp.step, fp.alter))
    }

    /// music21 `getPitchNames(bassPitch, notationString)`: the bass name
    /// first, then the figures from the last to the first.
    fn pitch_names(
        &self,
        bass: Fp,
        notation: &[(FigureNumber, Option<i32>)],
        figures: &str,
    ) -> Result<Vec<(i32, i32)>, FiguredBassError> {
        let degree = match self.degree(bass.step, bass.alter) {
            Some(degree) => degree,
            None => self
                .degree(bass.step, self.signature[bass.step as usize])
                .ok_or_else(|| FiguredBassError::ExtenderWithoutNumber(figures.to_string()))?,
        };
        let mut names = Vec::new();
        for (number, alter) in notation {
            let FigureNumber::Value(number) = number else {
                return Err(FiguredBassError::ExtenderWithoutNumber(figures.to_string()));
            };
            let pitch_degree = (degree + (number % 7) as i32 - 1).rem_euclid(7);
            let (step, sample_alter) = self
                .name_of_degree(pitch_degree)
                .ok_or_else(|| FiguredBassError::ExtenderWithoutNumber(figures.to_string()))?;
            let alter = match alter {
                None => sample_alter,
                Some(0) => 0,
                Some(modifier) if sample_alter == 0 => *modifier,
                Some(modifier) => {
                    let sum = sample_alter + modifier;
                    if sum.abs() > 4 {
                        return Err(FiguredBassError::UnsupportedModifier(figures.to_string()));
                    }
                    sum
                }
            };
            names.push((step, alter));
        }
        names.push((bass.step, bass.alter));
        names.reverse();
        Ok(names)
    }
}

type Possib = Vec<Fp>;

/// A chord-level view of a segment for the special-resolution tests.
struct ChordView {
    chord: SpelledChord,
}

impl ChordView {
    fn new(pitches: &[Fp]) -> Self {
        Self {
            chord: SpelledChord::new(pitches.iter().map(|p| p.pitch()).collect()),
        }
    }

    fn root(&self) -> Option<Fp> {
        self.chord.root().map(Fp::of)
    }

    fn bass(&self) -> Option<Fp> {
        self.chord.bass().map(Fp::of)
    }

    fn step(&self, step: i32) -> Option<Fp> {
        self.chord.chord_step(step).map(Fp::of)
    }

    fn inversion(&self) -> Option<u8> {
        self.chord.inversion()
    }

    fn is_major_triad(&self) -> bool {
        self.chord.is_major_triad()
    }

    fn is_minor_triad(&self) -> bool {
        self.chord.is_minor_triad()
    }

    fn is_augmented_sixth(&self) -> bool {
        self.chord.is_italian_augmented_sixth(false)
            || self.chord.is_french_augmented_sixth(false)
            || self.chord.is_german_augmented_sixth(false)
            || self.chord.is_swiss_augmented_sixth(false)
    }

    /// `[bass, root, third, fifth, seventh]`.
    fn seventh_info(&self) -> [Option<Fp>; 5] {
        [
            self.bass(),
            self.root(),
            self.step(3),
            self.step(5),
            self.step(7),
        ]
    }
}

struct Segment {
    bass: Fp,
    names: Vec<(i32, i32)>,
    pitches: Vec<Fp>,
    rules: FiguredBassRules,
    chord: ChordView,
}

/// music21 `segment.getPitches`: pitches with the given names from the
/// bass up to the highest pitch, sorted by sound (stable).
fn candidate_pitches(names: &[(i32, i32)], bass: Fp, max: Fp) -> Vec<Fp> {
    let mut out = Vec::new();
    for &(step, alter) in names {
        for octave in 0..=max.octave {
            let p = Fp {
                step,
                alter,
                octave,
            };
            if bass.ps() > p.ps() || p.ps() > max.ps() {
                continue;
            }
            out.push(p);
        }
    }
    out.sort_by_key(|p| p.ps());
    out
}

fn is_incomplete(possib: &[Fp], names: &[(i32, i32)]) -> bool {
    names
        .iter()
        .any(|&(step, alter)| !possib.iter().any(|p| p.step == step && p.alter == alter))
}

fn upper_parts_within_limit(possib: &[Fp], limit: Option<i32>) -> bool {
    let Some(limit) = limit else {
        return true;
    };
    let upper = &possib[..possib.len().saturating_sub(1)];
    for (i, a) in upper.iter().enumerate() {
        for b in &upper[i + 1..] {
            if (a.ps() - b.ps()).abs() > limit {
                return false;
            }
        }
    }
    true
}

fn voice_crossing(possib: &[Fp]) -> bool {
    possib
        .iter()
        .enumerate()
        .any(|(i, a)| possib[i + 1..].iter().any(|b| a.ps() < b.ps()))
}

fn quartet(lower_a: Fp, lower_b: Fp, higher_a: Fp, higher_b: Fp) -> SpelledQuartet {
    SpelledQuartet::new(
        lower_a.pitch(),
        lower_b.pitch(),
        higher_a.pitch(),
        higher_b.pitch(),
    )
}

fn parallel_intervals(a: &[Fp], b: &[Fp], residue: i32, fifths: bool) -> bool {
    for i in 0..a.len() {
        for j in i + 1..a.len() {
            if (a[i].ps() - a[j].ps()).abs() % 12 != residue
                || (b[i].ps() - b[j].ps()).abs() % 12 != residue
            {
                continue;
            }
            let q = quartet(a[j], b[j], a[i], b[i]);
            if if fifths {
                q.parallel_fifth()
            } else {
                q.parallel_octave()
            } {
                return true;
            }
        }
    }
    false
}

fn hidden_interval(a: &[Fp], b: &[Fp], residue: i32, fifth: bool) -> bool {
    let last = a.len() - 1;
    if (b[0].ps() - b[last].ps()).abs() % 12 != residue {
        return false;
    }
    let q = quartet(a[last], b[last], a[0], b[0]);
    if fifth {
        q.hidden_fifth()
    } else {
        q.hidden_octave()
    }
}

fn voice_overlap(a: &[Fp], b: &[Fp]) -> bool {
    for i in 0..a.len() {
        for j in i + 1..a.len() {
            if b[j].ps() > a[i].ps() || b[i].ps() < a[j].ps() {
                return true;
            }
        }
    }
    false
}

fn directed_simple_name(from: Fp, to: Fp) -> String {
    SpelledInterval::between(&from.pitch(), &to.pitch()).directed_simple_name()
}

/// music21 `possibility.couldBeItalianA6Resolution`.
fn could_be_italian_resolution(a: &[Fp], b: &[Fp], info: [Option<Fp>; 4], restrict: bool) -> bool {
    let [bass, root, third, fifth] = info;
    let named = |p: Fp, q: Option<Fp>| q.is_some_and(|q| q.same_name(p));
    let mut root_resolved = false;
    for (&pa, &pb) in a.iter().zip(b) {
        if named(pa, fifth) {
            if pa == pb {
                continue;
            }
            if (pa.ps() - pb.ps()).abs() > 4 {
                return false;
            }
            if !["M3", "m3", "M2", "m-2"].contains(&directed_simple_name(pa, pb).as_str()) {
                return false;
            }
        } else if named(pa, bass) && Some(pa) == bass {
            if pa.ps() - pb.ps() != 1 || directed_simple_name(pa, pb) != "m-2" {
                return false;
            }
        } else if named(pa, root) {
            if root_resolved && restrict {
                return false;
            }
            if pb.ps() - pa.ps() != 1 || directed_simple_name(pa, pb) != "m2" {
                return false;
            }
            root_resolved = true;
        } else if named(pa, third) {
            if restrict {
                return false;
            }
            if pa.ps() - pb.ps() != 1 || directed_simple_name(pa, pb) != "m-2" {
                return false;
            }
        }
    }
    true
}

impl Segment {
    fn single_ok(&self, possib: &[Fp]) -> bool {
        if self.rules.forbid_incomplete_possibilities && is_incomplete(possib, &self.names) {
            return false;
        }
        if !upper_parts_within_limit(possib, self.rules.upper_parts_max_semitone_separation) {
            return false;
        }
        !(self.rules.forbid_voice_crossing && voice_crossing(possib))
    }

    /// music21 `allCorrectSinglePossibilities` in `itertools.product` order.
    fn correct_single(&self, parts: usize) -> Vec<Possib> {
        let upper = parts.saturating_sub(1);
        let n = self.pitches.len();
        let mut out = Vec::new();
        if upper > 0 && n == 0 {
            return out;
        }
        let mut index = vec![0usize; upper];
        loop {
            let mut possib: Possib = index.iter().map(|&i| self.pitches[i]).collect();
            possib.push(self.bass);
            if self.single_ok(&possib) {
                out.push(possib);
            }
            let mut position = upper;
            loop {
                if position == 0 {
                    return out;
                }
                position -= 1;
                index[position] += 1;
                if index[position] < n {
                    break;
                }
                index[position] = 0;
            }
        }
    }

    fn consecutive_ok(&self, a: &[Fp], b: &[Fp], italian: Option<[Option<Fp>; 4]>) -> bool {
        let rules = &self.rules;
        if rules.upper_parts_remain_same && a[..a.len() - 1] != b[..b.len() - 1] {
            return false;
        }
        if rules.forbid_voice_overlap && voice_overlap(a, b) {
            return false;
        }
        for &(part, limit) in &rules.part_movement_limits {
            // music21 indexes `possib[part - 1]`, so part 0 is the bass.
            let index = if part == 0 { a.len() - 1 } else { part - 1 };
            if (b[index].ps() - a[index].ps()).abs() > limit {
                return false;
            }
        }
        if rules.forbid_parallel_fifths && parallel_intervals(a, b, 7, true) {
            return false;
        }
        if rules.forbid_parallel_octaves && parallel_intervals(a, b, 0, false) {
            return false;
        }
        if rules.forbid_hidden_fifths && hidden_interval(a, b, 7, true) {
            return false;
        }
        if rules.forbid_hidden_octaves && hidden_interval(a, b, 0, false) {
            return false;
        }
        italian.is_none_or(|info| {
            could_be_italian_resolution(
                a,
                b,
                info,
                rules.restrict_doublings_in_italian_a6_resolution,
            )
        })
    }
}

/// Which voicing rule a special resolution applies to each chord member.
#[derive(Debug, Clone, Copy)]
enum Resolution {
    DominantToMajorTonic(bool),
    DominantToMinorTonic(bool),
    DominantToMajorSubmediant,
    DominantToMinorSubmediant,
    DominantToMajorSubdominant,
    DominantToMinorSubdominant,
    DiminishedToMajorTonic(bool),
    DiminishedToMinorTonic(bool),
    DiminishedToMajorSubdominant,
    DiminishedToMinorSubdominant,
    AugmentedSixthToDominant(u8),
    AugmentedSixthToMajorTonic(u8),
    AugmentedSixthToMinorTonic(u8),
}

const P1: (i32, i32) = (1, 0);
const D1: (i32, i32) = (1, -1);
const A1: (i32, i32) = (1, 1);
const MIN2: (i32, i32) = (2, 1);
const MAJ2: (i32, i32) = (2, 2);
const DOWN_MIN2: (i32, i32) = (-2, -1);
const DOWN_MAJ2: (i32, i32) = (-2, -2);
const D2: (i32, i32) = (2, 0);
const P4: (i32, i32) = (4, 5);

impl Resolution {
    /// music21 `resolution._resolvePitches`: the first matching rule moves
    /// each pitch; unmatched pitches stay.
    fn resolve(self, possib: &[Fp], info: &[Option<Fp>; 5]) -> Possib {
        let [bass, root, third, fifth, seventh] = *info;
        let is = |p: Fp, q: Option<Fp>| q.is_some_and(|q| q.same_name(p));
        possib
            .iter()
            .map(|&p| {
                let rule: Option<(i32, i32)> = match self {
                    Self::DominantToMajorTonic(v43) | Self::DominantToMinorTonic(v43) => {
                        let minor = matches!(self, Self::DominantToMinorTonic(_));
                        if is(p, root) && Some(p) == bass {
                            Some(P4)
                        } else if is(p, third) {
                            Some(MIN2)
                        } else if is(p, fifth) && v43 {
                            Some(if minor { MIN2 } else { MAJ2 })
                        } else if is(p, fifth) {
                            Some(DOWN_MAJ2)
                        } else if is(p, seventh) && v43 {
                            Some(MAJ2)
                        } else if is(p, seventh) {
                            Some(if minor { DOWN_MAJ2 } else { DOWN_MIN2 })
                        } else {
                            None
                        }
                    }
                    Self::DominantToMajorSubmediant | Self::DominantToMinorSubmediant => {
                        let major = matches!(self, Self::DominantToMajorSubmediant);
                        if is(p, root) {
                            Some(if major { MIN2 } else { MAJ2 })
                        } else if is(p, third) {
                            Some(MIN2)
                        } else if is(p, fifth) {
                            Some(DOWN_MAJ2)
                        } else if is(p, seventh) {
                            Some(if major { DOWN_MAJ2 } else { DOWN_MIN2 })
                        } else {
                            None
                        }
                    }
                    Self::DominantToMajorSubdominant | Self::DominantToMinorSubdominant => {
                        let major = matches!(self, Self::DominantToMajorSubdominant);
                        if is(p, root) {
                            Some(if major { MAJ2 } else { MIN2 })
                        } else if is(p, third) {
                            Some(MIN2)
                        } else if is(p, fifth) {
                            Some(DOWN_MAJ2)
                        } else {
                            None
                        }
                    }
                    Self::DiminishedToMajorTonic(doubled)
                    | Self::DiminishedToMinorTonic(doubled) => {
                        let major = matches!(self, Self::DiminishedToMajorTonic(_));
                        if is(p, root) {
                            Some(MIN2)
                        } else if is(p, third) && doubled {
                            Some(DOWN_MAJ2)
                        } else if is(p, third) {
                            Some(if major { MAJ2 } else { MIN2 })
                        } else if is(p, fifth) {
                            Some(if major { DOWN_MIN2 } else { DOWN_MAJ2 })
                        } else if is(p, seventh) {
                            Some(DOWN_MIN2)
                        } else {
                            None
                        }
                    }
                    Self::DiminishedToMajorSubdominant | Self::DiminishedToMinorSubdominant => {
                        if is(p, root) {
                            Some(MIN2)
                        } else if is(p, third) {
                            Some(DOWN_MAJ2)
                        } else if is(p, seventh)
                            && matches!(self, Self::DiminishedToMajorSubdominant)
                        {
                            Some(A1)
                        } else {
                            None
                        }
                    }
                    Self::AugmentedSixthToDominant(kind)
                    | Self::AugmentedSixthToMajorTonic(kind)
                    | Self::AugmentedSixthToMinorTonic(kind) => {
                        let (a_bass, a_root, a_fifth, other) = if kind == 2 {
                            (bass, root, fifth, seventh)
                        } else {
                            (bass, third, seventh, root)
                        };
                        let (fifth_move, other_move) = match self {
                            Self::AugmentedSixthToDominant(_) => (
                                DOWN_MIN2,
                                match kind {
                                    3 => Some(D1),
                                    2 => Some(DOWN_MIN2),
                                    _ => None,
                                },
                            ),
                            Self::AugmentedSixthToMajorTonic(_) => (
                                P1,
                                Some(match kind {
                                    1 => MAJ2,
                                    2 => A1,
                                    _ => MIN2,
                                }),
                            ),
                            _ => (
                                P1,
                                match kind {
                                    1 => Some(MIN2),
                                    3 => Some(D2),
                                    _ => None,
                                },
                            ),
                        };
                        if is(p, a_bass) {
                            Some(DOWN_MIN2)
                        } else if is(p, a_root) {
                            Some(MIN2)
                        } else if is(p, a_fifth) {
                            Some(fifth_move)
                        } else if is(p, other) {
                            other_move
                        } else {
                            None
                        }
                    }
                };
                let (generic, semitones) = rule.unwrap_or(P1);
                p.transpose(generic, semitones)
            })
            .collect()
    }
}

fn names_equal(a: Option<Fp>, b: Fp) -> bool {
    a.is_some_and(|a| a.same_name(b))
}

/// An insertion-ordered map from a possibility to the possibilities that
/// may follow it (music21's `segment.movements` defaultdict).
#[derive(Default)]
struct Movements {
    order: Vec<Possib>,
    map: HashMap<Possib, Vec<Possib>>,
}

impl Movements {
    fn push(&mut self, a: Possib, b: Possib) {
        if let Some(list) = self.map.get_mut(&a) {
            list.push(b);
        } else {
            self.order.push(a.clone());
            self.map.insert(a, vec![b]);
        }
    }

    fn remove_empty(&mut self) {
        let map = &mut self.map;
        self.order.retain(|key| {
            let keep = map.get(key).is_some_and(|list| !list.is_empty());
            if !keep {
                map.remove(key);
            }
            keep
        });
    }

    fn get(&self, key: &Possib) -> &[Possib] {
        self.map.get(key).map_or(&[], Vec::as_slice)
    }
}

/// The result of realizing a figured-bass line: the pitch names of each
/// segment and every voicing that satisfies the rules.
pub struct FiguredBassRealization {
    names: Vec<Vec<String>>,
    single: Vec<Possib>,
    movements: Vec<Movements>,
}

impl std::fmt::Debug for FiguredBassRealization {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FiguredBassRealization")
            .field("pitch_names", &self.names)
            .field("solution_count", &self.solution_count())
            .finish()
    }
}

impl FiguredBassRealization {
    /// The pitch names of each segment, bass first, as music21's
    /// `pitchNamesInChord`.
    pub fn pitch_names(&self) -> &[Vec<String>] {
        &self.names
    }

    /// music21 `Realization.getNumSolutions()` (saturating at `u128::MAX`).
    pub fn solution_count(&self) -> u128 {
        if self.movements.is_empty() {
            return self.single.len() as u128;
        }
        let mut path: HashMap<&Possib, u128> = HashMap::new();
        for movements in self.movements.iter().rev() {
            let mut next = HashMap::new();
            for a in &movements.order {
                let list = movements.get(a);
                let value = if path.is_empty() {
                    list.len() as u128
                } else {
                    list.iter()
                        .map(|b| path.get(b).copied().unwrap_or(0))
                        .fold(0u128, u128::saturating_add)
                };
                next.insert(a, value);
            }
            path = next;
        }
        path.values().copied().fold(0u128, u128::saturating_add)
    }

    /// music21 `getAllPossibilityProgressions()`, at most `limit` of them:
    /// each progression holds one possibility per segment, and each
    /// possibility one pitch per part, highest first and the bass last.
    pub fn progressions(&self, limit: Option<usize>) -> Vec<Vec<Vec<Pitch>>> {
        let limit = limit.unwrap_or(usize::MAX);
        let mut out: Vec<Vec<Vec<Pitch>>> = Vec::new();
        let to_pitches = |path: &[&Possib]| -> Vec<Vec<Pitch>> {
            path.iter()
                .map(|p| p.iter().map(|f| f.pitch()).collect())
                .collect()
        };
        if self.movements.is_empty() {
            for possib in self.single.iter().take(limit) {
                out.push(to_pitches(&[possib]));
            }
            return out;
        }
        let mut path: Vec<&Possib> = Vec::new();
        for a in &self.movements[0].order {
            for b in self.movements[0].get(a) {
                path.clear();
                path.push(a);
                path.push(b);
                if !self.extend(&mut path, 1, limit, &mut out, &to_pitches) {
                    return out;
                }
            }
        }
        out
    }

    fn extend<'a>(
        &'a self,
        path: &mut Vec<&'a Possib>,
        level: usize,
        limit: usize,
        out: &mut Vec<Vec<Vec<Pitch>>>,
        to_pitches: &dyn Fn(&[&Possib]) -> Vec<Vec<Pitch>>,
    ) -> bool {
        if out.len() >= limit {
            return false;
        }
        if level == self.movements.len() {
            out.push(to_pitches(path));
            return out.len() < limit;
        }
        let last = path[path.len() - 1];
        for next in self.movements[level].get(last) {
            path.push(next);
            let more = self.extend(path, level + 1, limit, out, to_pitches);
            path.pop();
            if !more {
                return false;
            }
        }
        true
    }
}

/// The pitch names music21 gives a bass note with figures in a key
/// (`FiguredBassScale(tonic, mode).getPitchNames(bass, figures)`): the
/// bass name first, then the figures from the last to the first.
pub fn figured_bass_pitch_names(
    tonic: &Pitch,
    mode: ScaleKind,
    bass: &Pitch,
    figures: &str,
) -> Result<Vec<String>, FiguredBassError> {
    let scale = FbScale::new(tonic, mode)?;
    let notation = parse_notation(figures)?;
    Ok(scale
        .pitch_names(Fp::of(bass), &notation, figures)?
        .into_iter()
        .map(|(step, alter)| name_of(step, alter))
        .collect())
}

/// Realize a figured-bass line in a key as music21's
/// `FiguredBassLine(Key(tonic, mode)).realize(rules, parts, maxPitch)`.
pub fn realize_figured_bass(
    tonic: &Pitch,
    mode: ScaleKind,
    notes: &[FiguredBassNote],
    rules: &FiguredBassRules,
    parts: usize,
    max_pitch: &Pitch,
) -> Result<FiguredBassRealization, FiguredBassError> {
    let scale = FbScale::new(tonic, mode)?;
    let notations = notes
        .iter()
        .map(|note| parse_notation(&note.figures))
        .collect::<Result<Vec<_>, _>>()?;
    if notes.is_empty() {
        return Err(FiguredBassError::EmptyLine);
    }
    if parts == 0 {
        return Err(FiguredBassError::NoParts);
    }
    if let Some(&(part, _)) = rules
        .part_movement_limits
        .iter()
        .find(|(part, _)| *part > parts)
    {
        return Err(FiguredBassError::InvalidPartNumber(part));
    }
    let max = Fp::of(max_pitch);
    let mut segments = Vec::new();
    for (note, notation) in notes.iter().zip(&notations) {
        let bass = Fp::of(&note.bass);
        let names = scale.pitch_names(bass, notation, &note.figures)?;
        let pitches = candidate_pitches(&names, bass, max);
        let chord = ChordView::new(&pitches);
        segments.push(Segment {
            bass,
            names,
            pitches,
            rules: rules.clone(),
            chord,
        });
    }
    let names = segments
        .iter()
        .map(|s| s.names.iter().map(|&(st, al)| name_of(st, al)).collect())
        .collect();
    if segments.len() == 1 {
        let single = segments[0].correct_single(parts);
        return Ok(FiguredBassRealization {
            names,
            single,
            movements: Vec::new(),
        });
    }
    let mut movements = Vec::new();
    for index in 0..segments.len() - 1 {
        let (left, right) = segments.split_at_mut(index + 1);
        let pairs = consecutive_possibilities(&left[index], &mut right[0], parts, max);
        let mut map = Movements::default();
        for (a, b) in pairs {
            map.push(a, b);
        }
        movements.push(map);
    }
    trim_movements(&mut movements);
    Ok(FiguredBassRealization {
        names,
        single: Vec::new(),
        movements,
    })
}

/// music21 `_trimAllMovements`: drop moves into possibilities that lead
/// nowhere, working back from the end.
fn trim_movements(movements: &mut [Movements]) {
    let n = movements.len();
    if n < 2 {
        return;
    }
    for later in (1..n).rev() {
        movements[later].remove_empty();
        let (head, tail) = movements.split_at_mut(later);
        let keys = &tail[0].map;
        for list in head[later - 1].map.values_mut() {
            list.retain(|b| keys.contains_key(b));
        }
    }
    movements[0].remove_empty();
}

/// music21 `Segment.allCorrectConsecutivePossibilities(segmentB)`.
fn consecutive_possibilities(
    a: &Segment,
    b: &mut Segment,
    parts: usize,
    max: Fp,
) -> Vec<(Possib, Possib)> {
    if let Some((resolution, info)) = special_resolution(a, b) {
        let mut out = Vec::new();
        for possib in a.correct_single(parts) {
            let resolved = resolution.resolve(&possib, &info);
            if resolved.iter().any(|p| p.ps() > max.ps()) {
                continue;
            }
            if a.rules.apply_single_possib_rules_to_resolution && !b.single_ok(&resolved) {
                continue;
            }
            out.push((possib, resolved));
        }
        return out;
    }
    let italian = (a.rules.resolve_augmented_sixth_properly
        && a.chord.chord.is_italian_augmented_sixth(false))
    .then(|| {
        [
            a.chord.bass(),
            a.chord.root(),
            a.chord.step(3),
            a.chord.step(5),
        ]
    });
    let correct_a = a.correct_single(parts);
    let correct_b = b.correct_single(parts);
    let mut out = Vec::new();
    for pa in &correct_a {
        for pb in &correct_b {
            if a.consecutive_ok(pa, pb, italian) {
                out.push((pa.clone(), pb.clone()));
            }
        }
    }
    out
}

/// The special resolution music21 applies from `a` to `b`, if any, with
/// the `[bass, root, third, fifth, seventh]` of `a`'s chord. May allow an
/// incomplete chord in `b`, as music21 does after a root-position dominant
/// seventh.
fn special_resolution(a: &Segment, b: &mut Segment) -> Option<(Resolution, [Option<Fp>; 5])> {
    let chord = &a.chord;
    let rules = &a.rules;
    let res = &b.chord;
    let res_root = res.root()?;
    let info = chord.seventh_info();
    if rules.resolve_dominant_seventh_properly && chord.chord.is_dominant_seventh() {
        let pitches: Vec<Pitch> = a.pitches.iter().map(|p| p.pitch()).collect();
        let tonic = ConcreteScale::new(ScaleKind::Major, Pitch::new(Step::C, 4))
            .derive_ranked(&pitches, 1)
            .ok()
            .and_then(|ranked| ranked.into_iter().next())
            .map(|(_, p)| Fp::of(&p))?;
        let subdominant = tonic.transpose(4, 5);
        let major_submediant = tonic.transpose(6, 9);
        let minor_submediant = tonic.transpose(6, 8);
        let dom_second = chord.inversion() == Some(2);
        let v43 = dom_second && res.inversion() == Some(1);
        let major = res.is_major_triad();
        let minor = res.is_minor_triad();
        if chord.inversion() == Some(0) && res_root.same_name(tonic) && (major || minor) {
            b.rules.forbid_incomplete_possibilities = false;
        }
        let choice = if res_root.same_name(tonic) && major {
            Some(Resolution::DominantToMajorTonic(v43))
        } else if res_root.same_name(tonic) && minor {
            Some(Resolution::DominantToMinorTonic(v43))
        } else if res_root.same_name(major_submediant) && minor && !dom_second {
            Some(Resolution::DominantToMinorSubmediant)
        } else if res_root.same_name(minor_submediant) && major && !dom_second {
            Some(Resolution::DominantToMajorSubmediant)
        } else if res_root.same_name(subdominant) && major && !dom_second {
            Some(Resolution::DominantToMajorSubdominant)
        } else if res_root.same_name(subdominant) && minor && !dom_second {
            Some(Resolution::DominantToMinorSubdominant)
        } else {
            None
        };
        return choice.map(|r| (r, info));
    }
    if rules.resolve_diminished_seventh_properly && chord.chord.is_diminished_seventh() {
        let tonic = chord.root()?.transpose(2, 1);
        let subdominant = tonic.transpose(4, 5);
        let mut doubled = rules.doubled_root_in_dim7;
        if chord.inversion() == Some(1) {
            match res.inversion() {
                Some(0) => doubled = true,
                Some(1) => doubled = false,
                _ => {}
            }
        }
        let major = res.is_major_triad();
        let minor = res.is_minor_triad();
        let choice = if res_root.same_name(tonic) && major {
            Some(Resolution::DiminishedToMajorTonic(doubled))
        } else if res_root.same_name(tonic) && minor {
            Some(Resolution::DiminishedToMinorTonic(doubled))
        } else if res_root.same_name(subdominant) && major {
            Some(Resolution::DiminishedToMajorSubdominant)
        } else if res_root.same_name(subdominant) && minor {
            Some(Resolution::DiminishedToMinorSubdominant)
        } else {
            None
        };
        return choice.map(|r| (r, info));
    }
    if rules.resolve_augmented_sixth_properly && chord.is_augmented_sixth() {
        let kind = if chord.chord.is_italian_augmented_sixth(false) {
            return None;
        } else if chord.chord.is_french_augmented_sixth(false) {
            1
        } else if chord.chord.is_german_augmented_sixth(false) {
            2
        } else if chord.chord.is_swiss_augmented_sixth(false) {
            3
        } else {
            return None;
        };
        let tonic = chord.bass()?.transpose(3, 4);
        let dominant = tonic.transpose(5, 7);
        let second = res.inversion() == Some(2);
        let choice = if second && res_root.same_name(tonic) && res.is_major_triad() {
            Some(Resolution::AugmentedSixthToMajorTonic(kind))
        } else if second && res_root.same_name(tonic) && res.is_minor_triad() {
            Some(Resolution::AugmentedSixthToMinorTonic(kind))
        } else if names_equal(res.bass(), dominant) && res.is_major_triad() {
            Some(Resolution::AugmentedSixthToDominant(kind))
        } else {
            None
        };
        return choice.map(|r| (r, info));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scale::parse_pitch_name;

    fn p(text: &str) -> Pitch {
        parse_pitch_name(text).unwrap()
    }

    #[test]
    fn reads_shorthand_figures_like_music21() {
        let names = |bass: &str, figures: &str| {
            figured_bass_pitch_names(&p("C"), ScaleKind::Major, &p(bass), figures).unwrap()
        };
        assert_eq!(names("C3", ""), ["C", "E", "G"]);
        assert_eq!(names("E3", "6"), ["E", "G", "C"]);
        assert_eq!(names("G2", "7"), ["G", "B", "D", "F"]);
        assert_eq!(names("D3", "4,3"), ["D", "F", "G", "B"]);
        assert_eq!(names("A2", "#"), ["A", "C#", "E"]);
        assert_eq!(names("F#3", "6,5"), ["F#", "A", "C", "D"]);
        assert!(matches!(
            figured_bass_pitch_names(&p("C"), ScaleKind::Major, &p("C3"), "x"),
            Err(FiguredBassError::UnsupportedModifier(_))
        ));
        assert!(matches!(
            figured_bass_pitch_names(&p("C"), ScaleKind::Lydian, &p("C3"), ""),
            Err(FiguredBassError::UnsupportedMode(_))
        ));
    }

    #[test]
    fn realizes_a_cadence_with_a_resolved_dominant_seventh() {
        let notes = [
            FiguredBassNote::new(p("C3"), ""),
            FiguredBassNote::new(p("G2"), "7"),
            FiguredBassNote::new(p("C3"), ""),
        ];
        let realization = realize_figured_bass(
            &p("C"),
            ScaleKind::Major,
            &notes,
            &FiguredBassRules::default(),
            4,
            &p("B5"),
        )
        .unwrap();
        let count = realization.solution_count();
        assert!(count > 0);
        let all = realization.progressions(None);
        assert_eq!(all.len() as u128, count);
        assert_eq!(realization.progressions(Some(2)).len(), 2);
        assert_eq!(
            realize_figured_bass(
                &p("C"),
                ScaleKind::Major,
                &[],
                &FiguredBassRules::default(),
                4,
                &p("B5")
            )
            .unwrap_err()
            .music21_exception(),
            Some("IndexError")
        );
    }
}
