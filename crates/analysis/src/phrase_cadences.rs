//! Phrase-level cadence detection on sounding slices with a measure-wise
//! local key (`phrase-bass-dominant-tonic-v1`).
//!
//! The rule was tuned only on the development split of the frozen DCML
//! protocol in `docs/archive/analysis-dcml-cadence-protocol-v1.json`
//! (Corelli trio sonatas, Schumann *Kinderszenen*, Chopin mazurkas). Its
//! constants are fixed; see `docs/music21-analysis-parity.md` for the
//! development and holdout scores.
//!
//! An arrival is a slice where the lowest pitch class changes on a whole
//! quarter-note beat. Pitch-class content is weighted by sounding duration:
//!
//! * **Authentic**: the bass falls a fifth (or rises a fourth) from the
//!   previous bass; the last two quarters over the previous bass contain the
//!   arrival's leading tone and at most 25% of other material than the
//!   dominant seventh chord and the cadential six-four; the first quarter of
//!   the arrival is a major or minor triad on the bass with at most 5% other
//!   material. The arrival root must be a diatonic triad root of the local
//!   key, so tonicized cadences count.
//! * **Half**: a major triad on the local dominant (optionally with its
//!   seventh), held over the same bass for at least two quarters with at most
//!   20% other material.
//!
//! A candidate is kept as a phrase ending only when the top voice doubles the
//! bass pitch class, the arrival is in the last sounding measure, or it lands
//! on a downbeat after which fewer than half as many slices begin within one
//! measure as began in the measure before it.

use crate::chordify::{SoundingSlice, chordify};
use crate::{CadenceKind, estimate_local_keys_with_aarden_essen_profile};
use acorde_core::{KeySignature, NoteAddr, Score};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const EPSILON: f64 = 1e-7;
const RULE_ID: &str = "phrase-bass-dominant-tonic-v1";
const LOCAL_KEY_RADIUS: usize = 4;
const ARRIVAL_WINDOW: f64 = 1.0;
const PREPARATION_WINDOW: f64 = 2.0;
const ARRIVAL_OTHER_MAX: f64 = 0.05;
const PREPARATION_OTHER_MAX: f64 = 0.25;
const HALF_HOLD_MIN: f64 = 2.0;
const HALF_OTHER_MAX: f64 = 0.20;

/// One phrase-ending cadence found by [`analyze_phrase_cadences`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PhraseCadence {
    /// Physical measure of the arrival slice.
    pub measure: usize,
    /// Quarter-note beat of the arrival from the start of its measure.
    pub beat: f64,
    /// Quarter-note offset of the arrival from the start of the score.
    pub offset: f64,
    /// `Authentic` or `Half`.
    pub kind: CadenceKind,
    /// Local key estimate of the arrival measure.
    pub local_key: KeySignature,
    pub rule_id: String,
    /// Notes sounding in the arrival slice.
    pub evidence: Vec<NoteAddr>,
}

struct Slice {
    measure: usize,
    beat: f64,
    offset: f64,
    duration: f64,
    pcs: u16,
    bass: u8,
    top: u8,
    sources: Vec<NoteAddr>,
}

fn pitch_class(midi: i16) -> u8 {
    midi.rem_euclid(12) as u8
}

fn slice_from(raw: SoundingSlice) -> Option<Slice> {
    let bass = *raw.midi.first()?;
    let top = *raw.midi.last()?;
    let pcs = raw
        .midi
        .iter()
        .fold(0_u16, |mask, &m| mask | (1 << pitch_class(m)));
    Some(Slice {
        measure: raw.measure,
        beat: raw.beat,
        offset: raw.offset,
        duration: raw.duration,
        pcs,
        bass: pitch_class(bass),
        top: pitch_class(top),
        sources: raw.sources,
    })
}

fn tonic_pitch_class(key: &KeySignature) -> u8 {
    let major = (i32::from(key.fifths) * 7).rem_euclid(12);
    let tonic = if key.mode == "minor" {
        major + 9
    } else {
        major
    };
    (tonic % 12) as u8
}

fn mask(pcs: &[u8]) -> u16 {
    pcs.iter().fold(0, |m, &pc| m | (1 << (pc % 12)))
}

fn up(pc: u8, interval: u8) -> u8 {
    (pc + interval) % 12
}

