//! Spelled-chord identification with music21 10.5.2 semantics: root, bass,
//! chord steps, inversion, quality, triad/seventh/augmented-sixth tests and
//! `commonName`, plus spelled interval names.
//!
//! Every function here is checked against music21 on generated and Bach
//! chorale chords (test `chord_identity_music21`).

use crate::chord_names_table::COMMON_NAMES;
use crate::set_theory::PitchClassSet;
use acorde_core::{Pitch, Step};
use serde::{Deserialize, Serialize};

const ORDINALS: [&str; 23] = [
    "Zeroth",
    "Unison",
    "Second",
    "Third",
    "Fourth",
    "Fifth",
    "Sixth",
    "Seventh",
    "Octave",
    "Ninth",
    "Tenth",
    "Eleventh",
    "Twelfth",
    "Thirteenth",
    "Fourteenth",
    "Double-octave",
    "Sixteenth",
    "Seventeenth",
    "Eighteenth",
    "Nineteenth",
    "Twentieth",
    "Twenty-first",
    "Triple-octave",
];

const INVERSION_ORDINALS: [&str; 7] = [
    "Zeroth", "First", "Second", "Third", "Fourth", "Fifth", "Sixth",
];

pub(crate) fn step_index(step: &Step) -> i32 {
    match step {
        Step::C => 0,
        Step::D => 1,
        Step::E => 2,
        Step::F => 3,
        Step::G => 4,
        Step::A => 5,
        Step::B => 6,
    }
}

pub(crate) fn diatonic_number(pitch: &Pitch) -> i32 {
    i32::from(pitch.octave) * 7 + step_index(&pitch.step) + 1
}

pub(crate) fn semitone(pitch: &Pitch) -> i32 {
    i32::from(pitch.to_midi())
}

pub(crate) fn pitch_class(pitch: &Pitch) -> i32 {
    semitone(pitch).rem_euclid(12)
}

/// music21 pitch name such as `C#`, `B-` or `E--`.
pub fn pitch_name(pitch: &Pitch) -> String {
    let letter = ["C", "D", "E", "F", "G", "A", "B"][step_index(&pitch.step) as usize];
    let accidental = if pitch.alter >= 0 { "#" } else { "-" };
    format!(
        "{letter}{}",
        accidental.repeat(pitch.alter.unsigned_abs() as usize)
    )
}

fn ordinal(number: i32) -> String {
    if let Some(name) = usize::try_from(number).ok().and_then(|n| ORDINALS.get(n)) {
        return (*name).to_string();
    }
    let suffix = match (number % 10, number % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{number}{suffix}")
}

/// A spelled interval between two pitches, named as music21 names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpelledInterval {
    /// Directed generic size: 1 for a unison, 3 for an ascending third,
    /// -3 for a descending third.
    pub generic: i32,
    /// Directed size in semitones.
    pub semitones: i32,
}

impl SpelledInterval {
    pub fn between(from: &Pitch, to: &Pitch) -> Self {
        let steps = diatonic_number(to) - diatonic_number(from);
        let generic = if steps >= 0 { steps + 1 } else { steps - 1 };
        Self {
            generic,
            semitones: semitone(to) - semitone(from),
        }
    }

    fn undirected(self) -> i32 {
        self.generic.abs()
    }

    fn simple_undirected(self) -> i32 {
        (self.undirected() - 1) % 7 + 1
    }

    fn semi_simple_undirected(self) -> i32 {
        let simple = self.simple_undirected();
        if self.undirected() >= 8 && simple == 1 {
            8
        } else {
            simple
        }
    }

    fn descending(self) -> bool {
        self.generic < 0
    }

    /// Whether music21 can name the interval's specifier; it raises
    /// `IntervalException` otherwise. music21 looks the specifier up in a
    /// list by offset, and Python's negative indexes let large negative
    /// offsets wrap around instead of failing.
    pub(crate) fn has_specifier(self) -> bool {
        let undirected = self.undirected();
        let simple = self.simple_undirected();
        let generic_direction = if undirected == 1 {
            0
        } else {
            self.generic.signum()
        };
        let chromatic_direction = self.semitones.signum();
        let these = if generic_direction != chromatic_direction
            && generic_direction != 0
            && chromatic_direction != 0
        {
            -self.semitones.abs()
        } else if undirected == 1 {
            self.semitones
        } else {
            self.semitones.abs()
        };
        let normal = [0, 2, 4, 5, 7, 9, 11][(simple - 1) as usize] + 12 * ((undirected - 1) / 7);
        let offset = these - normal;
        if matches!(simple, 1 | 4 | 5) {
            (-13..=4).contains(&offset)
        } else {
            (-15..=4).contains(&offset)
        }
    }

