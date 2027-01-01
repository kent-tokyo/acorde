//! Distance and similarity between two scores, with measures aligned automatically.
//!
//! [`compare_musical_positions`](super::musical_diff::compare_musical_positions) matches measures
//! by index, so one inserted bar stops the comparison. [`score_distance`] first aligns the bar
//! sequences, then compares the notes of each aligned pair with the same note matching.
//!
//! The idea of reporting a time distance and a notation edit distance follows TSM diff
//! (Wang and Jacquemard, arXiv:2610.38545). The paper does not give its costs or how it combines
//! the two, so the definitions below are Acorde's own and its numbers are not comparable.
//!
//! * **Time distance**: for each voice, the total length in quarter notes of the spans where the
//!   sounding pitches or the note boundaries differ. A bar present on one side only counts its
//!   whole length. `time_ratio` divides it by the voiced length of the longer score.
//! * **Edit distance**: 1 for an added or removed note, 0.5 for each differing domain (pitch,
//!   timing, notation) of a changed note and 0.5 for each changed bar attribute. `edit_ratio`
//!   divides it by the notes of both scores together. Engraving choices (stem direction, beams,
//!   sides of dynamics and hairpins) are listed in `changes` but cost nothing, and a bar's
//!   `source_voice_numbers` bookkeeping is ignored.
//! * **Similarity**: `100 * (1 - (time_ratio + edit_ratio) / 2)`, each ratio capped at 1.

use super::musical_diff::{
    MusicalChange, MusicalChangeKind, MusicalComparisonDiagnostic, MusicalComparisonResult,
    VoiceAddr, VoiceCorrespondence, all_voices, canonical, cents, compare_voice_measure, note_addr,
    timed, unmatched_change, voice_at,
};
use super::score::{Measure, Score};
use crate::canonical_json::to_vec_without;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Version of the [`ScoreDistance`] contract.
pub const SCORE_DISTANCE_CONTRACT_VERSION: u16 = 1;
/// Largest alignment table, in cells, after equal leading and trailing bars are set aside.
pub const SCORE_DISTANCE_MAX_CELLS: usize = 1_000_000;

const EPSILON: f64 = 1e-8;
/// The fields `canonical` removes.
const ID_AND_OFFSET_FIELDS: [&str; 5] = ["id", "offset_x", "offset_y", "relative_x", "relative_y"];
/// Note fields that only say how a note is engraved.
const ENGRAVING_FIELDS: [&str; 6] = [
    "beam",
    "dynamic_above",
    "explicit_unbeamed",
    "hairpin_above",
    "secondary_beams",
    "stem_up",
];

/// One row of the bar alignment. One side is `None` for an inserted or removed bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MeasureAlignment {
    pub reference: Option<usize>,
    pub current: Option<usize>,
    /// The two bars differ, or the bar exists on one side only.
    pub changed: bool,
}

/// Changed attributes, such as the key or a barline, of an aligned pair of bars.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MeasureChange {
    pub part: usize,
    pub staff: usize,
    pub reference: usize,
    pub current: usize,
    pub changed_fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScoreDistance {
    pub contract_version: u16,
    pub measure_alignment: Vec<MeasureAlignment>,
    pub changes: Vec<MusicalChange>,
    pub measure_changes: Vec<MeasureChange>,
    pub diagnostics: Vec<MusicalComparisonDiagnostic>,
    /// Quarter notes, summed over voices.
    pub time_distance_quarters: f64,
    pub time_ratio: f64,
    pub edit_distance: f64,
    pub edit_ratio: f64,
    /// 0 to 100; 100 means no difference was found.
    pub similarity: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum ScoreDistanceError {
    #[error("the differing parts of the scores are too long to align ({0} by {1} bars)")]
    TooLarge(usize, usize),
}

/// What one bar holds, across every voice, for alignment.
struct BarKey {
    /// `(voice, onset in 1/960 quarters, length, pitches)` of each timed note.
    sounds: BTreeMap<(VoiceAddr, i64, i64, Vec<i32>), usize>,
    /// Full written content, equal only for identical bars.
    written: Vec<u8>,
}

fn ticks(beats: f64) -> i64 {
    (beats * 960.0).round() as i64
}

fn measure_count(score: &Score) -> usize {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0)
}