/// Share of duration-weighted pitch-class material outside `allowed`.
fn other_share(slices: &[&Slice], allowed: u16) -> f64 {
    let (mut total, mut other) = (0.0, 0.0);
    for slice in slices {
        for pc in 0..12 {
            if slice.pcs & (1 << pc) != 0 {
                total += slice.duration;
                if allowed & (1 << pc) == 0 {
                    other += slice.duration;
                }
            }
        }
    }
    if total == 0.0 { 1.0 } else { other / total }
}

fn union(slices: &[&Slice]) -> u16 {
    slices.iter().fold(0, |m, s| m | s.pcs)
}

fn diatonic_root(relative: u8, minor: bool) -> bool {
    if minor {
        matches!(relative, 0 | 2 | 3 | 5 | 7 | 8 | 10)
    } else {
        matches!(relative, 0 | 2 | 4 | 5 | 7 | 9)
    }
}

/// Locate authentic and half cadences that end phrases.
///
/// Uses [`chordify`] slices and [`estimate_local_keys_with_aarden_essen_profile`]
/// with a radius of four measures. Results are in score order.
pub fn analyze_phrase_cadences(score: &Score) -> Vec<PhraseCadence> {
    let slices: Vec<Slice> = chordify(score).into_iter().filter_map(slice_from).collect();
    let keys: BTreeMap<usize, KeySignature> =
        estimate_local_keys_with_aarden_essen_profile(score, LOCAL_KEY_RADIUS)
            .into_iter()
            .map(|estimate| (estimate.measure, estimate.key))
            .collect();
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
    let last_measure = starts.last().map(|s| s.0);

    let mut found = Vec::new();
    for i in 1..slices.len() {
        let arrival = &slices[i];
        let Some(key) = keys.get(&arrival.measure) else {
            continue;
        };
        if (arrival.beat - arrival.beat.round()).abs() > EPSILON {
            continue;
        }
        let bass = arrival.bass;
        if slices[i - 1].bass == bass {
            continue;
        }
        let tonic = tonic_pitch_class(key);
        let minor = key.mode == "minor";
        let relative = (bass + 12 - tonic) % 12;

        let mut arrival_span = Vec::new();
        let mut held = 0.0;
        for slice in &slices[i..] {
            if slice.bass != bass || held >= ARRIVAL_WINDOW - EPSILON {
                break;
            }
            arrival_span.push(slice);
            held += slice.duration;
        }
        let previous_bass = slices[i - 1].bass;
        let mut preparation = Vec::new();
        let mut prepared = 0.0;
        for slice in slices[..i].iter().rev() {
            if slice.bass != previous_bass || prepared >= PREPARATION_WINDOW - EPSILON {
                break;
            }
            preparation.push(slice);
            prepared += slice.duration;
        }

        let arrival_pcs = union(&arrival_span);
        let major_triad = mask(&[bass, up(bass, 4), up(bass, 7)]);
        let minor_triad = mask(&[bass, up(bass, 3), up(bass, 7)]);
        let is_major = other_share(&arrival_span, major_triad) <= ARRIVAL_OTHER_MAX + EPSILON
            && arrival_pcs & (1 << up(bass, 3)) == 0;
        let is_minor = other_share(&arrival_span, minor_triad) <= ARRIVAL_OTHER_MAX + EPSILON
            && arrival_pcs & (1 << up(bass, 4)) == 0;

        let dominant = mask(&[up(bass, 7), up(bass, 11), up(bass, 2), up(bass, 5)]);
        let cadential_six_four = mask(&[bass, up(bass, 3), up(bass, 4)]);
        let leading_tone = union(&preparation) & (1 << up(bass, 11)) != 0;
        let kind = if (is_major || is_minor)
            && previous_bass == up(bass, 7)
            && leading_tone
            && other_share(&preparation, dominant | cadential_six_four)
                <= PREPARATION_OTHER_MAX + EPSILON
            && diatonic_root(relative, minor)
        {
            Some(CadenceKind::Authentic)
        } else if relative == 7 && is_major {
            let hold: Vec<&Slice> = slices[i..].iter().take_while(|s| s.bass == bass).collect();
            let hold_length: f64 = hold.iter().map(|s| s.duration).sum();
            let allowed = major_triad | (1 << up(bass, 10));
            (hold_length >= HALF_HOLD_MIN - EPSILON
                && other_share(&hold, allowed) <= HALF_OTHER_MAX + EPSILON)
                .then_some(CadenceKind::Half)
        } else {
            None
        };
        let Some(kind) = kind else {
            continue;
        };

        let length = measure_length.get(&arrival.measure).copied().unwrap_or(4.0);
        let before = slices
            .iter()
            .filter(|s| {
                s.offset >= arrival.offset - length - EPSILON && s.offset < arrival.offset - EPSILON
            })
            .count();
        let after = slices
            .iter()
            .filter(|s| {
                s.offset > arrival.offset + EPSILON && s.offset < arrival.offset + length - EPSILON
            })
            .count();
        let slows_on_downbeat = arrival.beat.abs() <= EPSILON && 2 * (after + 1) < before + 1;
        if arrival.top == bass || Some(arrival.measure) == last_measure || slows_on_downbeat {
            found.push(PhraseCadence {
                measure: arrival.measure,
                beat: arrival.beat,
                offset: arrival.offset,
                kind,
                local_key: key.clone(),
                rule_id: RULE_ID.to_string(),
                evidence: arrival.sources.clone(),
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Duration, Note, Pitch, Step};

    fn n(step: Step, octave: i8, duration: Duration) -> Note {
        Note::new(Pitch::new(step, octave), duration)
    }

    /// Three voices, one per entry, each a list of measures.
    fn score(voices: Vec<Vec<Vec<Note>>>) -> Score {
        let measures = u32::try_from(voices[0].len()).unwrap();
        let mut score = Score::new("cadence", 120, 4, 4, 0, measures);
        for (index, voice) in voices.into_iter().enumerate() {
            for (measure, notes) in voice.into_iter().enumerate() {
                score.parts[0].staves[0].measures[measure].voices[index] = notes;
            }
        }
        score
    }

    #[test]
    fn dominant_to_tonic_with_doubled_root_is_authentic() {
        use Duration::{Half, Whole};
        let score = score(vec![
            vec![
                vec![n(Step::E, 5, Half), n(Step::D, 5, Half)],
                vec![n(Step::C, 5, Whole)],
            ],
            vec![
                vec![n(Step::G, 4, Half), n(Step::B, 4, Half)],
                vec![n(Step::E, 4, Whole)],
            ],
            vec![
                vec![n(Step::C, 3, Half), n(Step::G, 2, Half)],
                vec![n(Step::C, 3, Whole)],
            ],
        ]);
        let found = analyze_phrase_cadences(&score);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, CadenceKind::Authentic);
        assert_eq!((found[0].measure, found[0].beat), (1, 0.0));
        assert_eq!(found[0].rule_id, RULE_ID);
    }

    #[test]
    fn missing_leading_tone_is_not_authentic_and_held_dominant_is_half() {
        use Duration::{Half, Whole};
        // V without its leading tone before I: no authentic cadence.
        let plain = score(vec![
            vec![
                vec![n(Step::E, 5, Half), n(Step::D, 5, Half)],
                vec![n(Step::C, 5, Whole)],
            ],
            vec![
                vec![n(Step::G, 4, Half), n(Step::G, 4, Half)],
                vec![n(Step::E, 4, Whole)],
            ],
            vec![
                vec![n(Step::C, 3, Half), n(Step::G, 2, Half)],
                vec![n(Step::C, 3, Whole)],
            ],
        ]);
        assert!(analyze_phrase_cadences(&plain).is_empty());
        // IV - I - V held for a whole bar in C major.
        let half = score(vec![
            vec![
                vec![n(Step::A, 4, Half), n(Step::G, 4, Half)],
                vec![n(Step::B, 4, Whole)],
            ],
            vec![
                vec![n(Step::F, 4, Half), n(Step::E, 4, Half)],
                vec![n(Step::D, 4, Whole)],
            ],
            vec![
                vec![n(Step::F, 3, Half), n(Step::C, 3, Half)],
                vec![n(Step::G, 2, Whole)],
            ],
        ]);
        let found = analyze_phrase_cadences(&half);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, CadenceKind::Half);
        assert_eq!(found[0].measure, 1);
    }
}
