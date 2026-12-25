//! Symbolic music features after jSymbolic, as implemented by music21
//! 10.5.2 (`music21.features.jSymbolic`): pitch statistics (P), melodic
//! intervals (M), rhythm and meter (R) and texture (T). Every value is computed
//! the way music21 computes it, including its normalisations and its rules
//! for ties between equally common values.
//!
//! Ties are joined first (music21 `stripTies`). Seconds use the score's
//! tempo map for every part.
//!
//! [`extract_native_features`] adds music21's own extractors
//! (`music21.features.native`): key quality and tonal certainty, symbolic
//! durations, simultaneity (chordify) statistics, chord-symbol bass motion
//! and the Landini cadence. Only `LanguageFeature` is left out.

use super::{sounding_transpose, vertical_measure_starts, written_staff_measure_events};
use crate::chord_identity::SpelledChord;
use crate::chordify::concert_pitch;
use crate::key_profiles::{KeyMode, KeyProfile, estimate_key_with_profile};
use crate::set_theory::PitchClassSet;
use acorde_core::{Pitch, Score};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod instruments;
mod melody;
mod pitch;
mod rhythm;
mod texture;

const EPSILON: f64 = 1e-7;

/// One feature: its jSymbolic code (e.g. `P1`), music21 class name without
/// the `Feature` suffix, and its values. `None` values mean music21 raises
/// `JSymbolicFeatureException` (for example, a melody with no intervals).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureValue {
    pub id: String,
    pub name: String,
    pub values: Option<Vec<f64>>,
}

/// A written note after ties are joined.
struct JoinedNote {
    /// Staff index across the whole score; music21 reads each staff of a
    /// multi-staff part as its own part.
    part: usize,
    /// Measure, voice and note index: music21 walks a part measure by
    /// measure and, inside a measure, voice by voice.
    walk: (usize, usize, usize),
    start: f64,
    end: f64,
    /// Concert MIDI pitches in written chord order.
    midi: Vec<i16>,
    /// Concert spelled pitches in written chord order.
    pitches: Vec<Pitch>,
}

/// A written rest: (staff across the score, measure, start, end).
type RestSpan = (usize, usize, f64, f64);

fn joined_notes(score: &Score) -> Vec<JoinedNote> {
    joined_notes_and_rests(score).0
}

fn joined_notes_and_rests(score: &Score) -> (Vec<JoinedNote>, Vec<RestSpan>) {
    let starts = vertical_measure_starts(score);
    let mut out: Vec<JoinedNote> = Vec::new();
    let mut rests: Vec<RestSpan> = Vec::new();
    let mut order: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut flat_staff = 0;
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            flat_staff += 1;
            // Last joined note index per voice, for tie continuation.
            let mut last_in_voice: BTreeMap<usize, usize> = BTreeMap::new();
            let staff_starts = &starts[part_index][staff_index];
            for (measure_index, &offset) in
                staff_starts.iter().enumerate().take(staff.measures.len())
            {
                for written in
                    written_staff_measure_events(score, part_index, staff_index, measure_index)
                {
                    let note = written.note;
                    let voice = written.address.voice;
                    if note.is_rest || note.is_unpitched || note.is_cue || note.pitches.is_empty() {
                        if note.is_rest {
                            last_in_voice.remove(&voice);
                            rests.push((
                                flat_staff - 1,
                                measure_index,
                                offset + written.start,
                                offset + written.end,
                            ));
                        }
                        continue;
                    }
                    let Some(transpose) = sounding_transpose(score, &written.address) else {
                        continue;
                    };
                    let midi: Vec<i16> = note
                        .pitches
                        .iter()
                        .map(|p| {
                            (f64::from(p.to_midi_cents()) / 100.0).round() as i16
                                + i16::from(transpose)
                        })
                        .collect();
                    let pitches: Vec<Pitch> = note
                        .pitches
                        .iter()
                        .map(|p| concert_pitch(p, transpose))
                        .collect();
                    let start = offset + written.start;
                    let end = offset + written.end;
                    let continues = (0..note.pitches.len()).all(|i| note.pitch_tie_end(i))
                        && last_in_voice.get(&voice).is_some_and(|&index| {
                            let previous = &out[index];
                            (previous.end - start).abs() < EPSILON && previous.midi == midi
                        });
                    if continues {
                        let index = last_in_voice[&voice];
                        out[index].end = end;
                        continue;
                    }
                    last_in_voice.insert(voice, out.len());
                    order.push((part_index, staff_index, voice, written.address.note));
                    out.push(JoinedNote {
                        part: flat_staff - 1,
                        walk: (measure_index, voice, written.address.note),
                        start,
                        end,
                        midi,
                        pitches,
                    });
                }
            }
        }
    }
    // music21 flattens a score in offset order, parts in score order.
    let mut indexed: Vec<_> = out.into_iter().zip(order).collect();
    indexed.sort_by(|(a, ka), (b, kb)| {
        a.start
            .total_cmp(&b.start)
            .then(ka.0.cmp(&kb.0))
            .then(ka.1.cmp(&kb.1))
            .then(ka.2.cmp(&kb.2))
    });
    (indexed.into_iter().map(|(note, _)| note).collect(), rests)
}