    /// Distance of the specifier from perfect or major: 0 for P/M, -1 for m,
    /// and so on. Perfect intervals use offsets 0, ±1 (A/d), ±2 (AA/dd).
    fn specifier(self) -> (&'static str, &'static str) {
        let simple = self.simple_undirected();
        let directed = if self.generic == 1 {
            self.semitones
        } else if self.descending() {
            -self.semitones
        } else {
            self.semitones
        };
        let octaves = (self.undirected() - 1) / 7;
        let simple_semitones = directed - 12 * octaves;
        let perfect = matches!(simple, 1 | 4 | 5);
        let base = [0, 0, 2, 4, 5, 7, 9, 11][simple as usize];
        let offset = simple_semitones - base;
        const AUG: [(&str, &str); 4] = [
            ("A", "Augmented"),
            ("AA", "Doubly-Augmented"),
            ("AAA", "Triply-Augmented"),
            ("AAAA", "Quadruply-Augmented"),
        ];
        const DIM: [(&str, &str); 4] = [
            ("d", "Diminished"),
            ("dd", "Doubly-Diminished"),
            ("ddd", "Triply-Diminished"),
            ("dddd", "Quadruply-Diminished"),
        ];
        let pick = |table: [(&'static str, &'static str); 4], index: i32| {
            table[(index.clamp(1, 4) - 1) as usize]
        };
        if perfect {
            match offset {
                0 => ("P", "Perfect"),
                o if o > 0 => pick(AUG, o),
                o => pick(DIM, -o),
            }
        } else {
            match offset {
                0 => ("M", "Major"),
                -1 => ("m", "Minor"),
                o if o > 0 => pick(AUG, o),
                o => pick(DIM, -o - 1),
            }
        }
    }

    /// `Major Third`, `Perfect Double-octave`, `Major Tenth`.
    pub fn nice_name(self) -> String {
        format!("{} {}", self.specifier().1, ordinal(self.undirected()))
    }

    /// Octaves removed, except that octaves stay octaves: `Perfect Octave`.
    pub fn semi_simple_nice_name(self) -> String {
        format!(
            "{} {}",
            self.specifier().1,
            ordinal(self.semi_simple_undirected())
        )
    }

    /// `M3`, `M-3` for a descending third, `P1` for any octave.
    pub fn directed_simple_name(self) -> String {
        let simple = self.simple_undirected();
        let sign = if self.descending() && simple > 1 {
            "-"
        } else {
            ""
        };
        format!("{}{sign}{simple}", self.specifier().0)
    }
}

/// Chord quality as music21's `Chord.quality`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ChordQuality {
    Major,
    Minor,
    Diminished,
    Augmented,
    Other,
}

/// A group of spelled pitches, in the given order, with music21's chord
/// identification rules.
#[derive(Debug, Clone, PartialEq)]
pub struct SpelledChord {
    pitches: Vec<Pitch>,
}

impl SpelledChord {
    pub fn new(pitches: Vec<Pitch>) -> Self {
        Self { pitches }
    }

    pub fn pitches(&self) -> &[Pitch] {
        &self.pitches
    }

    fn pitch_class_set(&self) -> PitchClassSet {
        PitchClassSet::from_pitch_classes(self.pitches.iter().map(pitch_class))
    }

    fn distinct_names(&self) -> usize {
        let mut names: Vec<String> = self.pitches.iter().map(pitch_name).collect();
        names.sort();
        names.dedup();
        names.len()
    }

    /// Number of distinct pitch classes.
    pub fn pitch_class_cardinality(&self) -> usize {
        self.pitch_class_set().cardinality()
    }

    /// Forte name with A/B (`3-11B`), as music21's `forteClass`.
    pub fn forte_class(&self) -> Option<String> {
        self.pitch_class_set()
            .set_class()
            .map(|class| class.forte_name())
    }

    /// True when one pitch class is spelled two ways (C# and D-).
    pub fn has_any_enharmonic_spelled_pitches(&self) -> bool {
        self.pitch_class_cardinality() != self.distinct_names()
    }

    /// The written-lowest pitch: lowest staff position, then lowest sound.
    pub fn bass(&self) -> Option<&Pitch> {
        let mut lowest: Option<&Pitch> = None;
        for pitch in &self.pitches {
            lowest = Some(match lowest {
                None => pitch,
                Some(current) => {
                    let (a, b) = (diatonic_number(current), diatonic_number(pitch));
                    if a < b || (a == b && semitone(current) <= semitone(pitch)) {
                        current
                    } else {
                        pitch
                    }
                }
            });
        }
        lowest
    }

    /// music21's `root()`: a pitch with perfectly stacked thirds above it if
    /// one exists, otherwise the pitch with the best weighted count of
    /// diatonic 3rds, 5ths, 7ths, 9ths, 11ths and 13ths above it.
    pub fn root(&self) -> Option<&Pitch> {
        let mut distinct: Vec<&Pitch> = Vec::new();
        for pitch in &self.pitches {
            if !distinct.iter().any(|p| p.step == pitch.step) {
                distinct.push(pitch);
            }
        }
        match distinct.len() {
            0 => return None,
            1 => return self.pitches.first(),
            7 => return self.bass(),
            _ => {}
        }
        let mut steps: Vec<(i32, &Pitch)> =
            distinct.iter().map(|p| (step_index(&p.step), *p)).collect();
        steps.sort_by_key(|(step, _)| *step);
        let count = steps.len();
        for start in 0..count {
            let mut last = steps[start].0;
            let stacked = (start + 1..start + count).all(|index| {
                let next = steps[index % count].0;
                let ok = matches!(next - last, 2 | -5);
                last = next;
                ok
            });
            if stacked {
                return Some(steps[start].1);
            }
        }
        let present: Vec<i32> = steps.iter().map(|(step, _)| *step).collect();
        let mut best: Option<(f64, &Pitch)> = None;
        for pitch in &distinct {
            let step = step_index(&pitch.step);
            let score: f64 = [3, 5, 7, 2, 4, 6]
                .iter()
                .enumerate()
                .filter(|(_, chord_step)| present.contains(&((step + **chord_step - 1) % 7)))
                .map(|(index, _)| 1.0 / (index as f64 + 6.0))
                .sum();
            if best.is_none_or(|(top, _)| score > top) {
                best = Some((score, pitch));
            }
        }
        best.map(|(_, pitch)| pitch)
    }