fn measure_at(score: &Score, part: usize, staff: usize, measure: usize) -> Option<&Measure> {
    score
        .parts
        .get(part)?
        .staves
        .get(staff)?
        .measures
        .get(measure)
}

/// A bar's attributes other than its notes and printed number.
fn attributes(measure: &Measure) -> BTreeMap<String, Value> {
    let mut value = serde_json::to_value(measure).unwrap_or(Value::Null);
    canonical(&mut value);
    match value {
        Value::Object(fields) => fields
            .into_iter()
            .filter(|(name, _)| {
                !["voices", "number", "source_voice_numbers"].contains(&name.as_str())
            })
            .collect(),
        _ => BTreeMap::new(),
    }
}

fn bar_keys(score: &Score) -> Vec<BarKey> {
    (0..measure_count(score))
        .map(|index| {
            let mut sounds = BTreeMap::new();
            let mut written = Vec::new();
            for (part, item) in score.parts.iter().enumerate() {
                for (staff, content) in item.staves.iter().enumerate() {
                    let Some(measure) = content.measures.get(index) else {
                        continue;
                    };
                    // The bar as `canonical` leaves it, without its printed number and without
                    // building a `Value` tree, which cost most of the comparison.
                    written.extend_from_slice(format!("{part}:{staff}:").as_bytes());
                    written.extend_from_slice(&to_vec_without(
                        measure,
                        &ID_AND_OFFSET_FIELDS,
                        Some("number"),
                    ));
                    written.push(b';');
                    for (voice, notes) in measure.voices.iter().enumerate() {
                        let address = VoiceAddr { part, staff, voice };
                        for entry in timed(notes) {
                            let key = (
                                address,
                                ticks(entry.onset),
                                ticks(entry.note.beats()),
                                cents(entry.note),
                            );
                            *sounds.entry(key).or_insert(0) += 1;
                        }
                    }
                }
            }
            BarKey { sounds, written }
        })
        .collect()
}

/// 0 for identical bars, up to 2 (the price of removing one bar and adding another).
fn substitution_cost(a: &BarKey, b: &BarKey) -> f64 {
    if a.written == b.written {
        return 0.0;
    }
    let total: usize = a.sounds.values().sum::<usize>() + b.sounds.values().sum::<usize>();
    let shared: usize = a
        .sounds
        .iter()
        .map(|(key, count)| b.sounds.get(key).map_or(0, |other| (*count).min(*other)))
        .sum();
    let unlike = if total == 0 {
        0.0
    } else {
        1.0 - 2.0 * shared as f64 / total as f64
    };
    // Bars that sound alike but are written differently still cost something.
    0.1 + 1.9 * unlike
}