/// Piecewise-constant quarter-note tempo from the first staff's measure
/// tempi, starting from the score tempo (music21 reads `<sound tempo>` and
/// metronome marks the same way; ramps are not applied).
struct TempoMap(Vec<(f64, f64)>);

impl TempoMap {
    fn new(score: &Score) -> Self {
        let mut changes = vec![(0.0, f64::from(score.settings.tempo_bpm.max(1)))];
        let starts = vertical_measure_starts(score);
        if let (Some(staff), Some(staff_starts)) = (
            score.parts.first().and_then(|p| p.staves.first()),
            starts.first().and_then(|p| p.first()),
        ) {
            for (measure, &start) in staff.measures.iter().zip(staff_starts) {
                if let Some(bpm) = measure.tempo.filter(|&bpm| bpm > 0) {
                    if start == 0.0 {
                        changes[0].1 = f64::from(bpm);
                    } else {
                        changes.push((start, f64::from(bpm)));
                    }
                }
            }
        }
        Self(changes)
    }

    fn initial_bpm(&self) -> f64 {
        self.0[0].1
    }

    fn seconds(&self, quarter: f64) -> f64 {
        let mut seconds = 0.0;
        for (i, &(start, bpm)) in self.0.iter().enumerate() {
            if quarter <= start {
                break;
            }
            let end = self
                .0
                .get(i + 1)
                .map_or(quarter, |next| next.0.min(quarter));
            seconds += (end - start) * 60.0 / bpm;
        }
        seconds
    }
}

/// Counts in first-seen order, like Python's `collections.Counter`.
struct Counter(Vec<(i16, usize)>);

impl Counter {
    fn new(values: impl IntoIterator<Item = i16>) -> Self {
        let mut counts: Vec<(i16, usize)> = Vec::new();
        for value in values {
            match counts.iter_mut().find(|(v, _)| *v == value) {
                Some(entry) => entry.1 += 1,
                None => counts.push((value, 1)),
            }
        }
        Self(counts)
    }
    fn total(&self) -> usize {
        self.0.iter().map(|e| e.1).sum()
    }
    /// `most_common(n)`: by count, ties in first-seen order.
    fn most_common(&self) -> Vec<(i16, usize)> {
        let mut sorted = self.0.clone();
        sorted.sort_by_key(|entry| std::cmp::Reverse(entry.1));
        sorted
    }
}

/// Index of the first maximum, like `list.index(max(list))`.
fn argmax(values: &[usize]) -> usize {
    let max = values.iter().copied().max().unwrap_or(0);
    values.iter().position(|&v| v == max).unwrap_or(0)
}

/// Divides by the sum, as music21 `Feature.normalize` does; music21 raises
/// for an all-zero histogram, reported here as `None`.
fn normalized(values: Vec<f64>) -> Option<Vec<f64>> {
    let sum: f64 = values.iter().sum();
    (sum != 0.0).then(|| values.into_iter().map(|v| v / sum).collect())
}

fn pstdev(values: &[f64]) -> f64 {
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / values.len() as f64).sqrt()
}