    /// The first pitch that is the given chord step (3 = third) above the root.
    pub fn chord_step(&self, step: i32) -> Option<&Pitch> {
        let step = if step >= 8 { step - 7 } else { step };
        let root = diatonic_number(self.root()?);
        self.pitches
            .iter()
            .find(|p| (diatonic_number(p) - root).rem_euclid(7) + 1 == step)
    }

    pub fn third(&self) -> Option<&Pitch> {
        self.chord_step(3)
    }

    pub fn fifth(&self) -> Option<&Pitch> {
        self.chord_step(5)
    }

    pub fn seventh(&self) -> Option<&Pitch> {
        self.chord_step(7)
    }

    /// Semitones (mod 12) from the root up to the given chord step.
    pub fn semitones_from_chord_step(&self, step: i32) -> Option<i32> {
        let root = self.root()?;
        self.chord_step(step)
            .map(|p| (semitone(p) - semitone(root)).rem_euclid(12))
    }

    fn has_repeated_chord_step(&self, step: i32) -> bool {
        let Some(root) = self.root() else {
            return false;
        };
        let Some(first) = self.semitones_from_chord_step(step) else {
            return false;
        };
        self.pitches.iter().any(|p| {
            (diatonic_number(p) - diatonic_number(root)).rem_euclid(7) + 1 == step
                && (semitone(p) - semitone(root)).rem_euclid(12) != first
        })
    }

    /// 0 for root position, 1 for first inversion, up to 6; `None` when the
    /// bass is not a chord step that names an inversion.
    pub fn inversion(&self) -> Option<u8> {
        let root = self.root()?;
        let bass = self.bass()?;
        let generic = (step_index(&root.step) - step_index(&bass.step)).rem_euclid(7) + 1;
        match generic {
            1 => Some(0),
            6 => Some(1),
            4 => Some(2),
            2 => Some(3),
            7 => Some(4),
            5 => Some(5),
            3 => Some(6),
            _ => None,
        }
    }

    /// `Root Position`, `First Inversion`, or `Unknown Position`.
    pub fn inversion_name(&self) -> String {
        match self.inversion() {
            None => "Unknown Position".to_string(),
            Some(0) => "Root Position".to_string(),
            Some(n) => format!("{} Inversion", INVERSION_ORDINALS[n as usize]),
        }
    }

    pub fn quality(&self) -> ChordQuality {
        let Some(third) = self.semitones_from_chord_step(3) else {
            return ChordQuality::Other;
        };
        if self.has_repeated_chord_step(1) || self.has_repeated_chord_step(3) {
            return ChordQuality::Other;
        }
        let Some(fifth) = self.semitones_from_chord_step(5) else {
            return match third {
                4 => ChordQuality::Major,
                3 => ChordQuality::Minor,
                _ => ChordQuality::Other,
            };
        };
        if self.has_repeated_chord_step(5) {
            return ChordQuality::Other;
        }
        match (third, fifth) {
            (4, 7) => ChordQuality::Major,
            (3, 7) => ChordQuality::Minor,
            (4, 8) => ChordQuality::Augmented,
            (3, 6) => ChordQuality::Diminished,
            _ => ChordQuality::Other,
        }
    }

    pub fn is_triad(&self) -> bool {
        self.distinct_names() == 3 && self.third().is_some() && self.fifth().is_some()
    }

    pub fn is_seventh(&self) -> bool {
        self.distinct_names() == 4
            && self.third().is_some()
            && self.fifth().is_some()
            && self.seventh().is_some()
    }

    pub fn is_ninth(&self) -> bool {
        self.distinct_names() == 5
            && self.third().is_some()
            && self.fifth().is_some()
            && self.seventh().is_some()
            && self.chord_step(2).is_some()
    }

    fn check_triad(&self, forte: &str, third: i32, fifth: i32) -> bool {
        if self.forte_class().as_deref() != Some(forte)
            || !self.is_triad()
            || self.has_any_enharmonic_spelled_pitches()
        {
            return false;
        }
        let (Some(root), Some(t), Some(f)) = (self.root(), self.third(), self.fifth()) else {
            return false;
        };
        (pitch_class(t) - pitch_class(root)).rem_euclid(12) == third
            && (pitch_class(f) - pitch_class(root)).rem_euclid(12) == fifth
    }

    pub fn is_major_triad(&self) -> bool {
        self.check_triad("3-11B", 4, 7)
    }

    pub fn is_minor_triad(&self) -> bool {
        self.check_triad("3-11A", 3, 7)
    }

    pub fn is_diminished_triad(&self) -> bool {
        self.check_triad("3-10", 3, 6)
    }

    pub fn is_augmented_triad(&self) -> bool {
        self.check_triad("3-12", 4, 8)
    }

    pub(crate) fn is_seventh_of_type(&self, allowed: [i32; 4]) -> bool {
        if !self.is_seventh() {
            return false;
        }
        let Some(root) = self.root() else {
            return false;
        };
        self.pitches
            .iter()
            .all(|p| allowed.contains(&(semitone(p) - semitone(root)).rem_euclid(12)))
    }

    pub fn is_dominant_seventh(&self) -> bool {
        self.is_seventh_of_type([0, 4, 7, 10])
    }

    pub fn is_diminished_seventh(&self) -> bool {
        self.is_seventh_of_type([0, 3, 6, 9])
    }

