//! music21's `harmony.chordSymbolFigureFromChord`: a chord-symbol figure
//! (`B-maj7/D`, `CmaddD`, `Asusadd G,omitE`) for a spelled chord.

use crate::chord_identity::{
    SpelledChord, SpelledInterval, diatonic_number, pitch_name, step_index,
};
use serde::{Deserialize, Serialize};

/// The figure and chord kind music21 names for a chord.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ChordSymbolFigure {
    /// `C`, `E-m7/B-`, `CmaddD`, `pedal` figures; `Chord Symbol Cannot Be
    /// Identified` when no kind matches, and empty for an empty chord.
    pub figure: String,
    /// MusicXML kind (`major`, `dominant-seventh`, …); empty when none.
    pub kind: String,
}

/// Why music21 gives no figure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChordSymbolError {
    /// A chord tone lies more than quadruply augmented or diminished above
    /// the root, or would need more than four sharps or flats (music21
    /// raises `IntervalException`).
    UnsupportedAlteration,
}

impl std::fmt::Display for ChordSymbolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a chord tone is beyond quadruply augmented or diminished")
    }
}

impl std::error::Error for ChordSymbolError {}

/// music21's `CHORD_TYPES`, in order: kind, figured notation, first
/// abbreviation.
const CHORD_TYPES: &[(&str, &str, &str)] = &[
    ("major", "1,3,5", ""),
    ("minor", "1,-3,5", "m"),
    ("augmented", "1,3,#5", "+"),
    ("diminished", "1,-3,-5", "dim"),
    ("dominant-seventh", "1,3,5,-7", "7"),
    ("major-seventh", "1,3,5,7", "maj7"),
    ("minor-major-seventh", "1,-3,5,7", "mM7"),
    ("minor-seventh", "1,-3,5,-7", "m7"),
    ("augmented-major-seventh", "1,3,#5,7", "+M7"),
    ("augmented-seventh", "1,3,#5,-7", "7+"),
    ("half-diminished-seventh", "1,-3,-5,-7", "ø7"),
    ("diminished-seventh", "1,-3,-5,--7", "o7"),
    ("seventh-flat-five", "1,3,-5,-7", "dom7dim5"),
    ("major-sixth", "1,3,5,6", "6"),
    ("minor-sixth", "1,-3,5,6", "m6"),
    ("major-ninth", "1,3,5,7,9", "M9"),
    ("dominant-ninth", "1,3,5,-7,9", "9"),
    ("minor-major-ninth", "1,-3,5,7,9", "mM9"),
    ("minor-ninth", "1,-3,5,-7,9", "m9"),
    ("augmented-major-ninth", "1,3,#5,7,9", "+M9"),
    ("augmented-dominant-ninth", "1,3,#5,-7,9", "9#5"),
    ("half-diminished-ninth", "1,-3,-5,-7,9", "ø9"),
    ("half-diminished-minor-ninth", "1,-3,-5,-7,-9", "øb9"),
    ("diminished-ninth", "1,-3,-5,--7,9", "o9"),
    ("diminished-minor-ninth", "1,-3,-5,--7,-9", "ob9"),
    ("dominant-11th", "1,3,5,-7,9,11", "11"),
    ("major-11th", "1,3,5,7,9,11", "M11"),
    ("minor-major-11th", "1,-3,5,7,9,11", "mM11"),
    ("minor-11th", "1,-3,5,-7,9,11", "m11"),
    ("augmented-major-11th", "1,3,#5,7,9,11", "+M11"),
    ("augmented-11th", "1,3,#5,-7,9,11", "+11"),
    ("half-diminished-11th", "1,-3,-5,-7,9,11", "ø11"),
    ("diminished-11th", "1,-3,-5,--7,9,11", "o11"),
    ("major-13th", "1,3,5,7,9,11,13", "M13"),
    ("dominant-13th", "1,3,5,-7,9,11,13", "13"),
    ("minor-major-13th", "1,-3,5,7,9,11,13", "mM13"),
    ("minor-13th", "1,-3,5,-7,9,11,13", "m13"),
    ("augmented-major-13th", "1,3,#5,7,9,11,13", "+M13"),
    ("augmented-dominant-13th", "1,3,#5,-7,9,11,13", "+13"),
    ("half-diminished-13th", "1,-3,-5,-7,9,11,13", "ø13"),
    ("suspended-second", "1,2,5", "sus2"),
    ("suspended-fourth", "1,4,5", "sus"),
    ("suspended-fourth-seventh", "1,4,5,-7", "7sus"),
    ("Neapolitan", "1,-2,3,-5", "N6"),
    ("Italian", "1,#4,-6", "It+6"),
    ("French", "1,2,#4,-6", "Fr+6"),
    ("German", "1,-3,#4,-6", "Gr+6"),
    ("pedal", "1", "pedal"),
    ("power", "1,5", "power"),
    ("Tristan", "1,#4,#6,#9", "tristan"),
];