/// All supported jSymbolic features, in music21's extractor order.
pub fn extract_features(score: &Score) -> Vec<FeatureValue> {
    let notes = joined_notes(score);
    // `Score.pitches` walks part by part, measure by measure, voice by voice;
    // that order breaks ties between equally common pitches.
    let mut walk_order: Vec<&JoinedNote> = notes.iter().collect();
    walk_order.sort_by_key(|n| (n.part, n.walk));
    let pitches: Vec<i16> = walk_order
        .iter()
        .flat_map(|n| n.midi.iter().copied())
        .collect();
    let midi_counter = Counter::new(pitches.iter().copied());
    let mut pc_histogram = vec![0usize; 12];
    for &p in &pitches {
        pc_histogram[p.rem_euclid(12) as usize] += 1;
    }

    let staff_count: usize = score.parts.iter().map(|p| p.staves.len()).sum();
    let mut staff_note_counts = vec![0usize; staff_count];
    for note in &notes {
        staff_note_counts[note.part] += 1;
    }

    let mut features = Vec::new();
    melody::push(&mut features, score, &notes);
    instruments::push(&mut features, score, &staff_note_counts, pitches.len());
    rhythm::push(&mut features, score, &notes, staff_count);
    texture::push(&mut features, &notes);
    pitch::push(&mut features, score, &pitches, &midi_counter, &pc_histogram);
    features
}

/// Append features to `features`, in the order they are computed.
fn pusher(features: &mut Vec<FeatureValue>) -> impl FnMut(&str, &str, Option<Vec<f64>>) + '_ {
    |id, name, values| {
        features.push(FeatureValue {
            id: id.to_string(),
            name: name.to_string(),
            values,
        });
    }
}

/// A single-valued feature.
fn one(v: f64) -> Option<Vec<f64>> {
    Some(vec![v])
}

/// Every stated key mode in score order (music21's `Key` objects: one per
/// staff for each key signature).
fn key_modes(score: &Score) -> Vec<String> {
    let starts = vertical_measure_starts(score);
    let mut keys: Vec<(f64, usize, String)> = Vec::new();
    let mut flat_staff = 0;
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure, &start) in staff.measures.iter().zip(&starts[part_index][staff_index]) {
                if let Some(key) = &measure.key_sig {
                    keys.push((start, flat_staff, key.mode.clone()));
                }
            }
            flat_staff += 1;
        }
    }
    keys.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    keys.into_iter().map(|k| k.2).collect()
}

/// Pitch contour of one staff: semitone steps between successive notes,
/// a chord counting as its highest pitch.
fn contour(staff_notes: &[&JoinedNote]) -> Vec<i32> {
    let tops: Vec<i32> = staff_notes
        .iter()
        .map(|n| i32::from(*n.midi.iter().max().unwrap_or(&0)))
        .collect();
    tops.windows(2).map(|w| w[1] - w[0]).collect()
}

/// jSymbolic instrument-fraction features and their General MIDI programs
/// (0-based), as music21 lists them.
const INSTRUMENT_FRACTIONS: [(&str, &str, &[u8]); 10] = [
    ("I11", "StringKeyboardFraction", &[0, 1, 2, 3, 4, 5, 6, 7]),
    ("I12", "AcousticGuitarFraction", &[24, 25]),
    ("I13", "ElectricGuitarFraction", &[26, 27, 28, 29, 30, 31]),
    ("I14", "ViolinFraction", &[40, 110]),
    ("I15", "SaxophoneFraction", &[64, 65, 66, 67]),
    ("I16", "BrassFraction", &[56, 57, 58, 59, 60, 61]),
    (
        "I17",
        "WoodwindsFraction",
        &[68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79],
    ),
    ("I18", "OrchestralStringsFraction", &[41, 42, 43, 44, 45]),
    ("I19", "StringEnsembleFraction", &[48, 49, 50, 51]),
    (
        "I20",
        "ElectricInstrumentFraction",
        &[
            4, 5, 16, 18, 26, 27, 28, 29, 30, 31, 33, 34, 35, 36, 37, 38, 39,
        ],
    ),
];

/// Staves that share an instrument name, as music21 `partitionByInstrument`
/// joins them.
struct InstrumentGroup {
    program: Option<u8>,
    /// Joined notes and chords played by the group.
    notes: usize,
}