    pub fn is_half_diminished_seventh(&self) -> bool {
        self.is_seventh_of_type([0, 3, 6, 10])
    }

    fn augmented_sixth(
        &self,
        forte: &str,
        required_inversion: u8,
        any_inversion: bool,
        checks: &[[&str; 2]],
    ) -> bool {
        if self.forte_class().as_deref() != Some(forte) || self.has_any_enharmonic_spelled_pitches()
        {
            return false;
        }
        if !any_inversion && self.inversion() != Some(required_inversion) {
            return false;
        }
        let Some(root) = self.root() else {
            return false;
        };
        for (check, step) in checks.iter().zip([3, 5, 7]) {
            let Some(pitch) = self.chord_step(step) else {
                return false;
            };
            let name = SpelledInterval::between(root, pitch).directed_simple_name();
            if !check.contains(&name.as_str()) {
                return false;
            }
        }
        true
    }

    pub fn is_italian_augmented_sixth(&self, any_inversion: bool) -> bool {
        self.augmented_sixth("3-8A", 1, any_inversion, &[["d3", "A-6"], ["d5", "A-4"]])
    }

    pub fn is_french_augmented_sixth(&self, any_inversion: bool) -> bool {
        self.augmented_sixth(
            "4-25",
            2,
            any_inversion,
            &[["M3", "m-6"], ["d5", "A-4"], ["m7", "M-2"]],
        )
    }

    pub fn is_german_augmented_sixth(&self, any_inversion: bool) -> bool {
        self.augmented_sixth(
            "4-27B",
            1,
            any_inversion,
            &[["d3", "A-6"], ["d5", "A-4"], ["d7", "A-2"]],
        )
    }

    pub fn is_swiss_augmented_sixth(&self, any_inversion: bool) -> bool {
        self.augmented_sixth(
            "4-27B",
            2,
            any_inversion,
            &[["m3", "M-6"], ["dd5", "AA-4"], ["d7", "A-2"]],
        )
    }

    fn is_seventh_with_stacked_fifths(&self) -> bool {
        if !self.is_seventh() {
            return false;
        }
        let names: Vec<String> = self.pitches.iter().map(pitch_name).collect();
        let fifth_above = |pitch: &Pitch| pitch_name(&transpose_perfect_fifth(pitch));
        let (Some(root), Some(third)) = (self.root(), self.third()) else {
            return false;
        };
        names.contains(&fifth_above(root)) && names.contains(&fifth_above(third))
    }

    fn is_major_or_minor_ninth(&self) -> bool {
        self.is_ninth()
    }

    /// music21's `commonName`.
    pub fn common_name(&self) -> String {
        if self.pitches.iter().any(|p| p.microtone_cents != 0) {
            return "microtonal chord".to_string();
        }
        let cardinality = self.pitch_class_cardinality();
        if cardinality == 0 {
            return "empty chord".to_string();
        }
        let distinct_semitones = {
            let mut s: Vec<i32> = self.pitches.iter().map(semitone).collect();
            s.sort_unstable();
            s.dedup();
            s.len()
        };
        if cardinality == 1 {
            if self.pitches.len() == 1 {
                return "note".to_string();
            }
            if self.distinct_names() == 1 {
                return match distinct_semitones {
                    1 => "unison".to_string(),
                    2 => SpelledInterval::between(&self.pitches[0], &self.pitches[1]).nice_name(),
                    _ => "multiple octaves".to_string(),
                };
            }
            return if distinct_semitones == 1 {
                "enharmonic unison".to_string()
            } else {
                "enharmonic octaves".to_string()
            };
        }
        if cardinality == 2 {
            let first = &self.pitches[0];
            let second = self
                .pitches
                .iter()
                .find(|p| pitch_class(p) != pitch_class(first))
                .expect("two pitch classes");
            let relevant = SpelledInterval::between(first, second);
            if self.distinct_names() > 2 {
                let simple = relevant.semitones.abs() % 12;
                let plural = if simple != 1 { "s" } else { "" };
                return format!("{simple} semitone{plural}");
            }
            if distinct_semitones > 2 {
                return format!("{} with octave doublings", relevant.semi_simple_nice_name());
            }
            return SpelledInterval::between(&self.pitches[0], &self.pitches[1]).nice_name();
        }
        let Some(forte) = self.forte_class() else {
            return "empty chord".to_string();
        };
        let names = COMMON_NAMES
            .iter()
            .find(|(name, _)| *name == forte)
            .map(|(_, names)| *names)
            .unwrap_or(&[]);
        let first = names.first().copied().unwrap_or("");
        let in_inversion =
            |name: &str| format!("{name} in {}", self.inversion_name().to_lowercase());
        let enharmonic = |name: &str| format!("enharmonic equivalent to {name}");
        match forte.as_str() {
            "4-27B" => {
                if self.is_dominant_seventh() {
                    first.to_string()
                } else if self.is_german_augmented_sixth(false) {
                    names[2].to_string()
                } else if self.is_german_augmented_sixth(true) {
                    in_inversion(names[2])
                } else if self.is_swiss_augmented_sixth(false) {
                    names[3].to_string()
                } else if self.is_swiss_augmented_sixth(true) {
                    in_inversion(names[3])
                } else {
                    format!("enharmonic to {first}")
                }
            }
            "4-25" => {
                if self.is_french_augmented_sixth(false) {
                    names[1].to_string()
                } else if self.is_french_augmented_sixth(true) {
                    in_inversion(names[1])
                } else {
                    first.to_string()
                }
            }
            "3-8A" => {
                if self.is_italian_augmented_sixth(false) {
                    names[1].to_string()
                } else if self.is_italian_augmented_sixth(true) {
                    in_inversion(names[1])
                } else {
                    first.to_string()
                }
            }
            "4-20" | "4-26" => {
                if self.is_seventh_with_stacked_fifths() {
                    first.to_string()
                } else {
                    enharmonic(first)
                }
            }
            other => {
                let test = match other {
                    "3-11A" => Some(self.is_minor_triad()),
                    "3-11B" => Some(self.is_major_triad()),
                    "3-10" => Some(self.is_diminished_triad()),
                    "3-12" => Some(self.is_augmented_triad()),
                    "4-27A" => Some(self.is_half_diminished_seventh()),
                    "4-28" => Some(self.is_diminished_seventh()),
                    "5-27A" | "5-27B" | "5-34" => Some(self.is_major_or_minor_ninth()),
                    _ => None,
                };
                match test {
                    Some(true) => first.to_string(),
                    Some(false) => enharmonic(first),
                    None if names.is_empty() => format!("forte class {forte}"),
                    None => first.to_string(),
                }
            }
        }
    }

