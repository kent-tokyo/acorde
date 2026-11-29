//! Symbolic music features after jSymbolic, as implemented by music21
//! 10.5.2 (`music21.features.jSymbolic`): pitch statistics (P), melodic
//! intervals (M), rhythm and meter (R) and texture (T). Every value is computed
//! the way music21 computes it, including its normalisations and its rules
//! for ties between equally common values.
//!
//! Ties are joined first (music21 `stripTies`). Seconds use the score's
//! tempo map for every part. Instrument features are not included.

use super::{sounding_transpose, vertical_measure_starts, written_staff_measure_events};
use acorde_core::Score;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
}

fn joined_notes(score: &Score) -> Vec<JoinedNote> {
    let starts = vertical_measure_starts(score);
    let mut out: Vec<JoinedNote> = Vec::new();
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
    indexed.into_iter().map(|(note, _)| note).collect()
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

    // Per part, in offset order: single notes for intervals (chords skipped),
    // highest pitch of chords for contour.
    let mut interval_histogram = vec![0usize; 128];
    let mut contours: Vec<Vec<i32>> = Vec::new();
    let staves: usize = score.parts.iter().map(|p| p.staves.len()).sum();
    for part in 0..staves {
        let mut part_notes: Vec<&JoinedNote> = notes.iter().filter(|n| n.part == part).collect();
        part_notes.sort_by_key(|n| n.walk);
        let singles: Vec<i16> = part_notes
            .iter()
            .filter(|n| n.midi.len() == 1)
            .map(|n| n.midi[0])
            .collect();
        for pair in singles.windows(2) {
            let d = (pair[0] - pair[1]).unsigned_abs() as usize;
            if d < 128 {
                interval_histogram[d] += 1;
            }
        }
        let tops: Vec<i32> = part_notes
            .iter()
            .map(|n| i32::from(*n.midi.iter().max().unwrap_or(&0)))
            .collect();
        contours.push(tops.windows(2).map(|w| w[1] - w[0]).collect());
    }
    let interval_total: usize = interval_histogram.iter().sum();
    let fraction = |targets: &[usize]| -> Option<Vec<f64>> {
        (interval_total > 0).then(|| {
            vec![
                targets
                    .iter()
                    .map(|&t| interval_histogram[t])
                    .sum::<usize>() as f64
                    / interval_total as f64,
            ]
        })
    };
    let one = |v: f64| Some(vec![v]);

    let mut features = Vec::new();
    let mut push = |id: &str, name: &str, values: Option<Vec<f64>>| {
        features.push(FeatureValue {
            id: id.to_string(),
            name: name.to_string(),
            values,
        });
    };

    // Melodic intervals.
    push(
        "M1",
        "MelodicIntervalHistogram",
        normalized(interval_histogram.iter().map(|&v| v as f64).collect()),
    );
    let max_interval = argmax(&interval_histogram);
    let mut without_max = interval_histogram.clone();
    without_max[max_interval] = 0;
    let second_interval = argmax(&without_max);
    push(
        "M2",
        "AverageMelodicInterval",
        (interval_total > 0).then(|| {
            vec![
                interval_histogram
                    .iter()
                    .enumerate()
                    .map(|(i, &c)| (i * c) as f64)
                    .sum::<f64>()
                    / interval_total as f64,
            ]
        }),
    );
    push("M3", "MostCommonMelodicInterval", one(max_interval as f64));
    push(
        "M4",
        "DistanceBetweenMostCommonMelodicIntervals",
        one(max_interval.abs_diff(second_interval) as f64),
    );
    push(
        "M5",
        "MostCommonMelodicIntervalPrevalence",
        (interval_total > 0)
            .then(|| vec![interval_histogram[max_interval] as f64 / interval_total as f64]),
    );
    push(
        "M6",
        "RelativeStrengthOfMostCommonIntervals",
        (interval_total > 0).then(|| {
            let t = interval_total as f64;
            vec![
                (without_max[second_interval] as f64 / t)
                    / (interval_histogram[max_interval] as f64 / t),
            ]
        }),
    );
    push(
        "M7",
        "NumberOfCommonMelodicIntervals",
        (interval_total > 0).then(|| {
            vec![
                interval_histogram
                    .iter()
                    .filter(|&&c| c as f64 / interval_total as f64 >= 0.09)
                    .count() as f64,
            ]
        }),
    );
    let arpeggio = fraction(&[0, 3, 4, 7, 10, 11, 12, 15, 16]);
    push(
        "M8",
        "AmountOfArpeggiation",
        if interval_total == 0 {
            one(0.0)
        } else if arpeggio.as_ref().is_some_and(|v| v[0] == 0.0) {
            None
        } else {
            arpeggio
        },
    );
    push(
        "M9",
        "RepeatedNotes",
        if interval_total == 0 {
            one(0.0)
        } else {
            fraction(&[0])
        },
    );
    push("m10", "ChromaticMotion", fraction(&[1]));
    push("M11", "StepwiseMotion", fraction(&[1, 2]));
    push("M12", "MelodicThirds", fraction(&[3, 4]));
    push("M13", "MelodicFifths", fraction(&[7]));
    push("M14", "MelodicTritones", fraction(&[6]));
    push(
        "M15",
        "MelodicOctaves",
        fraction(&[12, 24, 48, 60, 72, 84, 96, 108, 120]),
    );
    let (rising, falling) = contours.iter().flatten().fold((0, 0), |(r, f), &c| {
        (r + usize::from(c > 0), f + usize::from(c < 0))
    });
    push(
        "m17",
        "DirectionOfMotion",
        (rising + falling > 0).then(|| vec![rising as f64 / (rising + falling) as f64]),
    );
    let (mut changes, mut non_unison, mut arc_sum, mut size_changes) =
        (0usize, 0usize, 0i64, 0usize);
    for contour in &contours {
        let mut direction = 0i32;
        for &interval in contour {
            if interval != 0 {
                non_unison += 1;
            }
            if (direction == 1 && interval < 0) || (direction == -1 && interval > 0) {
                changes += 1;
                direction = -direction;
            } else if direction == 0 && interval != 0 {
                direction = interval.signum();
            }
        }
        let mut direction = 0i32;
        let mut arc = 0i64;
        for &interval in contour {
            let size = i64::from(interval.abs());
            if direction != 0 && interval.signum() == direction {
                arc += size;
            } else if direction != 0 && interval != 0 {
                arc_sum += arc;
                size_changes += 1;
                direction = -direction;
                arc = size;
            } else if direction == 0 && interval != 0 {
                direction = interval.signum();
                arc += size;
            }
        }
    }
    push(
        "M18",
        "DurationOfMelodicArcs",
        one(if changes == 0 {
            0.0
        } else {
            non_unison as f64 / changes as f64
        }),
    );
    push(
        "M19",
        "SizeOfMelodicArcs",
        one(if size_changes == 0 {
            0.0
        } else {
            arc_sum as f64 / size_changes as f64
        }),
    );

    // Rhythm in seconds (one entry per joined note or chord).
    let tempo = TempoMap::new(score);
    let timed: Vec<(usize, f64, f64)> = notes
        .iter()
        .map(|n| (n.part, tempo.seconds(n.start), tempo.seconds(n.end)))
        .collect();
    let durations: Vec<f64> = timed.iter().map(|t| t.2 - t.1).collect();
    let has_notes = !timed.is_empty();
    let last_end = timed.iter().map(|t| t.2).fold(0.0, f64::max);
    push(
        "R15",
        "NoteDensity",
        one(if has_notes {
            timed.len() as f64 / last_end
        } else {
            0.0
        }),
    );
    push(
        "R17",
        "AverageNoteDuration",
        has_notes.then(|| vec![durations.iter().sum::<f64>() / durations.len() as f64]),
    );
    push(
        "R18",
        "VariabilityOfNoteDuration",
        has_notes.then(|| vec![pstdev(&durations)]),
    );
    push(
        "R19",
        "MaximumNoteDuration",
        has_notes.then(|| vec![durations.iter().copied().fold(0.0, f64::max)]),
    );
    push(
        "R20",
        "MinimumNoteDuration",
        has_notes.then(|| vec![durations.iter().copied().fold(f64::INFINITY, f64::min)]),
    );
    push(
        "R21",
        "StaccatoIncidence",
        has_notes.then(|| {
            vec![durations.iter().filter(|&&d| d < 0.10).count() as f64 / durations.len() as f64]
        }),
    );
    let gaps = |onsets: &mut Vec<f64>| -> Vec<f64> {
        onsets.sort_by(f64::total_cmp);
        onsets
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|d| d.abs() > EPSILON)
            .collect()
    };
    let all_gaps = gaps(&mut timed.iter().map(|t| t.1).collect());
    push(
        "R22",
        "AverageTimeBetweenAttacks",
        (!all_gaps.is_empty()).then(|| vec![all_gaps.iter().sum::<f64>() / all_gaps.len() as f64]),
    );
    push(
        "R23",
        "VariabilityOfTimeBetweenAttacks",
        (!all_gaps.is_empty()).then(|| vec![pstdev(&all_gaps)]),
    );
    let staff_count: usize = score.parts.iter().map(|p| p.staves.len()).sum();
    let per_part: Option<Vec<Vec<f64>>> = (0..staff_count)
        .map(|part| {
            let g = gaps(&mut timed.iter().filter(|t| t.0 == part).map(|t| t.1).collect());
            (!g.is_empty()).then_some(g)
        })
        .collect();
    let per_part = per_part.filter(|parts| !parts.is_empty());
    push(
        "R24",
        "AverageTimeBetweenAttacksForEachVoice",
        per_part.as_ref().map(|parts| {
            vec![
                parts
                    .iter()
                    .map(|g| g.iter().sum::<f64>() / g.len() as f64)
                    .sum::<f64>()
                    / parts.len() as f64,
            ]
        }),
    );
    push(
        "R25",
        "AverageVariabilityOfTimeBetweenAttacksForEachVoice",
        per_part
            .as_ref()
            .map(|parts| vec![parts.iter().map(|g| pstdev(g)).sum::<f64>() / parts.len() as f64]),
    );
    push("R30", "InitialTempo", one(tempo.initial_bpm()));

    // Meter.
    let mut meters = vec![score.settings.time_signature.clone()];
    if let Some(staff) = score.parts.first().and_then(|p| p.staves.first()) {
        for (index, measure) in staff.measures.iter().enumerate() {
            if let Some(ts) = &measure.time_sig {
                if index == 0 {
                    meters[0] = ts.clone();
                } else {
                    meters.push(ts.clone());
                }
            }
        }
    }
    let first = &meters[0];
    push(
        "R31",
        "InitialTimeSignature",
        Some(vec![
            f64::from(first.numerator),
            f64::from(first.denominator),
        ]),
    );
    push(
        "R32",
        "CompoundOrSimpleMeter",
        one(f64::from(first.numerator > 3 && first.numerator % 3 == 0)),
    );
    push("R33", "TripleMeter", one(f64::from(first.numerator == 3)));
    push(
        "R34",
        "QuintupleMeter",
        one(f64::from(first.numerator == 5)),
    );
    let ratio = |ts: &acorde_core::TimeSignature| {
        f64::from(ts.numerator) / f64::from(ts.denominator.max(1))
    };
    push(
        "R35",
        "ChangesOfMeter",
        one(f64::from(
            meters[1..]
                .iter()
                .any(|ts| (ratio(ts) - ratio(first)).abs() > EPSILON),
        )),
    );

    push("R36", "Duration", has_notes.then(|| vec![last_end]));

    // Texture: distinct parts sounding in each slice of the tie-joined score.
    let mut boundaries: Vec<f64> = notes
        .iter()
        .filter(|n| n.end - n.start > EPSILON)
        .flat_map(|n| [n.start, n.end])
        .collect();
    boundaries.sort_by(f64::total_cmp);
    boundaries.dedup_by(|a, b| (*a - *b).abs() < EPSILON);
    let voices: Vec<f64> = boundaries
        .windows(2)
        .filter_map(|w| {
            let mut parts: Vec<usize> = notes
                .iter()
                .filter(|n| n.start <= w[0] + EPSILON && n.end >= w[1] - EPSILON)
                .map(|n| n.part)
                .collect();
            parts.dedup();
            parts.sort_unstable();
            parts.dedup();
            (!parts.is_empty()).then_some(parts.len() as f64)
        })
        .collect();
    push(
        "T1",
        "MaximumNumberOfIndependentVoices",
        one(voices.iter().copied().fold(0.0, f64::max)),
    );
    push(
        "T2",
        "AverageNumberOfIndependentVoices",
        (!voices.is_empty()).then(|| vec![voices.iter().sum::<f64>() / voices.len() as f64]),
    );
    push(
        "T3",
        "VariabilityOfNumberOfIndependentVoices",
        (!voices.is_empty()).then(|| vec![pstdev(&voices)]),
    );

    // Pitch statistics.
    let has_pitches = !pitches.is_empty();
    let pitch_total = midi_counter.total() as f64;
    let common = midi_counter.most_common();
    push(
        "P1",
        "MostCommonPitchPrevalence",
        has_pitches.then(|| vec![common[0].1 as f64 / pitch_total]),
    );
    let pc_max = argmax(&pc_histogram);
    let mut pc_without = pc_histogram.clone();
    pc_without[pc_max] = 0;
    let pc_second = argmax(&pc_without);
    push(
        "P2",
        "MostCommonPitchClassPrevalence",
        has_pitches.then(|| vec![pc_histogram[pc_max] as f64 / pitch_total]),
    );
    push(
        "P3",
        "RelativeStrengthOfTopPitches",
        one(if common.len() >= 2 {
            common[1].1 as f64 / common[0].1 as f64
        } else {
            0.0
        }),
    );
    push(
        "P4",
        "RelativeStrengthOfTopPitchClasses",
        has_pitches.then(|| vec![pc_without[pc_second] as f64 / pc_histogram[pc_max] as f64]),
    );
    push(
        "P5",
        "IntervalBetweenStrongestPitches",
        one(if common.len() >= 2 {
            f64::from((common[1].0 - common[0].0).abs())
        } else {
            0.0
        }),
    );
    push(
        "P6",
        "IntervalBetweenStrongestPitchClasses",
        one(pc_max.abs_diff(pc_second) as f64),
    );
    push(
        "P7",
        "NumberOfCommonPitches",
        one(common
            .iter()
            .filter(|(_, c)| *c as f64 / pitch_total >= 0.09)
            .count() as f64),
    );
    // music21 enumerates the Counter's keys here, so it counts MIDI numbers >= 1.
    push(
        "P8",
        "PitchVariety",
        one(midi_counter.0.iter().filter(|(p, _)| *p >= 1).count() as f64),
    );
    push(
        "P9",
        "PitchClassVariety",
        one(pc_histogram.iter().filter(|&&c| c >= 1).count() as f64),
    );
    let lowest = pitches.iter().copied().min();
    let highest = pitches.iter().copied().max();
    push(
        "P10",
        "Range",
        lowest.zip(highest).map(|(lo, hi)| vec![f64::from(hi - lo)]),
    );
    push(
        "P11",
        "MostCommonPitch",
        one(common.first().map_or(0.0, |(p, _)| f64::from(*p))),
    );
    push(
        "P12",
        "PrimaryRegister",
        has_pitches.then(|| {
            vec![pitches.iter().map(|&p| f64::from(p)).sum::<f64>() / pitches.len() as f64]
        }),
    );
    let register = |lo: i16, hi: i16| -> Option<Vec<f64>> {
        has_pitches.then(|| {
            vec![pitches.iter().filter(|&&p| p >= lo && p <= hi).count() as f64 / pitch_total]
        })
    };
    push("P13", "ImportanceOfBassRegister", register(i16::MIN, 54));
    push("P14", "ImportanceOfMiddleRegister", register(55, 72));
    push("P15", "ImportanceOfHighRegister", register(73, i16::MAX));
    push("P16", "MostCommonPitchClass", one(pc_max as f64));
    let mut basic = vec![0.0; 128];
    for &(p, c) in &midi_counter.0 {
        if (0..128).contains(&p) {
            basic[p as usize] = c as f64;
        }
    }
    push("P19", "BasicPitchHistogram", normalized(basic));
    let mut rotated = vec![0.0; 12];
    for (i, &c) in pc_histogram.iter().enumerate() {
        rotated[(i + 12 - pc_max) % 12] = c as f64;
    }
    push("P20", "PitchClassDistribution", normalized(rotated));
    let mut fifths = vec![0.0; 12];
    for (i, &c) in pc_histogram.iter().enumerate() {
        fifths[(i * 7) % 12] = c as f64;
    }
    push("P21", "FifthsPitchHistogram", normalized(fifths));
    features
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
}