/// music21 names a staff's instrument after the part's first
/// `<score-instrument>` and takes its program from the matching
/// `<midi-instrument>`. Groups keep first-seen order and the first named
/// instrument's program; music21 replaces the unnamed group's instrument
/// with each later unnamed one, so that group keeps the last program.
fn instrument_groups(score: &Score, staff_note_counts: &[usize]) -> Vec<InstrumentGroup> {
    let mut names: Vec<Option<String>> = Vec::new();
    let mut groups: Vec<InstrumentGroup> = Vec::new();
    let mut flat_staff = 0;
    for part in &score.parts {
        let instrument = part.percussion_instruments.first();
        let name = instrument.and_then(|i| i.name.clone());
        let program = instrument.and_then(|i| i.midi_program);
        for _ in &part.staves {
            let notes = staff_note_counts.get(flat_staff).copied().unwrap_or(0);
            flat_staff += 1;
            match names.iter().position(|n| *n == name) {
                Some(index) => {
                    groups[index].notes += notes;
                    if name.is_none() {
                        groups[index].program = program;
                    }
                }
                None => {
                    names.push(name.clone());
                    groups.push(InstrumentGroup { program, notes });
                }
            }
        }
    }
    groups
}

/// One music21 `chordify` chord of the tie-joined score.
struct Simultaneity {
    pitches: Vec<Pitch>,
}

/// music21 `chordify` of the tie-joined score. music21 slices each measure
/// at the starts and ends of that measure's own notes and rests; a joined
/// note keeps its full length in the measure where it starts, so its
/// overhang becomes extra chords there and the next measure is sliced
/// without it.
fn tie_joined_chordify(notes: &[JoinedNote], rests: &[RestSpan]) -> Vec<Simultaneity> {
    let measures = notes
        .iter()
        .map(|n| n.walk.0)
        .chain(rests.iter().map(|r| r.1))
        .max()
        .map_or(0, |m| m + 1);
    let mut out = Vec::new();
    for measure in 0..measures {
        let own: Vec<&JoinedNote> = notes.iter().filter(|n| n.walk.0 == measure).collect();
        let mut bounds: Vec<f64> = own
            .iter()
            .flat_map(|n| [n.start, n.end])
            .chain(
                rests
                    .iter()
                    .filter(|r| r.1 == measure)
                    .flat_map(|r| [r.2, r.3]),
            )
            .collect();
        bounds.sort_by(f64::total_cmp);
        bounds.dedup_by(|a, b| (*a - *b).abs() < EPSILON);
        for window in bounds.windows(2) {
            let pitches: Vec<Pitch> = own
                .iter()
                .filter(|n| n.start <= window[0] + EPSILON && n.end >= window[1] - EPSILON)
                .flat_map(|n| n.pitches.iter().cloned())
                .collect();
            if !pitches.is_empty() {
                out.push(Simultaneity { pitches });
            }
        }
    }
    out
}

/// music21 `Chord.isIncompleteMajorTriad` / `isIncompleteMinorTriad`: a
/// major or minor third (set class 2-4 or 2-3) whose pitches all lie the
/// given semitones above the root.
fn is_incomplete_triad(chord: &SpelledChord, ordinal: u8, third: i32) -> bool {
    let set = PitchClassSet::from_pitches(chord.pitches());
    let Some(class) = set.set_class() else {
        return false;
    };
    if class.cardinality != 2 || class.ordinal != ordinal || chord.third().is_none() {
        return false;
    }
    let Some(root) = chord.root() else {
        return false;
    };
    let root_pc = i32::from(root.to_midi()).rem_euclid(12);
    chord.pitches().iter().all(|p| {
        let interval = (i32::from(p.to_midi()) - root_pc).rem_euclid(12);
        interval == 0 || interval == third
    })
}

/// Pitch class of a chord-symbol root or bass such as `F#`, `Bb` or `E-`.
fn chord_symbol_pitch_class(name: &str) -> Option<i32> {
    let mut chars = name.trim().chars();
    let base = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let alter: i32 = chars
        .map(|c| match c {
            '#' | '♯' => 1,
            'x' | '𝄪' => 2,
            'b' | '-' | '♭' => -1,
            _ => 0,
        })
        .sum();
    Some((base + alter).rem_euclid(12))
}