    /// music21's `pitchedCommonName`, such as `C-major triad` or
    /// `Major Third above C`.
    pub fn pitched_common_name(&self) -> String {
        let name = self.common_name();
        if name == "empty chord" {
            return name;
        }
        if name == "note" || name == "unison" {
            return pitch_name(&self.pitches[0]);
        }
        let flat = |pitch: &Pitch| pitch_name(pitch).replace('-', "b");
        if self.pitch_class_cardinality() <= 2
            || name.contains("enharmonic")
            || name.contains("forte class")
            || name.contains(" semitone")
        {
            let bass = self.bass().map(flat).unwrap_or_default();
            format!("{name} above {bass}")
        } else {
            let root = self
                .root()
                .or(self.pitches.first())
                .map(flat)
                .unwrap_or_default();
            format!("{root}-{name}")
        }
    }
}

fn transpose_perfect_fifth(pitch: &Pitch) -> Pitch {
    let index = step_index(&pitch.step) + 4;
    let step = [
        Step::C,
        Step::D,
        Step::E,
        Step::F,
        Step::G,
        Step::A,
        Step::B,
    ][(index % 7) as usize]
        .clone();
    let octave = pitch.octave + i8::try_from(index / 7).unwrap_or(0);
    let mut out = Pitch::new(step, octave);
    let natural = semitone(&out);
    out.alter = i8::try_from(semitone(pitch) + 7 - natural).unwrap_or(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_parse_and_round_trip() {
        for name in ["C major", "f# minor", "B- major", "e- minor"] {
            assert_eq!(SpelledKey::parse(name).unwrap().name(), name);
        }
        assert_eq!(SpelledKey::parse("Bb major").unwrap().name(), "B- major");
        assert_eq!(SpelledKey::parse("g").unwrap().name(), "g minor");
        assert_eq!(SpelledKey::parse("A").unwrap().name(), "A major");
        assert!(SpelledKey::parse("H major").is_none());
        assert!(SpelledKey::parse("C dorian").is_none());
        assert!(SpelledKey::parse("").is_none());
    }

    fn p(text: &str) -> Pitch {
        let mut chars = text.chars();
        let step = match chars.next().unwrap() {
            'C' => Step::C,
            'D' => Step::D,
            'E' => Step::E,
            'F' => Step::F,
            'G' => Step::G,
            'A' => Step::A,
            _ => Step::B,
        };
        let rest: String = chars.collect();
        let alter = rest.chars().filter(|c| *c == '#').count() as i8
            - rest.chars().filter(|c| *c == '-').count() as i8;
        let octave: i8 = rest.trim_start_matches(['#', '-']).parse().unwrap();
        let mut pitch = Pitch::new(step, octave);
        pitch.alter = alter;
        pitch
    }

    fn chord(text: &str) -> SpelledChord {
        SpelledChord::new(text.split(' ').map(p).collect())
    }

    #[test]
    fn music21_docstring_examples() {
        for (input, expected) in [
            ("C4 E-4 G4", "minor triad"),
            ("C4 F-4 G4", "enharmonic equivalent to major triad"),
            ("C4 D-4 E4 F#4", "all-interval tetrachord"),
            ("C4 E4 G4 B-4", "dominant seventh chord"),
            ("C4 E4 G4 A#4", "German augmented sixth chord"),
            ("C4 E4 F##4 A#4", "Swiss augmented sixth chord"),
            (
                "A#3 C4 E4 G4",
                "German augmented sixth chord in root position",
            ),
            ("C4 E4", "Major Third"),
            ("C4 F-4", "Diminished Fourth"),
            ("C4 E5", "Major Tenth"),
            ("C4 C5 E5 C6", "Major Third with octave doublings"),
            ("C4 E5 F-5 B#7", "4 semitones"),
            ("G4", "note"),
            ("G4 G4", "unison"),
            ("G4 G5", "Perfect Octave"),
            ("G4 G6", "Perfect Double-octave"),
            ("G4 G5 G6", "multiple octaves"),
            ("F#4 G-4", "enharmonic unison"),
            (
                "C4 E4 G4 A##4",
                "enharmonic equivalent to major seventh chord",
            ),
            (
                "C4 E-4 G4 A#4 D4",
                "enharmonic equivalent to minor-ninth chord",
            ),
            ("C4 E4 G4 A4", "minor seventh chord"),
        ] {
            assert_eq!(chord(input).common_name(), expected, "{input}");
        }
        assert_eq!(chord("C4 E-4 G4").pitched_common_name(), "C-minor triad");
    }

    #[test]
    fn interval_names() {
        let name = |a: &str, b: &str| SpelledInterval::between(&p(a), &p(b));
        assert_eq!(name("C4", "C8").nice_name(), "Perfect 29th");
        assert_eq!(name("C4", "B###4").nice_name(), "Triply-Augmented Seventh");
        assert_eq!(name("C4", "D----4").nice_name(), "Triply-Diminished Second");
        assert_eq!(name("C4", "B#3").directed_simple_name(), "d-2");
        assert_eq!(name("C4", "C-4").nice_name(), "Diminished Unison");
        assert_eq!(
            name("C4", "C#5").semi_simple_nice_name(),
            "Augmented Octave"
        );
    }
}

/// Major or minor key for scale-degree tests, spelled from its tonic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpelledKey {
    pub tonic: Pitch,
    pub minor: bool,
}