fn align(a: &[BarKey], b: &[BarKey]) -> Result<Vec<MeasureAlignment>, ScoreDistanceError> {
    let same = |x: &BarKey, y: &BarKey| x.written == y.written;
    let head = a.iter().zip(b).take_while(|(x, y)| same(x, y)).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| same(x, y))
        .count();
    let (inner_a, inner_b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let (n, m) = (inner_a.len(), inner_b.len());
    if (n + 1).saturating_mul(m + 1) > SCORE_DISTANCE_MAX_CELLS {
        return Err(ScoreDistanceError::TooLarge(n, m));
    }
    let width = m + 1;
    let mut cost = vec![0.0_f64; (n + 1) * width];
    for i in 0..=n {
        for j in 0..=m {
            if i == 0 || j == 0 {
                cost[i * width + j] = (i + j) as f64;
                continue;
            }
            let pair =
                cost[(i - 1) * width + j - 1] + substitution_cost(&inner_a[i - 1], &inner_b[j - 1]);
            cost[i * width + j] = pair
                .min(cost[(i - 1) * width + j] + 1.0)
                .min(cost[i * width + j - 1] + 1.0);
        }
    }
    let row = |reference: Option<usize>, current: Option<usize>, changed| MeasureAlignment {
        reference,
        current,
        changed,
    };
    let mut middle = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 {
            let step = substitution_cost(&inner_a[i - 1], &inner_b[j - 1]);
            // A pair with nothing in common is reported as a removal and an addition.
            if step < 2.0 - EPSILON
                && (cost[i * width + j] - cost[(i - 1) * width + j - 1] - step).abs() < EPSILON
            {
                middle.push(row(Some(head + i - 1), Some(head + j - 1), step > 0.0));
                i -= 1;
                j -= 1;
                continue;
            }
        }
        if i > 0
            && (j == 0 || (cost[i * width + j] - cost[(i - 1) * width + j] - 1.0).abs() < EPSILON)
        {
            middle.push(row(Some(head + i - 1), None, true));
            i -= 1;
        } else if j > 0
            && (i == 0 || (cost[i * width + j] - cost[i * width + j - 1] - 1.0).abs() < EPSILON)
        {
            middle.push(row(None, Some(head + j - 1), true));
            j -= 1;
        } else {
            // The best step is a pair with nothing in common.
            middle.push(row(None, Some(head + j - 1), true));
            middle.push(row(Some(head + i - 1), None, true));
            i -= 1;
            j -= 1;
        }
    }
    middle.reverse();
    let mut rows: Vec<_> = (0..head).map(|i| row(Some(i), Some(i), false)).collect();
    rows.append(&mut middle);
    rows.extend((0..tail).map(|k| row(Some(a.len() - tail + k), Some(b.len() - tail + k), false)));
    Ok(rows)
}