/// music21's own feature extractors (`music21.features.native`), in its
/// order, each computed the way music21 computes it. `LanguageFeature` is
/// not included.
pub fn extract_native_features(score: &Score) -> Vec<FeatureValue> {
    let (notes, rests) = joined_notes_and_rests(score);
    let mut features = Vec::new();
    let mut push = |id: &str, name: &str, values: Option<Vec<f64>>| {
        features.push(FeatureValue {
            id: id.to_string(),
            name: name.to_string(),
            values,
        });
    };
    let one = |v: f64| Some(vec![v]);

    // Key quality and tonal certainty (Aarden-Essen, music21's `analyze('key')`).
    let correlations = estimate_key_with_profile(score, KeyProfile::AardenEssen);
    let analyzed_mode = correlations.first().map(|best| match best.mode {
        KeyMode::Major => 0.0,
        KeyMode::Minor => 1.0,
    });
    let modes = key_modes(score);
    let quality = match modes.as_slice() {
        [only] => match only.as_str() {
            "major" => Some(Some(0.0)),
            "minor" => Some(Some(1.0)),
            _ => Some(None),
        },
        [first, rest @ ..] if rest.iter().all(|m| m == first) => match first.as_str() {
            "major" => Some(Some(0.0)),
            "minor" => Some(Some(1.0)),
            _ => None,
        },
        _ => None,
    };
    let quality = match quality {
        Some(Some(value)) => one(value),
        Some(None) => None,
        None => analyzed_mode.map(|value| vec![value]),
    };
    push("P22", "Quality", quality);
    push(
        "K1",
        "TonalCertainty",
        correlations.first().map(|best| {
            let second = correlations[1..]
                .iter()
                .map(|k| k.correlation)
                .find(|&c| c > 0.0);
            vec![match second {
                Some(second) => best.correlation + (best.correlation - second) * 2.0,
                None => best.correlation.max(0.0),
            }]
        }),
    );

    // Quarter lengths of the joined notes and chords, in score order.
    let mut lengths: Vec<(f64, usize)> = Vec::new();
    for note in &notes {
        let length = note.end - note.start;
        match lengths.iter_mut().find(|(l, _)| (*l - length).abs() < 1e-9) {
            Some(entry) => entry.1 += 1,
            None => lengths.push((length, 1)),
        }
    }
    push("QL1", "UniqueNoteQuarterLengths", one(lengths.len() as f64));
    let max_count = lengths.iter().map(|e| e.1).max().unwrap_or(0);
    push(
        "QL2",
        "MostCommonNoteQuarterLength",
        one(lengths
            .iter()
            .rev()
            .find(|e| e.1 == max_count)
            .map_or(0.0, |e| e.0)),
    );
    push(
        "QL3",
        "MostCommonNoteQuarterLengthPrevalence",
        (!notes.is_empty()).then(|| vec![max_count as f64 / notes.len() as f64]),
    );
    push(
        "QL4",
        "RangeOfNoteQuarterLengths",
        (!notes.is_empty()).then(|| {
            let lo = lengths.iter().map(|e| e.0).fold(f64::INFINITY, f64::min);
            let hi = lengths
                .iter()
                .map(|e| e.0)
                .fold(f64::NEG_INFINITY, f64::max);
            vec![hi - lo]
        }),
    );

    // Simultaneities.
    let chords = tie_joined_chordify(&notes, &rests);
    let total = chords.len();
    let mut pc_sets: Vec<(PitchClassSet, usize)> = Vec::new();
    let mut set_classes: Vec<(String, usize)> = Vec::new();
    let mut types = [0usize; 8];
    let (mut forte_triads, mut triads) = (0usize, 0usize);
    for chord in &chords {
        let set = PitchClassSet::from_pitches(&chord.pitches);
        match pc_sets.iter_mut().find(|e| e.0 == set) {
            Some(entry) => entry.1 += 1,
            None => pc_sets.push((set, 1)),
        }
        let class = set.set_class().map_or("N/A".to_string(), |c| c.tni_name());
        if matches!(class.as_str(), "3-10" | "3-11" | "3-12") {
            forte_triads += 1;
        }
        match set_classes.iter_mut().find(|e| e.0 == class) {
            Some(entry) => entry.1 += 1,
            None => set_classes.push((class, 1)),
        }
        let spelled = SpelledChord::new(chord.pitches.clone());
        let flags = [
            spelled.is_major_triad() || is_incomplete_triad(&spelled, 4, 4),
            spelled.is_minor_triad() || is_incomplete_triad(&spelled, 3, 3),
            spelled.is_dominant_seventh(),
            spelled.is_diminished_triad(),
            spelled.is_triad(),
            spelled.is_diminished_seventh(),
            false,
            false,
        ];
        for (count, flag) in types.iter_mut().zip(flags) {
            *count += usize::from(flag);
        }
        triads += usize::from(spelled.is_triad());
    }
    push(
        "CS1",
        "UniquePitchClassSetSimultaneities",
        one(pc_sets.len() as f64),
    );
    push(
        "CS2",
        "UniqueSetClassSimultaneities",
        one(set_classes.len() as f64),
    );
    let prevalence = |max: usize| (total > 0).then(|| vec![max as f64 / total as f64]);
    push(
        "CS3",
        "MostCommonPitchClassSetSimultaneityPrevalence",
        prevalence(pc_sets.iter().map(|e| e.1).max().unwrap_or(0)),
    );
    push(
        "CS4",
        "MostCommonSetClassSimultaneityPrevalence",
        prevalence(set_classes.iter().map(|e| e.1).max().unwrap_or(0)),
    );
    let share = |count: usize| {
        one(if total == 0 {
            0.0
        } else {
            count as f64 / total as f64
        })
    };
    push("CS5", "MajorTriadSimultaneityPrevalence", share(types[0]));
    push("CS6", "MinorTriadSimultaneityPrevalence", share(types[1]));
    push(
        "CS7",
        "DominantSeventhSimultaneityPrevalence",
        share(types[2]),
    );
    push(
        "CS8",
        "DiminishedTriadSimultaneityPrevalence",
        share(types[3]),
    );
    push("CS9", "TriadSimultaneityPrevalence", share(types[4]));
    push(
        "CS10",
        "DiminishedSeventhSimultaneityPrevalence",
        share(types[5]),
    );
    push(
        "CS11",
        "IncorrectlySpelledTriadPrevalence",
        (total > 0 && forte_triads > 0)
            .then(|| vec![(forte_triads as f64 - triads as f64) / forte_triads as f64]),
    );
    push("CS12", "ChordBassMotion", chord_bass_motion(score));

    // Landini cadence: a staff whose contour, repeated notes removed, ends
    // -2, +3 or -1, -2, +3.
    let staff_count: usize = score.parts.iter().map(|p| p.staves.len()).sum();
    let landini = (0..staff_count).any(|staff| {
        let mut staff_notes: Vec<&JoinedNote> = notes.iter().filter(|n| n.part == staff).collect();
        staff_notes.sort_by_key(|n| n.walk);
        let moves: Vec<i32> = contour(&staff_notes)
            .into_iter()
            .filter(|&c| c != 0)
            .collect();
        moves.ends_with(&[-2, 3]) || moves.ends_with(&[-1, -2, 3])
    });
    push("MC1", "LandiniCadence", one(f64::from(u8::from(landini))));
    features
}