impl SpelledKey {
    /// The key a key signature names, spelled on the line of fifths
    /// (`fifths` 2, major → D major; `fifths` -3, minor → C minor).
    pub fn from_key_signature(key: &acorde_core::KeySignature) -> Self {
        let minor = key.mode == "minor";
        let position = i32::from(key.fifths) + if minor { 3 } else { 0 } + 1;
        const ORDER: [Step; 7] = [
            Step::F,
            Step::C,
            Step::G,
            Step::D,
            Step::A,
            Step::E,
            Step::B,
        ];
        let mut tonic = Pitch::new(ORDER[position.rem_euclid(7) as usize].clone(), 4);
        tonic.alter = position.div_euclid(7) as i8;
        SpelledKey { tonic, minor }
    }

    /// Reads a key name: `C major`, `f# minor`, `B- major`, `Bb major`, or a
    /// bare tonic where upper case means major and lower case minor (`F#`,
    /// `e-`), as music21 `key.Key` accepts.
    pub fn parse(name: &str) -> Option<Self> {
        let mut words = name.split_whitespace();
        let tonic = words.next()?;
        let mode = words.next();
        if words.next().is_some() {
            return None;
        }
        let mut chars = tonic.chars();
        let letter = chars.next()?;
        let step = match letter.to_ascii_uppercase() {
            'C' => Step::C,
            'D' => Step::D,
            'E' => Step::E,
            'F' => Step::F,
            'G' => Step::G,
            'A' => Step::A,
            'B' => Step::B,
            _ => return None,
        };
        let mut alter: i8 = 0;
        for c in chars {
            alter += match c {
                '#' => 1,
                '-' | 'b' => -1,
                _ => return None,
            };
        }
        let minor = match mode.map(str::to_ascii_lowercase).as_deref() {
            None => letter.is_ascii_lowercase(),
            Some("major") => false,
            Some("minor") => true,
            Some(_) => return None,
        };
        let mut tonic = Pitch::new(step, 4);
        tonic.alter = alter;
        Some(SpelledKey { tonic, minor })
    }

    /// `C major`, `f# minor`-style name as music21 prints keys (`C major`,
    /// `f# minor`, `B- major`).
    pub fn name(&self) -> String {
        let tonic = pitch_name(&self.tonic);
        if self.minor {
            format!("{} minor", tonic.to_lowercase())
        } else {
            format!("{tonic} major")
        }
    }

    /// Scale degree (1–7) of a spelled pitch in the natural scale of this
    /// key, or in ascending melodic minor when `melodic` is set.
    pub fn scale_degree(&self, pitch: &Pitch, melodic: bool) -> Option<u8> {
        const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
        const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];
        const MELODIC: [i32; 7] = [0, 2, 3, 5, 7, 9, 11];
        let pattern = match (self.minor, melodic) {
            (false, _) => MAJOR,
            (true, false) => MINOR,
            (true, true) => MELODIC,
        };
        let degree = (step_index(&pitch.step) - step_index(&self.tonic.step)).rem_euclid(7);
        let expected = (pitch_class(&self.tonic) + pattern[degree as usize]).rem_euclid(12);
        (pitch_class(pitch) == expected).then_some(degree as u8 + 1)
    }

    /// Scale degree (1–7) by letter name, and how far the pitch is altered
    /// from the natural-scale pitch on that degree (music21's
    /// `getScaleDegreeAndAccidentalFromPitch`).
    pub fn degree_and_alteration(&self, pitch: &Pitch) -> (u8, i32) {
        let degree = (step_index(&pitch.step) - step_index(&self.tonic.step)).rem_euclid(7);
        (
            degree as u8 + 1,
            i32::from(pitch.alter) - self.scale_alter(degree),
        )
    }

    /// The natural-scale pitch on a degree (1–7), without octave meaning.
    pub fn pitch_from_degree(&self, degree: u8) -> Pitch {
        let degree = (i32::from(degree) - 1).rem_euclid(7);
        let step = STEPS[((step_index(&self.tonic.step) + degree) % 7) as usize].clone();
        let mut pitch = Pitch::new(step, 4);
        pitch.alter = self.scale_alter(degree) as i8;
        pitch
    }

    fn scale_alter(&self, degree: i32) -> i32 {
        const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
        const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];
        const NATURAL: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
        let pattern = if self.minor { MINOR } else { MAJOR };
        let tonic = step_index(&self.tonic.step);
        let target = (tonic + degree) % 7;
        let natural = (NATURAL[target as usize] - NATURAL[tonic as usize]).rem_euclid(12);
        i32::from(self.tonic.alter) + pattern[degree as usize] - natural
    }
}

