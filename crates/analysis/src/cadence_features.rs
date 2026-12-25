//! Candidate features for the learned cadence detector.
//!
//! Every sounding slice of [`chordify`] is a candidate arrival. Its features
//! describe the slice and its surroundings in the measure's local key
//! ([`estimate_local_key_regions`]): pitch-class content of the arrival and of
//! the preparation, bass and top-voice motion, metre, rhythmic slowing, rests,
//! fermatas, and the verdict of the phrase rule
//! ([`crate::analyze_phrase_cadences`]). The feature order is part of the
//! trained model, so it only grows at the end with a new model.

use crate::chordify::{SoundingSlice, chordify};
use crate::{
    CadenceKind, analyze_phrase_cadences, estimate_keys_with_aarden_essen_profile,
    estimate_local_key_regions,
};
use acorde_core::{Articulation, KeySignature, NoteAddr, Score};
use std::collections::BTreeMap;

const EPSILON: f64 = 1e-7;
/// Quarter notes of the arrival window.
const ARRIVAL_WINDOW: f64 = 1.0;
/// Quarter notes of the preparation window before the arrival.
const PREPARATION_WINDOW: f64 = 2.0;
/// How far back the previous bass and top note are looked for.
const LOOKBACK: f64 = 4.0;

/// Number of features per candidate.
pub(crate) const FEATURE_COUNT: usize = 12 * 13 + 30;

/// One candidate arrival and its features.
#[derive(Debug, Clone)]
// The learned detector alone reads the key and the evidence.
#[cfg_attr(not(feature = "learned-models"), allow(dead_code))]
pub(crate) struct CadenceCandidate {
    pub measure: usize,
    pub beat: f64,
    pub offset: f64,
    pub local_key: KeySignature,
    pub evidence: Vec<NoteAddr>,
    pub features: Vec<f64>,
}

pub(crate) fn tonic_pitch_class(key: &KeySignature) -> u8 {
    let major = (i32::from(key.fifths) * 7).rem_euclid(12);
    let tonic = if key.mode == "minor" {
        major + 9
    } else {
        major
    };
    (tonic % 12) as u8
}

fn pitch_class(midi: i16) -> u8 {
    midi.rem_euclid(12) as u8
}

/// Duration-weighted pitch-class shares of `slices`, rotated so index 0 is
/// `reference`.
fn profile(slices: &[&SoundingSlice], reference: u8) -> [f64; 12] {
    let mut weights = [0.0; 12];
    let mut total = 0.0;
    for slice in slices {
        let mut seen = 0u16;
        for &midi in &slice.midi {
            let pc = pitch_class(midi);
            if seen & (1 << pc) == 0 {
                seen |= 1 << pc;
                weights[usize::from((pc + 12 - reference) % 12)] += slice.duration;
                total += slice.duration;
            }
        }
    }
    if total > 0.0 {
        for weight in &mut weights {
            *weight /= total;
        }
    }
    weights
}

fn one_hot(index: Option<u8>) -> [f64; 12] {
    let mut out = [0.0; 12];
    if let Some(index) = index {
        out[usize::from(index % 12)] = 1.0;
    }
    out
}

fn has_fermata(score: &Score, addr: &NoteAddr) -> bool {
    score
        .parts
        .get(addr.part)
        .and_then(|part| part.staves.get(addr.staff))
        .and_then(|staff| staff.measures.get(addr.measure))
        .and_then(|measure| measure.voices.get(addr.voice))
        .and_then(|voice| voice.get(addr.note))
        .is_some_and(|note| note.articulations.contains(&Articulation::Fermata))
}

