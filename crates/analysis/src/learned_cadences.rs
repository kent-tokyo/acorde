//! A learned cadence detector (`dcml-learned-cadence-v1`).
//!
//! Gradient-boosted trees (150 rounds, 8 leaves, four classes: none,
//! authentic, half, other) read the candidate features of
//! [`crate::cadence_features`] at every sounding slice. They were trained on
//! the development split of the frozen DCML cadence protocol v3
//! (`docs/archive/analysis-dcml-cadence-protocol-v3.json`: Corelli,
//! Schumann, Chopin, Grieg, Tchaikovsky, Dvořák, J. C. Bach, Handel, Liszt
//! and Mozart) with scikit-learn's `HistGradientBoostingClassifier`, and the
//! confidence threshold was chosen by leaving one corpus out at a time. The
//! model file is `cadence_model_v1.bin`; `scripts/train_dcml_cadence_model.py`
//! rebuilds it.

use crate::CadenceKind;
use crate::cadence_features::{FEATURE_COUNT, cadence_candidates};
use acorde_core::{KeySignature, NoteAddr, Score};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const MODEL_ID: &str = "dcml-learned-cadence-v1";
const MODEL_BYTES: &[u8] = include_bytes!("cadence_model_v1.bin");
/// A slice is reported when its authentic or half probability exceeds this.
pub const LEARNED_CADENCE_THRESHOLD: f64 = 0.25;
const CLASSES: usize = 4;

/// One cadence arrival found by [`analyze_learned_cadences`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LearnedCadence {
    /// Physical measure of the arrival slice.
    pub measure: usize,
    /// Quarter-note beat of the arrival from the start of its measure.
    pub beat: f64,
    /// Quarter-note offset of the arrival from the start of the score.
    pub offset: f64,
    /// `Authentic` or `Half`.
    pub kind: CadenceKind,
    /// The model's probability for `kind` at this slice.
    pub probability: f64,
    /// Local key of the arrival measure (`estimate_local_key_regions`).
    pub local_key: KeySignature,
    pub model_id: String,
    /// Notes sounding in the arrival slice.
    pub evidence: Vec<NoteAddr>,
}

struct Node {
    leaf: bool,
    feature: usize,
    threshold: f64,
    left: usize,
    right: usize,
    value: f64,
}

struct Model {
    baseline: [f64; CLASSES],
    /// Trees per round, one per class.
    rounds: Vec<[Vec<Node>; CLASSES]>,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (head, tail) = self.0.split_at(N);
        self.0 = tail;
        head.try_into().expect("cadence model is truncated")
    }
    fn u8(&mut self) -> u8 {
        self.take::<1>()[0]
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.take())
    }
    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.take())
    }
    fn f64(&mut self) -> f64 {
        f64::from_le_bytes(self.take())
    }
}

fn model() -> &'static Model {
    static MODEL: OnceLock<Model> = OnceLock::new();
    MODEL.get_or_init(|| {
        let mut reader = Reader(MODEL_BYTES);
        assert_eq!(&reader.take::<4>(), b"ACM1", "cadence model header");
        assert_eq!(usize::from(reader.u8()), CLASSES);
        assert_eq!(usize::from(reader.u16()), FEATURE_COUNT);
        let rounds = reader.u16();
        let baseline = [reader.f64(), reader.f64(), reader.f64(), reader.f64()];
        let rounds = (0..rounds)
            .map(|_| {
                std::array::from_fn(|_| {
                    let nodes = reader.u8();
                    (0..nodes)
                        .map(|_| Node {
                            leaf: reader.u8() != 0,
                            feature: usize::from(reader.u8()),
                            threshold: reader.f64(),
                            left: usize::from(reader.u8()),
                            right: usize::from(reader.u8()),
                            value: f64::from(reader.f32()),
                        })
                        .collect()
                })
            })
            .collect();
        assert!(reader.0.is_empty(), "cadence model has trailing bytes");
        Model { baseline, rounds }
    })
}

fn tree_value(nodes: &[Node], features: &[f64]) -> f64 {
    let mut index = 0;
    loop {
        let node = &nodes[index];
        if node.leaf {
            return node.value;
        }
        // The model was trained on single-precision features.
        let value = f64::from(features[node.feature] as f32);
        index = if value <= node.threshold {
            node.left
        } else {
            node.right
        };
    }
}