pub(crate) const STEPS: [Step; 7] = [
    Step::C,
    Step::D,
    Step::E,
    Step::F,
    Step::G,
    Step::A,
    Step::B,
];

/// music21's motion classification of a voice-leading quartet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MotionType {
    Oblique,
    Parallel,
    Similar,
    AntiParallel,
    Contrary,
    NoMotion,
    /// music21 returns an empty motion type in no case it can name.
    Unclassified,
}

/// Two voices moving from one pair of notes to the next, with the full set
/// of music21 `VoiceLeadingQuartet` tests. Voice 1 is normally the upper
/// voice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SpelledQuartet {
    pub v1n1: Pitch,
    pub v1n2: Pitch,
    pub v2n1: Pitch,
    pub v2n2: Pitch,
    pub key: Option<SpelledKey>,
}

fn direction(interval: SpelledInterval) -> i32 {
    interval.semitones.signum()
}

fn simple_name(interval: SpelledInterval) -> String {
    format!("{}{}", interval.specifier().0, interval.simple_undirected())
}

fn semi_simple_name(interval: SpelledInterval) -> String {
    format!(
        "{}{}",
        interval.specifier().0,
        interval.semi_simple_undirected()
    )
}

fn name(interval: SpelledInterval) -> String {
    format!("{}{}", interval.specifier().0, interval.undirected())
}

impl SpelledQuartet {
    pub fn new(v1n1: Pitch, v1n2: Pitch, v2n1: Pitch, v2n2: Pitch) -> Self {
        Self {
            v1n1,
            v1n2,
            v2n1,
            v2n2,
            key: None,
        }
    }

    pub fn with_key(mut self, key: SpelledKey) -> Self {
        self.key = Some(key);
        self
    }

    fn vertical(&self) -> [SpelledInterval; 2] {
        [
            SpelledInterval::between(&self.v1n1, &self.v2n1),
            SpelledInterval::between(&self.v1n2, &self.v2n2),
        ]
    }

    fn horizontal(&self) -> [SpelledInterval; 2] {
        [
            SpelledInterval::between(&self.v1n1, &self.v1n2),
            SpelledInterval::between(&self.v2n1, &self.v2n2),
        ]
    }

    pub fn no_motion(&self) -> bool {
        self.horizontal().iter().all(|i| name(*i) == "P1")
    }

    pub fn oblique_motion(&self) -> bool {
        !self.no_motion() && self.horizontal().iter().any(|i| name(*i) == "P1")
    }

    pub fn similar_motion(&self) -> bool {
        let [a, b] = self.horizontal();
        !self.no_motion() && direction(a) == direction(b)
    }

    /// Parallel motion: similar motion keeping the same generic interval
    /// (exactly, or allowing octave displacement).
    pub fn parallel_motion(&self, allow_octave_displacement: bool) -> bool {
        let [a, b] = self.vertical();
        self.similar_motion()
            && (allow_octave_displacement || a.generic == b.generic)
            && a.semi_simple_undirected() == b.semi_simple_undirected()
    }

    pub fn contrary_motion(&self) -> bool {
        let [a, b] = self.horizontal();
        !self.no_motion() && !self.oblique_motion() && direction(a) != direction(b)
    }

    pub fn outward_contrary_motion(&self) -> bool {
        self.contrary_motion() && direction(self.horizontal()[0]) > 0
    }

    pub fn inward_contrary_motion(&self) -> bool {
        self.contrary_motion() && direction(self.horizontal()[0]) < 0
    }

    pub fn anti_parallel_motion(&self) -> bool {
        let [a, b] = self.vertical();
        self.contrary_motion() && simple_name(a) == simple_name(b)
    }

    fn anti_parallel_of(&self, simple: &str) -> bool {
        self.anti_parallel_motion() && simple_name(self.vertical()[0]) == simple
    }

    fn parallel_interval(&self, required: &str) -> bool {
        let [a, b] = self.vertical();
        let parallel = self.parallel_motion(true)
            && semi_simple_name(a) == required
            && semi_simple_name(b) == required;
        let simple = if required == "P8" { "P1" } else { required };
        parallel || self.anti_parallel_of(simple)
    }

    pub fn parallel_fifth(&self) -> bool {
        self.parallel_interval("P5")
    }

    pub fn parallel_octave(&self) -> bool {
        self.parallel_interval("P8")
    }

    pub fn parallel_unison(&self) -> bool {
        self.parallel_interval("P1")
    }

    pub fn parallel_unison_or_octave(&self) -> bool {
        self.parallel_unison() || self.parallel_octave()
    }

    fn hidden_interval(&self, simple: &str) -> bool {
        !self.parallel_motion(true)
            && self.similar_motion()
            && simple_name(self.vertical()[1]) == simple
    }

    pub fn hidden_fifth(&self) -> bool {
        self.hidden_interval("P5")
    }

    pub fn hidden_octave(&self) -> bool {
        self.hidden_interval("P1")
    }

    pub fn voice_overlap(&self) -> bool {
        semitone(&self.v1n2) < semitone(&self.v2n1) || semitone(&self.v2n2) > semitone(&self.v1n1)
    }

    pub fn voice_crossing(&self) -> bool {
        semitone(&self.v1n1) < semitone(&self.v2n1) || semitone(&self.v1n2) < semitone(&self.v2n2)
    }