/// music21 `ChordBassMotionFeature` over the score's chord symbols: the
/// share of bass moves by each number of semitones (downward, mod 12).
/// A symbol whose bass is unchanged does not become the new reference.
fn chord_bass_motion(score: &Score) -> Option<Vec<f64>> {
    let starts = vertical_measure_starts(score);
    // (onset, part, staff, voice, note, bass pitch class)
    let mut symbols: Vec<(f64, [usize; 4], Option<i32>)> = Vec::new();
    for (part_index, part_starts) in starts.iter().enumerate() {
        for (staff_index, staff_starts) in part_starts.iter().enumerate() {
            for (measure_index, &offset) in staff_starts.iter().enumerate() {
                for written in
                    written_staff_measure_events(score, part_index, staff_index, measure_index)
                {
                    if let Some(symbol) = &written.note.chord_symbol {
                        let bass = symbol
                            .bass
                            .as_deref()
                            .and_then(chord_symbol_pitch_class)
                            .or_else(|| chord_symbol_pitch_class(&symbol.root));
                        symbols.push((
                            offset + written.start,
                            [
                                part_index,
                                staff_index,
                                written.address.voice,
                                written.address.note,
                            ],
                            bass,
                        ));
                    }
                }
            }
        }
    }
    symbols.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut motion = [0usize; 12];
    let mut moves = 0usize;
    let mut last: Option<Option<i32>> = None;
    for (_, _, bass) in symbols {
        match last {
            None => last = Some(bass),
            Some(previous) => {
                // music21 raises on a symbol without a bass (N.C.).
                let (previous, current) = (previous?, bass?);
                if previous != current {
                    motion[(previous - current).rem_euclid(12) as usize] += 1;
                    moves += 1;
                    last = Some(Some(current));
                }
            }
        }
    }
    Some(if moves == 0 {
        let mut vector = vec![0.0; 12];
        vector[0] = 1.0;
        vector
    } else {
        let mut vector = vec![0.0; 12];
        for (slot, &count) in vector.iter_mut().zip(&motion).skip(1) {
            *slot = count as f64 / moves as f64;
        }
        vector
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Duration, Note, Pitch, Step};

    fn value(features: &[FeatureValue], id: &str) -> Option<Vec<f64>> {
        features.iter().find(|f| f.id == id).unwrap().values.clone()
    }

    #[test]
    fn ties_are_joined_and_intervals_counted() {
        let mut score = Score::new("features", 120, 3, 4, 0, 2);
        let mut tied = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
        tied.tie_start = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::G, 4), Duration::Quarter),
            tied,
        ];
        let mut continuation = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
        continuation.tie_end = true;
        score.parts[0].staves[0].measures[1].voices[0] = vec![
            continuation,
            Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        ];
        let features = extract_features(&score);
        // C G E D C: intervals 7, 3, 2, 2.
        assert_eq!(value(&features, "M2"), Some(vec![3.5]));
        assert_eq!(value(&features, "M3"), Some(vec![2.0]));
        assert_eq!(value(&features, "P10"), Some(vec![7.0]));
        assert_eq!(value(&features, "P11"), Some(vec![60.0]));
        assert_eq!(value(&features, "R31"), Some(vec![3.0, 4.0]));
        assert_eq!(value(&features, "R33"), Some(vec![1.0]));
        assert_eq!(value(&features, "T1"), Some(vec![1.0]));
        // Five notes over six quarters at 120 bpm: three seconds.
        assert_eq!(value(&features, "R30"), Some(vec![120.0]));
        assert_eq!(value(&features, "R36"), Some(vec![3.0]));
        assert_eq!(value(&features, "R19"), Some(vec![1.0]));
        let histogram = value(&features, "P20").unwrap();
        assert!((histogram.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        // 3 rising/falling: up, down, down, down.
        assert_eq!(value(&features, "m17"), Some(vec![0.25]));

        let empty = extract_features(&Score::new("rest", 120, 4, 4, 0, 1));
        assert_eq!(value(&empty, "M2"), None);
        assert_eq!(value(&empty, "P1"), None);
    }

    fn quarters(notes: &[(Step, i8)]) -> Vec<Note> {
        notes
            .iter()
            .map(|(step, octave)| Note::new(Pitch::new(step.clone(), *octave), Duration::Quarter))
            .collect()
    }

    /// music21 10.5.2 on `tinynotation: 4/4 c2 d2~ d2 e2` over
    /// `C4 D4 E4 F4 G4 A4 B4 c4`: the tied D4 is joined, keeps its whole
    /// length in bar 1 and leaves bar 2 sliced without it (nine chords).
    #[test]
    fn native_features_follow_music21_chordify_of_joined_ties() {
        let mut score = Score::new("native", 120, 4, 4, 0, 2);
        let part = score.parts[0].clone();
        score.parts.push(part);
        let mut tied = Note::new(Pitch::new(Step::D, 4), Duration::Half);
        tied.tie_start = true;
        let mut continuation = Note::new(Pitch::new(Step::D, 4), Duration::Half);
        continuation.tie_end = true;
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::C, 4), Duration::Half), tied];
        score.parts[0].staves[0].measures[1].voices[0] = vec![
            continuation,
            Note::new(Pitch::new(Step::E, 4), Duration::Half),
        ];
        score.parts[1].staves[0].measures[0].voices[0] =
            quarters(&[(Step::C, 3), (Step::D, 3), (Step::E, 3), (Step::F, 3)]);
        score.parts[1].staves[0].measures[1].voices[0] =
            quarters(&[(Step::G, 3), (Step::A, 3), (Step::B, 3), (Step::C, 4)]);
        let features = extract_native_features(&score);
        assert_eq!(value(&features, "QL1"), Some(vec![3.0]));
        assert_eq!(value(&features, "QL2"), Some(vec![1.0]));
        assert_eq!(value(&features, "QL4"), Some(vec![3.0]));
        let prevalence = value(&features, "QL3").unwrap()[0];
        assert!((prevalence - 8.0 / 11.0).abs() < 1e-12);
        assert_eq!(value(&features, "CS1"), Some(vec![9.0]));
        assert_eq!(value(&features, "CS2"), Some(vec![5.0]));
        let ninth = Some(vec![1.0 / 9.0]);
        assert_eq!(value(&features, "CS3"), ninth);
        assert_eq!(value(&features, "CS4"), Some(vec![4.0 / 9.0]));
        // C4–E4 is an incomplete major triad, D4–F3 an incomplete minor one.
        assert_eq!(value(&features, "CS5"), ninth);
        assert_eq!(value(&features, "CS6"), ninth);
        assert_eq!(value(&features, "CS9"), Some(vec![0.0]));
        // No Forte triad at all: music21 raises.
        assert_eq!(value(&features, "CS11"), None);
        let certainty = value(&features, "K1").unwrap()[0];
        assert!((certainty - 0.782_158_381_325_792_3).abs() < 1e-9);
        let mut no_motion = vec![0.0; 12];
        no_motion[0] = 1.0;
        assert_eq!(value(&features, "CS12"), Some(no_motion));
        assert_eq!(value(&features, "MC1"), Some(vec![0.0]));
    }

    /// music21's Landini test: `3/4 f#4 f# e g2` ends -2, +3.
    #[test]
    fn landini_cadence_ignores_repeated_notes() {
        let mut score = Score::new("landini", 120, 3, 4, 0, 2);
        let sharp = |step: Step| {
            let mut pitch = Pitch::new(step, 4);
            pitch.alter = 1;
            pitch
        };
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(sharp(Step::F), Duration::Quarter),
            Note::new(sharp(Step::F), Duration::Quarter),
            Note::new(Pitch::new(Step::E, 4), Duration::Quarter),
        ];
        score.parts[0].staves[0].measures[1].voices[0] =
            vec![Note::new(Pitch::new(Step::G, 4), Duration::Half)];
        assert_eq!(
            value(&extract_native_features(&score), "MC1"),
            Some(vec![1.0])
        );
        score.parts[0].staves[0].measures[0].voices[0][1] =
            Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
        score.parts[0].staves[0].measures[0].voices[0][2] =
            Note::new(Pitch::new(Step::A, 4), Duration::Quarter);
        assert_eq!(
            value(&extract_native_features(&score), "MC1"),
            Some(vec![0.0])
        );
    }

    #[test]
    fn instrument_features_group_staves_by_instrument_name() {
        let mut score = Score::new("instruments", 120, 4, 4, 0, 1);
        let mut violin = acorde_core::PercussionInstrument::default();
        violin.id = "P1-I1".into();
        violin.name = Some("Violin".into());
        violin.midi_program = Some(40);
        score.parts[0].percussion_instruments = vec![violin];
        let second = score.parts[0].clone();
        score.parts.push(second);
        let mut cello = acorde_core::PercussionInstrument::default();
        cello.id = "P3-I1".into();
        cello.name = Some("Violoncello".into());
        cello.midi_program = Some(42);
        let mut third = score.parts[0].clone();
        third.percussion_instruments = vec![cello];
        score.parts.push(third);
        for (index, part) in score.parts.iter_mut().enumerate() {
            part.staves[0].measures[0].voices[0] = if index == 2 {
                quarters(&[(Step::C, 3), (Step::G, 2)])
            } else {
                quarters(&[(Step::E, 4), (Step::F, 4), (Step::G, 4)])
            };
        }
        let features = extract_features(&score);
        let present = value(&features, "I1").unwrap();
        assert_eq!((present[40], present[42], present[0]), (1.0, 1.0, 0.0));
        assert_eq!(value(&features, "I8"), Some(vec![2.0]));
        let prevalence = value(&features, "I3").unwrap();
        assert_eq!((prevalence[40], prevalence[42]), (0.75, 0.25));
        assert_eq!(value(&features, "I14"), Some(vec![0.75]));
        assert_eq!(value(&features, "I18"), Some(vec![0.25]));
        assert_eq!(value(&features, "I6"), Some(vec![0.25]));

        // An instrument without a MIDI program: music21 raises for I1 and I3.
        score.parts[2].percussion_instruments[0].midi_program = None;
        let features = extract_features(&score);
        assert_eq!(value(&features, "I1"), None);
        assert_eq!(value(&features, "I18"), Some(vec![0.0]));
    }
}