/// A figured-notation token: (degree, alteration).
fn tokens(notation: &str) -> Vec<(i32, i32)> {
    notation
        .split(',')
        .map(|token| {
            let alter = token.matches('#').count() as i32 - token.matches('-').count() as i32;
            let degree = token
                .trim_matches(|c| c == '#' || c == '-')
                .parse()
                .expect("table degrees are numbers");
            (degree, alter)
        })
        .collect()
}

/// Semitones above the root of a degree in the major scale.
fn major_semitones(degree: i32) -> i32 {
    match degree {
        1 => 0,
        2 | 9 => 2,
        3 => 4,
        4 | 11 => 5,
        5 => 7,
        6 | 13 => 9,
        7 => 11,
        _ => unreachable!("table degrees"),
    }
}

/// music21 `convertFBNotationStringToDegrees`: semitones above the root of
/// every degree but the root.
fn chord_degrees(notation: &str) -> Vec<i32> {
    tokens(notation)
        .into_iter()
        .filter(|&(degree, _)| degree != 1)
        .map(|(degree, alter)| major_semitones(degree) + alter)
        .collect()
}

/// music21's inner `compare` (chord steps 3, 5, 7, 9, 11, 13 in order).
fn compare(found: &[Option<i32>], given: &[i32], omissions: &[i32]) -> bool {
    if given.len() > found.len() {
        return false;
    }
    const STEPS: [(i32, i32); 6] = [(3, 4), (5, 7), (7, 11), (9, 2), (11, 5), (13, 9)];
    for (index, &(step, default)) in STEPS.iter().enumerate() {
        if given.len() > index && found[index] != Some(given[index]) {
            let omitted = omissions.contains(&step) && given[index] == default;
            if !omitted || found[index].is_some() {
                return false;
            }
        }
    }
    true
}

/// Pitch names (`C`, `E-`) of a chord symbol music21 builds from a root
/// and a kind.
fn kind_names(root: &acorde_core::Pitch, notation: &str) -> Result<Vec<String>, ChordSymbolError> {
    let root_step = step_index(&root.step);
    let natural = [0, 2, 4, 5, 7, 9, 11];
    tokens(notation)
        .into_iter()
        .map(|(degree, alter)| {
            let steps = degree - 1;
            let step = (root_step + steps).rem_euclid(7);
            let distance = natural[step as usize] - natural[root_step as usize];
            let mut shift = (major_semitones(degree) - distance).rem_euclid(12);
            if shift > 6 {
                shift -= 12;
            }
            let total = i32::from(root.alter) + shift + alter;
            if total.abs() > 4 {
                return Err(ChordSymbolError::UnsupportedAlteration);
            }
            let mut pitch =
                acorde_core::Pitch::new(crate::chord_identity::STEPS[step as usize].clone(), 4);
            pitch.alter = total as i8;
            Ok(pitch_name(&pitch))
        })
        .collect()
}