    pub fn motion_type(&self, allow_anti_parallel: bool) -> MotionType {
        if self.oblique_motion() {
            MotionType::Oblique
        } else if self.parallel_motion(false) {
            MotionType::Parallel
        } else if self.similar_motion() {
            MotionType::Similar
        } else if allow_anti_parallel && self.anti_parallel_motion() {
            MotionType::AntiParallel
        } else if self.contrary_motion() {
            MotionType::Contrary
        } else if self.no_motion() {
            MotionType::NoMotion
        } else {
            MotionType::Unclassified
        }
    }

    /// music21's `isProperResolution`: P4, A4, d5 and m7 between the voices
    /// must resolve, judged by scale degree when a key is set.
    pub fn is_proper_resolution(&self) -> bool {
        if self.no_motion() {
            return true;
        }
        let degrees = self.key.as_ref().map(|key| {
            let mut first = key.scale_degree(&self.v2n1, false);
            if key.minor && first.is_none() {
                first = key.scale_degree(&self.v2n1, true);
            }
            (first, key.scale_degree(&self.v2n2, false))
        });
        let [first, second] = self.vertical();
        let second_harmony = second.simple_undirected();
        let rule = |needed_first: u8, needed_second: u8, otherwise: bool| match degrees {
            Some((n1, _)) if n1 != Some(needed_first) => true,
            Some((_, n2)) if n2 != Some(needed_second) => false,
            _ => otherwise,
        };
        match simple_name(first).as_str() {
            // music21's `Pitch.__ge__` is `>` by pitch space or equal spelling,
            // so an enharmonic unison (E5 to F-5) does not count as falling.
            "P4" => semitone(&self.v1n1) > semitone(&self.v1n2) || self.v1n1 == self.v1n2,
            "A4" => rule(4, 3, self.outward_contrary_motion() && second_harmony == 6),
            "d5" => rule(7, 1, self.inward_contrary_motion() && second_harmony == 3),
            "m7" => rule(5, 1, second_harmony == 3),
            _ => true,
        }
    }

    /// music21's `opensIncorrectly`: the opening must be a unison or fifth
    /// between the voices over a tonic or dominant. `None` without a key.
    pub fn opens_incorrectly(&self) -> Option<bool> {
        let key = self.key.as_ref()?;
        let [first, second] = self.vertical();
        let perfect = |i: SpelledInterval| matches!(simple_name(i).as_str(), "P1" | "P5");
        let tonic_or_dominant = |a: &Pitch, b: &Pitch| identify_tonic_or_dominant(&[a, b], key);
        Some(
            !((perfect(first) || perfect(second))
                && (tonic_or_dominant(&self.v1n1, &self.v2n1)
                    || tonic_or_dominant(&self.v1n2, &self.v2n2))),
        )
    }

    /// music21's `closesIncorrectly`: the close must move by contrary motion
    /// from a sixth or third to a unison or octave on the tonic, with the
    /// leading tone rising in minor. `None` without a key.
    pub fn closes_incorrectly(&self) -> Option<bool> {
        let key = self.key.as_ref()?;
        let raised_correctly = if key.minor {
            let mut leading = key.pitch_from_degree(7);
            leading.alter += 1;
            let leading = pitch_name(&leading);
            (leading == pitch_name(&self.v1n1) || leading == pitch_name(&self.v2n1))
                && key.scale_degree(&self.v1n2, false) == Some(1)
        } else {
            true
        };
        let [first, second] = self.vertical();
        let tonic = pitch_name(&key.tonic);
        Some(
            !(matches!(first.simple_undirected(), 6 | 3)
                && second.simple_undirected() == 1
                && raised_correctly
                && (pitch_name(&self.v1n2) == tonic || pitch_name(&self.v2n2) == tonic)
                && self.contrary_motion()),
        )
    }

    /// A leap in one voice not balanced by a step (or held note) in the other.
    pub fn leap_not_set_with_step(&self) -> bool {
        if self.no_motion() {
            return false;
        }
        let [a, b] = self.horizontal();
        let (a, b) = (a.undirected(), b.undirected());
        if a == 3 && b == 3 && self.contrary_motion() {
            return false;
        }
        let skip = |g: i32| g > 2;
        let step_or_unison = |g: i32| g <= 2;
        if skip(a) {
            !step_or_unison(b)
        } else if skip(b) {
            !step_or_unison(a)
        } else {
            false
        }
    }
}

/// music21's `identifyAsTonicOrDominant`, reduced to whether it names one.
fn identify_tonic_or_dominant(pitches: &[&Pitch], key: &SpelledKey) -> bool {
    let names: Vec<String> = pitches.iter().map(|p| pitch_name(p)).collect();
    let degree = |d: u8, raise: bool| {
        let mut pitch = key.pitch_from_degree(d);
        if raise {
            pitch.alter += 1;
        }
        pitch_name(&pitch)
    };
    if names.contains(&degree(1, false)) || names.contains(&degree(5, false)) {
        return true;
    }
    let tonic_seventh = [
        degree(1, false),
        degree(3, key.minor),
        degree(5, false),
        degree(7, false),
    ];
    let dominant_seventh = [
        degree(5, false),
        degree(7, key.minor),
        degree(2, false),
        degree(4, false),
    ];
    let matches = |chord: &[String; 4]| {
        let mut distinct: Vec<&String> = chord.iter().filter(|n| names.contains(n)).collect();
        distinct.dedup();
        distinct.len()
    };
    matches(&tonic_seventh) != matches(&dominant_seventh)
}