/// Features of every sounding slice that has a local key.
pub(crate) fn cadence_candidates(score: &Score) -> Vec<CadenceCandidate> {
    let slices: Vec<SoundingSlice> = chordify(score)
        .into_iter()
        .filter(|slice| !slice.midi.is_empty())
        .collect();
    if slices.is_empty() {
        return Vec::new();
    }
    let keys: BTreeMap<usize, KeySignature> = estimate_local_key_regions(score)
        .into_iter()
        .map(|estimate| (estimate.measure, estimate.key))
        .collect();
    let rule: BTreeMap<(usize, i64), CadenceKind> = analyze_phrase_cadences(score)
        .into_iter()
        .map(|cadence| {
            (
                (cadence.measure, (cadence.beat * 960.0).round() as i64),
                cadence.kind,
            )
        })
        .collect();
    let global_tonic = estimate_keys_with_aarden_essen_profile(score)
        .first()
        .map(|estimate| tonic_pitch_class(&estimate.key));
    let mut measure_starts: BTreeMap<usize, f64> = BTreeMap::new();
    for slice in &slices {
        measure_starts
            .entry(slice.measure)
            .or_insert(slice.offset - slice.beat);
    }
    let starts: Vec<(usize, f64)> = measure_starts.into_iter().collect();
    let measure_length: BTreeMap<usize, f64> = starts
        .iter()
        .enumerate()
        .map(|(i, &(m, start))| (m, starts.get(i + 1).map_or(4.0, |next| next.1 - start)))
        .collect();
    let last_measure = starts.last().map_or(0, |s| s.0);
    let end = slices
        .last()
        .map_or(0.0, |slice| slice.offset + slice.duration);

    let mut out = Vec::with_capacity(slices.len());
    for i in 0..slices.len() {
        let arrival = &slices[i];
        let Some(key) = keys.get(&arrival.measure) else {
            continue;
        };
        let tonic = tonic_pitch_class(key);
        let minor = key.mode == "minor";
        let bass = pitch_class(arrival.midi[0]);
        let top = pitch_class(*arrival.midi.last().unwrap_or(&arrival.midi[0]));

        // Arrival window: this slice and those that follow within a quarter.
        let mut arrival_span = Vec::new();
        for slice in &slices[i..] {
            if slice.offset >= arrival.offset + ARRIVAL_WINDOW - EPSILON {
                break;
            }
            arrival_span.push(slice);
        }
        // Preparation window: the two quarters before the arrival.
        let mut preparation = Vec::new();
        for slice in slices[..i].iter().rev() {
            if slice.offset + slice.duration <= arrival.offset - PREPARATION_WINDOW + EPSILON {
                break;
            }
            preparation.push(slice);
        }
        // The last bass different from the arrival's within the lookback.
        let previous_bass = slices[..i]
            .iter()
            .rev()
            .take_while(|slice| slice.offset >= arrival.offset - LOOKBACK - EPSILON)
            .map(|slice| pitch_class(slice.midi[0]))
            .find(|&pc| pc != bass);
        let previous_top = i
            .checked_sub(1)
            .map(|j| *slices[j].midi.last().unwrap_or(&slices[j].midi[0]));
        let top_motion = previous_top.map_or(0.0, |previous| {
            f64::from((*arrival.midi.last().unwrap_or(&0) - previous).clamp(-12, 12))
        });
        let bass_motion = i.checked_sub(1).map_or(0.0, |j| {
            f64::from((arrival.midi[0] - slices[j].midi[0]).clamp(-12, 12))
        });
        let same_bass_hold: f64 = slices[i..]
            .iter()
            .take_while(|slice| pitch_class(slice.midi[0]) == bass)
            .map(|slice| slice.duration)
            .sum();
        let same_sonority_hold: f64 = slices[i..]
            .iter()
            .take_while(|slice| slice.midi == arrival.midi)
            .map(|slice| slice.duration)
            .sum();
        let hold_end = slices[i..]
            .iter()
            .take_while(|slice| pitch_class(slice.midi[0]) == bass)
            .last()
            .map_or(arrival.offset + arrival.duration, |slice| {
                slice.offset + slice.duration
            });
        let next_start = slices[i..]
            .iter()
            .find(|slice| pitch_class(slice.midi[0]) != bass)
            .map_or(end, |slice| slice.offset);
        let rest_after = (next_start - hold_end).max(0.0);
        let following_gap = slices.get(i + 1).map_or(0.0, |next| {
            (next.offset - (arrival.offset + arrival.duration)).max(0.0)
        });

        let length = measure_length.get(&arrival.measure).copied().unwrap_or(4.0);
        let before = slices[..i]
            .iter()
            .rev()
            .take_while(|s| s.offset >= arrival.offset - length - EPSILON)
            .count() as f64;
        let after = slices[i + 1..]
            .iter()
            .take_while(|s| s.offset < arrival.offset + length - EPSILON)
            .count() as f64;
        let fermata = arrival.sources.iter().any(|addr| has_fermata(score, addr));
        let beat_key = (arrival.measure, (arrival.beat * 960.0).round() as i64);
        let rule_kind = rule.get(&beat_key);
        let previous_same = i
            .checked_sub(1)
            .is_some_and(|j| slices[j].midi == arrival.midi);
        let beat_fraction = arrival.beat - arrival.beat.floor();
        let next_bass = slices[i..]
            .iter()
            .find(|slice| pitch_class(slice.midi[0]) != bass)
            .map(|slice| pitch_class(slice.midi[0]));
        // The bass before the previous one: skip the arrival's own bass, then
        // the previous bass, and take what comes next (the model reads it so).
        #[allow(clippy::skip_while_next)]
        let earlier_bass = previous_bass.and_then(|previous| {
            slices[..i]
                .iter()
                .rev()
                .take_while(|slice| slice.offset >= arrival.offset - 2.0 * LOOKBACK - EPSILON)
                .map(|slice| pitch_class(slice.midi[0]))
                .skip_while(|&pc| pc == bass)
                .skip_while(|&pc| pc == previous)
                .next()
        });
        let previous_top_pc = previous_top.map(|midi| (pitch_class(midi) + 12 - tonic) % 12);
        let top_midi = *arrival.midi.last().unwrap_or(&arrival.midi[0]);
        let top_hold: f64 = slices[i..]
            .iter()
            .take_while(|slice| slice.midi.last() == Some(&top_midi))
            .map(|slice| slice.duration)
            .sum();
        let next_onset_gap = slices
            .get(i + 1)
            .map_or(0.0, |next| next.offset - arrival.offset);

        let mut features = Vec::with_capacity(FEATURE_COUNT);
        features.extend(one_hot(Some((bass + 12 - tonic) % 12)));
        features.extend(one_hot(Some((top + 12 - tonic) % 12)));
        features.extend(one_hot(Some((top + 12 - bass) % 12)));
        features.extend(one_hot(previous_bass.map(|pc| (pc + 12 - tonic) % 12)));
        features.extend(one_hot(previous_bass.map(|pc| (bass + 12 - pc) % 12)));
        features.extend(one_hot(next_bass.map(|pc| (pc + 12 - tonic) % 12)));
        features.extend(one_hot(earlier_bass.map(|pc| (pc + 12 - tonic) % 12)));
        features.extend(one_hot(previous_top_pc));
        features.extend(one_hot(
            global_tonic.map(|global| (bass + 12 - global) % 12),
        ));
        features.extend(profile(&arrival_span, bass));
        features.extend(profile(&arrival_span, tonic));
        features.extend(profile(&preparation, bass));
        features.extend(profile(&preparation, tonic));
        features.extend([
            f64::from(u8::from(minor)),
            top_motion,
            bass_motion,
            arrival.duration,
            same_bass_hold,
            same_sonority_hold,
            rest_after,
            following_gap,
            arrival.beat,
            length,
            arrival.beat / length.max(EPSILON),
            f64::from(u8::from(arrival.beat.abs() <= EPSILON)),
            beat_fraction,
            before,
            after,
            (after + 1.0) / (before + 1.0),
            f64::from(u8::from(arrival.measure == last_measure)),
            ((last_measure - arrival.measure.min(last_measure)) as f64).min(16.0),
            f64::from(u8::from(fermata)),
            arrival.midi.len() as f64,
            f64::from(u8::from(previous_same)),
            f64::from(u8::from(rule_kind == Some(&CadenceKind::Authentic))),
            f64::from(u8::from(rule_kind == Some(&CadenceKind::Half))),
            f64::from(u8::from(previous_bass.is_none())),
            (end - arrival.offset).min(32.0),
            f64::from(arrival.midi[arrival.midi.len() - 1] - arrival.midi[0]),
            top_hold,
            next_onset_gap,
            global_tonic.map_or(0.0, |global| f64::from((tonic + 12 - global) % 12)),
            f64::from(u8::from(next_bass.is_none())),
        ]);
        debug_assert_eq!(features.len(), FEATURE_COUNT);
        out.push(CadenceCandidate {
            measure: arrival.measure,
            beat: arrival.beat,
            offset: arrival.offset,
            local_key: key.clone(),
            evidence: arrival.sources.clone(),
            features,
        });
    }
    out
}