/// music21 10.5.2 `harmony.chordSymbolFigureFromChord(chord, True)`.
///
/// music21 lists the names after `add` and `omit` in set order, which
/// changes from run to run; they are sorted here.
pub fn chord_symbol_figure_from_chord(
    chord: &SpelledChord,
) -> Result<ChordSymbolFigure, ChordSymbolError> {
    let pitches = chord.pitches();
    let Some(root) = chord.root() else {
        return Ok(ChordSymbolFigure {
            figure: String::new(),
            kind: String::new(),
        });
    };
    if pitches.len() == 1 {
        return Ok(ChordSymbolFigure {
            figure: format!("{}pedal", pitch_name(root)),
            kind: "pedal".to_string(),
        });
    }
    // music21 finds each chord step by measuring the interval from the root
    // to every pitch in turn until one lands on the step.
    for n in [3, 5, 7, 2, 4, 6] {
        for pitch in pitches {
            if !SpelledInterval::between(root, pitch).has_specifier() {
                return Err(ChordSymbolError::UnsupportedAlteration);
            }
            if (diatonic_number(pitch) - diatonic_number(root)).rem_euclid(7) + 1 == n {
                break;
            }
        }
    }
    let step = |n| chord.semitones_from_chord_step(n);
    let (d3, d5, d7, d9, d11, d13) = (step(3), step(5), step(7), step(2), step(4), step(6));
    // Python truthiness: a step 0 semitones above the root counts as absent.
    let truthy = |d: Option<i32>| d.is_some_and(|v| v != 0);
    let is_triad = chord.is_triad();
    let is_seventh = chord.is_seventh();

    let mut chosen: Option<(&str, &str, &str)> = None;
    for &(kind, notation, abbreviation) in CHORD_TYPES {
        let degrees = chord_degrees(notation);
        let matched = match degrees.len() {
            2 => is_triad && compare(&[d3, d5], &degrees, &[]),
            3 => is_seventh && compare(&[d3, d5, d7], &degrees, &[]),
            4 => {
                truthy(d9)
                    && !truthy(d11)
                    && !truthy(d13)
                    && compare(&[d3, d5, d7, d9], &degrees, &[5])
            }
            5 => truthy(d11) && !truthy(d13) && compare(&[d3, d5, d7, d9, d11], &degrees, &[3, 5]),
            6 => truthy(d13) && compare(&[d3, d5, d7, d9, d11, d13], &degrees, &[5, 11, 9]),
            _ => false,
        };
        if matched {
            chosen = Some((kind, notation, abbreviation));
        }
    }
    if chosen.is_none() {
        let mut best = 0;
        for &(kind, notation, abbreviation) in CHORD_TYPES {
            let degrees = chord_degrees(notation);
            let mut numbers: Vec<i32> = tokens(notation).into_iter().map(|(d, _)| d).collect();
            numbers.sort_unstable();
            let found: Vec<Option<i32>> = numbers
                .iter()
                .filter(|&&d| d != 1)
                .map(|&d| match d {
                    2 | 9 => d9,
                    3 => d3,
                    4 | 11 => d11,
                    5 => d5,
                    6 | 13 => d13,
                    _ => d7,
                })
                .collect();
            if compare(&found, &degrees, &[]) && best < degrees.len() {
                best = degrees.len();
                chosen = Some((kind, notation, abbreviation));
            }
        }
    }
    let Some((mut kind, mut notation, abbreviation)) = chosen else {
        return Ok(ChordSymbolFigure {
            figure: "Chord Symbol Cannot Be Identified".to_string(),
            kind: String::new(),
        });
    };
    let bass = chord.bass().expect("a chord with a root has a bass");
    let mut perfect_root = root;
    let mut extra_bass = None;
    let mut figure = if chord.inversion().is_some_and(|n| n != 0) {
        if abbreviation == "sus2" {
            // music21 makes an inverted sus2 chord a sus chord on its bass.
            kind = "suspended-fourth";
            notation = "1,4,5";
            perfect_root = bass;
            format!("{}sus", pitch_name(bass))
        } else {
            extra_bass = Some(pitch_name(bass));
            format!("{}{abbreviation}/{}", pitch_name(root), pitch_name(bass))
        }
    } else {
        format!("{}{abbreviation}", pitch_name(root))
    };
    let mut perfect = kind_names(perfect_root, notation)?;
    perfect.extend(extra_bass);
    let mut present: Vec<String> = pitches.iter().map(pitch_name).collect();
    present.sort();
    present.dedup();
    perfect.sort();
    perfect.dedup();
    let additions: Vec<&String> = present.iter().filter(|n| !perfect.contains(n)).collect();
    if !additions.is_empty() {
        let subtractions: Vec<&String> = perfect.iter().filter(|n| !present.contains(n)).collect();
        figure.push_str("add");
        for name in additions {
            figure.push_str(name);
            figure.push(',');
        }
        if !subtractions.is_empty() {
            figure.push_str("omit");
            for name in subtractions {
                figure.push_str(name);
                figure.push(',');
            }
        }
        figure.pop();
    }
    Ok(ChordSymbolFigure {
        figure,
        kind: kind.to_string(),
    })
}