/// `(start, end, pitches)` of every timed note of a voice in a bar; rests have no pitches.
fn spans(score: &Score, voice: VoiceAddr, measure: usize) -> Vec<(i64, i64, Vec<i32>)> {
    voice_at(score, voice, measure)
        .map(|notes| {
            timed(notes)
                .iter()
                .filter(|entry| entry.note.beats() > 0.0)
                .map(|entry| {
                    (
                        ticks(entry.onset),
                        ticks(entry.onset + entry.note.beats()),
                        cents(entry.note),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn voiced_ticks(spans: &[(i64, i64, Vec<i32>)]) -> i64 {
    spans.iter().map(|(_, end, _)| *end).max().unwrap_or(0)
}

/// Total length of the spans where two voices of a bar differ.
fn differing_ticks(a: &[(i64, i64, Vec<i32>)], b: &[(i64, i64, Vec<i32>)]) -> i64 {
    let cuts: BTreeSet<i64> = a
        .iter()
        .chain(b)
        .flat_map(|(start, end, _)| [*start, *end])
        .collect();
    let cuts: Vec<_> = cuts.into_iter().collect();
    // A rest and an absent note are the same silence.
    let state = |spans: &'_ [(i64, i64, Vec<i32>)], at: i64| {
        spans
            .iter()
            .find(|(start, end, pitches)| *start <= at && at < *end && !pitches.is_empty())
            .cloned()
    };
    cuts.windows(2)
        .filter(|pair| state(a, pair[0]) != state(b, pair[0]))
        .map(|pair| pair[1] - pair[0])
        .sum()
}

/// 0.5 per differing domain; a notation difference made only of engraving choices is free.
fn modified_cost(change: &MusicalChange) -> f64 {
    let written = change
        .changed_fields
        .iter()
        .any(|field| field != "onset_beats" && !ENGRAVING_FIELDS.contains(&field.as_str()));
    let domains = change
        .domains
        .iter()
        .filter(|domain| *domain != "notation" || written)
        .count();
    0.5 * domains as f64
}

/// Every voice present in either score, paired by part, staff and voice number.
fn voice_union(reference: &Score, current: &Score) -> BTreeSet<VoiceAddr> {
    all_voices(reference)
        .into_iter()
        .chain(all_voices(current))
        .collect()
}

/// Compare two scores after aligning their bars. Neither score is changed.
///
/// Parts, staves and voices are paired by their position.
pub fn score_distance(
    reference: &Score,
    current: &Score,
) -> Result<ScoreDistance, ScoreDistanceError> {
    let alignment = align(&bar_keys(reference), &bar_keys(current))?;
    let mut notes = MusicalComparisonResult::default();
    let mut measure_changes = Vec::new();
    let voices = voice_union(reference, current);
    let (mut differing, mut total_a, mut total_b) = (0_i64, 0_i64, 0_i64);
    for row in &alignment {
        for &voice in &voices {
            let a = row
                .reference
                .map(|m| spans(reference, voice, m))
                .unwrap_or_default();
            let b = row
                .current
                .map(|m| spans(current, voice, m))
                .unwrap_or_default();
            total_a += voiced_ticks(&a);
            total_b += voiced_ticks(&b);
            differing += match (row.reference, row.current) {
                (Some(_), Some(_)) => differing_ticks(&a, &b),
                _ => voiced_ticks(&a) + voiced_ticks(&b),
            };
        }
        match (row.reference, row.current) {
            (Some(r), Some(c)) => {
                if !row.changed {
                    continue;
                }
                for &voice in &voices {
                    let pair = VoiceCorrespondence {
                        reference: voice,
                        current: voice,
                    };
                    compare_voice_measure(reference, current, &pair, (r, c), &[], &mut notes);
                }
                for (part, item) in reference.parts.iter().enumerate() {
                    for staff in 0..item.staves.len() {
                        let (Some(a), Some(b)) = (
                            measure_at(reference, part, staff, r),
                            measure_at(current, part, staff, c),
                        ) else {
                            continue;
                        };
                        let (a, b) = (attributes(a), attributes(b));
                        let changed_fields: BTreeSet<_> = a
                            .keys()
                            .chain(b.keys())
                            .filter(|name| a.get(*name) != b.get(*name))
                            .cloned()
                            .collect();
                        if !changed_fields.is_empty() {
                            measure_changes.push(MeasureChange {
                                part,
                                staff,
                                reference: r,
                                current: c,
                                changed_fields: changed_fields.into_iter().collect(),
                            });
                        }
                    }
                }
            }
            (r, c) => {
                let (score, measure, kind) = match (r, c) {
                    (Some(m), _) => (reference, m, MusicalChangeKind::Removed),
                    (_, Some(m)) => (current, m, MusicalChangeKind::Added),
                    _ => continue,
                };
                for &voice in &voices {
                    for entry in timed(voice_at(score, voice, measure).unwrap_or(&[])) {
                        notes.changes.push(unmatched_change(
                            kind,
                            note_addr(voice, measure, entry.index),
                            entry.onset,
                        ));
                    }
                }
            }
        }
    }
    let note_count = |score: &Score| {
        score
            .parts
            .iter()
            .flat_map(|part| &part.staves)
            .flat_map(|staff| &staff.measures)
            .flat_map(|measure| &measure.voices)
            .map(Vec::len)
            .sum::<usize>()
    };
    let edit_distance = notes
        .changes
        .iter()
        .map(|change| match change.kind {
            MusicalChangeKind::Modified => modified_cost(change),
            _ => 1.0,
        })
        .sum::<f64>()
        + 0.5
            * measure_changes
                .iter()
                .map(|change| change.changed_fields.len())
                .sum::<usize>() as f64;
    let ratio = |part: f64, whole: f64| {
        if part <= 0.0 {
            0.0
        } else if whole <= 0.0 {
            1.0
        } else {
            (part / whole).min(1.0)
        }
    };
    let time_ratio = ratio(differing as f64, total_a.max(total_b) as f64);
    let edit_ratio = ratio(
        edit_distance,
        (note_count(reference) + note_count(current)) as f64,
    );
    Ok(ScoreDistance {
        contract_version: SCORE_DISTANCE_CONTRACT_VERSION,
        measure_alignment: alignment,
        changes: notes.changes,
        measure_changes,
        diagnostics: notes.diagnostics,
        time_distance_quarters: differing as f64 / 960.0,
        time_ratio,
        edit_distance,
        edit_ratio,
        similarity: 100.0 * (1.0 - (time_ratio + edit_ratio) / 2.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Duration, Note, Pitch};

    fn score(bars: &[[u8; 4]]) -> Score {
        let mut score = Score::new("distance", 120, 4, 4, 0, bars.len() as u32);
        for (measure, bar) in score.parts[0].staves[0].measures.iter_mut().zip(bars) {
            measure.voices[0] = bar
                .iter()
                .map(|&midi| Note::new(Pitch::from_midi(midi, false), Duration::Quarter))
                .collect();
        }
        score
    }

    const BARS: [[u8; 4]; 3] = [[60, 62, 64, 65], [67, 69, 71, 72], [74, 76, 77, 79]];

    #[test]
    fn equal_scores_have_no_distance() {
        let a = score(&BARS);
        let result = score_distance(&a, &a.clone()).unwrap();
        assert_eq!(result.similarity, 100.0);
        assert_eq!(result.edit_distance, 0.0);
        assert_eq!(result.time_distance_quarters, 0.0);
        assert!(result.changes.is_empty() && result.measure_changes.is_empty());
        let empty = Score::new("empty", 120, 4, 4, 0, 0);
        assert_eq!(score_distance(&empty, &empty).unwrap().similarity, 100.0);
    }

    #[test]
    fn an_inserted_bar_is_the_only_change_in_both_directions() {
        let reference = score(&BARS);
        let current = score(&[BARS[0], [48, 50, 52, 53], BARS[1], BARS[2]]);
        let result = score_distance(&reference, &current).unwrap();
        let inserted: Vec<_> = result
            .measure_alignment
            .iter()
            .filter(|row| row.changed)
            .collect();
        assert_eq!(inserted.len(), 1);
        assert_eq!(
            (inserted[0].reference, inserted[0].current),
            (None, Some(1))
        );
        assert_eq!(result.changes.len(), 4);
        assert!(
            result
                .changes
                .iter()
                .all(|change| change.kind == MusicalChangeKind::Added)
        );
        assert_eq!(result.time_distance_quarters, 4.0);
        let back = score_distance(&current, &reference).unwrap();
        assert_eq!(back.similarity, result.similarity);
        assert!(
            back.changes
                .iter()
                .all(|change| change.kind == MusicalChangeKind::Removed)
        );
    }

    #[test]
    fn one_wrong_pitch_costs_its_own_length_only() {
        let reference = score(&BARS);
        let current = score(&[BARS[0], [67, 69, 70, 72], BARS[2]]);
        let result = score_distance(&reference, &current).unwrap();
        assert_eq!(result.changes.len(), 1);
        assert_eq!(result.changes[0].kind, MusicalChangeKind::Modified);
        assert_eq!(result.time_distance_quarters, 1.0);
        assert!(result.similarity > 90.0 && result.similarity < 100.0);
    }

    #[test]
    fn a_changed_barline_is_a_measure_change() {
        let reference = score(&BARS);
        let mut current = reference.clone();
        current.parts[0].staves[0].measures[1].barline_right = crate::Barline::Double;
        let result = score_distance(&reference, &current).unwrap();
        assert!(result.changes.is_empty());
        assert_eq!(result.measure_changes.len(), 1);
        assert_eq!(result.measure_changes[0].changed_fields, ["barline_right"]);
        assert_eq!(result.edit_distance, 0.5);
    }

    #[test]
    fn engraving_choices_are_listed_but_cost_nothing() {
        let reference = score(&BARS);
        let mut current = reference.clone();
        current.parts[0].staves[0].measures[0].voices[0][0].stem_up = Some(false);
        let result = score_distance(&reference, &current).unwrap();
        assert_eq!(result.changes.len(), 1);
        assert_eq!(result.edit_distance, 0.0);
        assert_eq!(result.similarity, 100.0);
    }

    #[test]
    fn unrelated_scores_are_far_apart() {
        let result =
            score_distance(&score(&[[60, 60, 60, 60]]), &score(&[[71, 71, 71, 71]])).unwrap();
        assert!(result.similarity < 30.0, "{}", result.similarity);
    }
}