/// Class probabilities (none, authentic, half, other) for one candidate.
fn probabilities(features: &[f64]) -> [f64; CLASSES] {
    let model = model();
    let mut raw = model.baseline;
    for round in &model.rounds {
        for (class, tree) in round.iter().enumerate() {
            raw[class] += tree_value(tree, features);
        }
    }
    let max = raw.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let exp = raw.map(|value| (value - max).exp());
    let total: f64 = exp.iter().sum();
    exp.map(|value| value / total)
}

/// Locate authentic and half cadence arrivals with the learned detector.
///
/// Every sounding slice is scored; a slice is reported when the larger of
/// its authentic and half probabilities exceeds
/// [`LEARNED_CADENCE_THRESHOLD`]. Results are in score order. On the DCML
/// development corpora, each scored by a model trained without it, this
/// finds 45% of the labelled cadences at F1 0.48, against 31% at F1 0.40
/// for [`crate::analyze_phrase_cadences`] (which was tuned on part of
/// them).
pub fn analyze_learned_cadences(score: &Score) -> Vec<LearnedCadence> {
    cadence_candidates(score)
        .into_iter()
        .filter_map(|candidate| {
            let p = probabilities(&candidate.features);
            let (kind, probability) = if p[1] >= p[2] {
                (CadenceKind::Authentic, p[1])
            } else {
                (CadenceKind::Half, p[2])
            };
            (probability > LEARNED_CADENCE_THRESHOLD).then(|| LearnedCadence {
                measure: candidate.measure,
                beat: candidate.beat,
                offset: candidate.offset,
                kind,
                probability,
                local_key: candidate.local_key,
                model_id: MODEL_ID.to_string(),
                evidence: candidate.evidence,
            })
        })
        .collect()
}

#[doc(hidden)]
pub fn learned_cadence_probabilities(features: &[f64]) -> [f64; CLASSES] {
    probabilities(features)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Duration, Note, Pitch, Step};

    fn n(step: Step, octave: i8, duration: Duration) -> Note {
        Note::new(Pitch::new(step, octave), duration)
    }

    #[test]
    fn model_loads_and_gives_probabilities() {
        let p = learned_cadence_probabilities(&[0.0; FEATURE_COUNT]);
        assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        assert!(p.iter().all(|value| (0.0..=1.0).contains(value)));
    }

    #[test]
    fn closing_dominant_tonic_is_an_authentic_arrival() {
        use Duration::{Half, Whole};
        let mut score = Score::new("cadence", 120, 4, 4, 0, 4);
        let voices = [
            vec![
                vec![n(Step::E, 5, Half), n(Step::F, 5, Half)],
                vec![n(Step::E, 5, Half), n(Step::D, 5, Half)],
                vec![n(Step::C, 5, Half), n(Step::D, 5, Half)],
                vec![n(Step::C, 5, Whole)],
            ],
            vec![
                vec![n(Step::G, 4, Half), n(Step::A, 4, Half)],
                vec![n(Step::G, 4, Half), n(Step::G, 4, Half)],
                vec![n(Step::E, 4, Half), n(Step::B, 4, Half)],
                vec![n(Step::G, 4, Whole)],
            ],
            vec![
                vec![n(Step::C, 3, Half), n(Step::F, 3, Half)],
                vec![n(Step::C, 3, Half), n(Step::B, 2, Half)],
                vec![n(Step::A, 2, Half), n(Step::G, 2, Half)],
                vec![n(Step::C, 3, Whole)],
            ],
        ];
        for (index, voice) in voices.into_iter().enumerate() {
            for (measure, notes) in voice.into_iter().enumerate() {
                score.parts[0].staves[0].measures[measure].voices[index] = notes;
            }
        }
        let found = analyze_learned_cadences(&score);
        let last = found.last().expect("a cadence at the end");
        assert_eq!((last.measure, last.beat), (3, 0.0), "{found:?}");
        assert_eq!(last.kind, CadenceKind::Authentic);
        assert_eq!(last.model_id, MODEL_ID);
        assert!(last.probability > LEARNED_CADENCE_THRESHOLD);
    }
}
