//! Key-profile correlation (music21 `analysis.discrete` key analyzers),
//! windowed key analysis (`analysis.windowed`) and smoothed per-measure keys
//! (`analysis.floatingKey`).
//!
//! The pitch-class distribution sums sounding durations in quarter notes, as
//! music21 does. Each of the 24 keys is scored by Pearson correlation of the
//! distribution with the rotated profile.

use crate::chordify::sounding_events;
use acorde_core::{KeySignature, Score};
use serde::{Deserialize, Serialize};

/// A published major/minor key profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum KeyProfile {
    /// Krumhansl & Kessler (1982) probe-tone ratings, as used by Krumhansl and
    /// Schmuckler. music21 `KrumhanslSchmuckler` and `KrumhanslKessler`.
    KrumhanslKessler,
    /// Aarden (2003) Essen folksong frequencies. music21's default (`'key'`).
    AardenEssen,
    /// Craig Sapp's simple weights.
    SimpleWeights,
    /// Bellman (2005) after Budge (1943) chord frequencies.
    BellmanBudge,
    /// Temperley (2007) Kostka–Payne corpus frequencies.
    TemperleyKostkaPayne,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyMode {
    Major,
    Minor,
}

/// One of the 24 keys and its profile correlation (between -1 and 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyCorrelation {
    /// Tonic pitch class, 0 = C.
    pub tonic: u8,
    pub mode: KeyMode,
    /// The key signature, spelled as music21's analyzers spell the tonic
    /// (C-sharp major, A-flat major, G-sharp minor, E-flat minor).
    pub key: KeySignature,
    pub correlation: f64,
}

/// The best key of one window and the measures or quarters it covers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowedKey {
    /// First quarter-note unit of the window, from 0.
    pub start_quarter: usize,
    /// One past the last quarter-note unit.
    pub end_quarter: usize,
    /// `None` when the window has no sounding notes.
    pub best: Option<KeyCorrelation>,
}

/// How consecutive analysis windows are placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum WindowType {
    /// Every start position (music21 `overlap`).
    Overlap,
    /// Windows that do not share quarters (music21 `noOverlap`).
    NoOverlap,
}

/// A smoothed key for one physical measure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasureKey {
    pub measure: usize,
    pub tonic: u8,
    pub mode: KeyMode,
    pub key: KeySignature,
}

impl KeyProfile {
    pub const ALL: [KeyProfile; 5] = [
        KeyProfile::KrumhanslKessler,
        KeyProfile::AardenEssen,
        KeyProfile::SimpleWeights,
        KeyProfile::BellmanBudge,
        KeyProfile::TemperleyKostkaPayne,
    ];

    /// Weights from the tonic upward by semitone.
    pub fn weights(self, mode: KeyMode) -> [f64; 12] {
        use KeyMode::{Major, Minor};
        match (self, mode) {
            (KeyProfile::KrumhanslKessler, Major) => [
                6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
            ],
            (KeyProfile::KrumhanslKessler, Minor) => [
                6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
            ],
            (KeyProfile::AardenEssen, Major) => [
                17.7661, 0.145624, 14.9265, 0.160186, 19.8049, 11.3587, 0.291248, 22.062, 0.145624,
                8.15494, 0.232998, 4.95122,
            ],
            (KeyProfile::AardenEssen, Minor) => [
                18.2648, 0.737619, 14.0499, 16.8599, 0.702494, 14.4362, 0.702494, 18.6161, 4.56621,
                1.93186, 7.37619, 1.75623,
            ],
            (KeyProfile::SimpleWeights, Major) => {
                [2.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 2.0, 0.0, 1.0, 0.0, 1.0]
            }
            (KeyProfile::SimpleWeights, Minor) => {
                [2.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 2.0, 1.0, 0.0, 0.5, 0.5]
            }
            (KeyProfile::BellmanBudge, Major) => [
                16.8, 0.86, 12.95, 1.41, 13.49, 11.93, 1.25, 20.28, 1.8, 8.04, 0.62, 10.57,
            ],
            (KeyProfile::BellmanBudge, Minor) => [
                18.16, 0.69, 12.99, 13.34, 1.07, 11.15, 1.38, 21.07, 7.49, 1.53, 0.92, 10.21,
            ],
            (KeyProfile::TemperleyKostkaPayne, Major) => [
                0.748, 0.06, 0.488, 0.082, 0.67, 0.46, 0.096, 0.715, 0.104, 0.366, 0.057, 0.4,
            ],
            (KeyProfile::TemperleyKostkaPayne, Minor) => [
                0.712, 0.084, 0.474, 0.618, 0.049, 0.46, 0.105, 0.747, 0.404, 0.067, 0.133, 0.33,
            ],
        }
    }
}

/// Sounding duration in quarter notes per pitch class across the score.
pub fn pitch_class_durations(score: &Score) -> [f64; 12] {
    let mut distribution = [0.0; 12];
    for event in sounding_events(score) {
        distribution[event.midi.rem_euclid(12) as usize] += event.end - event.start;
    }
    distribution
}

/// Key signature for a tonic pitch class, choosing the spelling music21's
/// key analyzers choose.
fn key_signature(tonic: u8, mode: KeyMode) -> KeySignature {
    // Fifths of the major key whose tonic (or relative minor tonic) is `tonic`.
    const MAJOR: [i8; 12] = [0, 7, 2, -3, 4, -1, 6, 1, -4, 3, -2, 5];
    const MINOR: [i8; 12] = [-3, 4, -1, -6, 1, -4, 3, -2, 5, 0, -5, 2];
    match mode {
        KeyMode::Major => KeySignature {
            fifths: MAJOR[usize::from(tonic)],
            mode: "major".to_string(),
        },
        KeyMode::Minor => KeySignature {
            fifths: MINOR[usize::from(tonic)],
            mode: "minor".to_string(),
        },
    }
}

fn pearson(distribution: &[f64; 12], weights: &[f64; 12], tonic: usize) -> f64 {
    let d_mean = distribution.iter().sum::<f64>() / 12.0;
    let w_mean = weights.iter().sum::<f64>() / 12.0;
    let (mut top, mut d_var, mut w_var) = (0.0, 0.0, 0.0);
    for (pc, &value) in distribution.iter().enumerate() {
        let w = weights[(pc + 12 - tonic) % 12] - w_mean;
        let d = value - d_mean;
        top += w * d;
        d_var += d * d;
        w_var += w * w;
    }
    if d_var == 0.0 || w_var == 0.0 {
        0.0
    } else {
        top / (w_var * d_var).sqrt()
    }
}

/// All 24 keys ranked by correlation with `distribution`, best first.
/// Returns an empty list when the distribution is all zero.
pub fn correlate_key_profile(distribution: &[f64; 12], profile: KeyProfile) -> Vec<KeyCorrelation> {
    if distribution.iter().all(|&v| v == 0.0) {
        return Vec::new();
    }
    let mut keys: Vec<KeyCorrelation> = [KeyMode::Major, KeyMode::Minor]
        .into_iter()
        .flat_map(|mode| {
            let weights = profile.weights(mode);
            (0..12u8).map(move |tonic| KeyCorrelation {
                tonic,
                mode,
                key: key_signature(tonic, mode),
                correlation: pearson(distribution, &weights, usize::from(tonic)),
            })
        })
        .collect();
    // music21 sorts (coefficient, pitch, mode) descending.
    keys.sort_by(|a, b| {
        b.correlation
            .total_cmp(&a.correlation)
            .then(b.tonic.cmp(&a.tonic))
            .then((b.mode == KeyMode::Minor).cmp(&(a.mode == KeyMode::Minor)))
    });
    keys
}

/// Global key analysis with a chosen profile: all 24 keys, best first.
pub fn estimate_key_with_profile(score: &Score, profile: KeyProfile) -> Vec<KeyCorrelation> {
    correlate_key_profile(&pitch_class_durations(score), profile)
}

/// Distribution per quarter-note unit from the start of the score; notes
/// crossing a unit boundary contribute to each unit they sound in.
fn quarter_distributions(score: &Score) -> Vec<[f64; 12]> {
    let events = sounding_events(score);
    // The timeline runs to the end of the longest staff, trailing rests
    // included, as music21's windowing does.
    let staff_end = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| {
            (0..staff.measures.len())
                .map(|index| staff.measure_beats(index, &score.settings.time_signature))
                .sum::<f64>()
        })
        .fold(0.0, f64::max);
    let end = events.iter().map(|e| e.end).fold(staff_end, f64::max);
    let units = (end - 1e-7).ceil().max(0.0) as usize;
    let mut out = vec![[0.0; 12]; units];
    for event in events {
        let pc = event.midi.rem_euclid(12) as usize;
        let first = event.start.floor() as usize;
        let mut unit = first;
        while (unit as f64) < event.end - 1e-9 && unit < units {
            let lo = event.start.max(unit as f64);
            let hi = event.end.min(unit as f64 + 1.0);
            if hi > lo {
                out[unit][pc] += hi - lo;
            }
            unit += 1;
        }
    }
    out
}

/// Key of every window of `window_quarters` quarter notes (music21
/// `WindowedAnalysis` with its default 1/4 minimum window).
pub fn windowed_key_analysis(
    score: &Score,
    profile: KeyProfile,
    window_quarters: usize,
    window_type: WindowType,
) -> Vec<WindowedKey> {
    let units = quarter_distributions(score);
    if window_quarters == 0 || units.is_empty() {
        return Vec::new();
    }
    let size = window_quarters.min(units.len());
    let ranges: Vec<(usize, usize)> = match window_type {
        WindowType::Overlap => (0..=units.len() - size).map(|s| (s, s + size)).collect(),
        WindowType::NoOverlap => (0..units.len())
            .step_by(size)
            .map(|s| (s, (s + size).min(units.len())))
            .collect(),
    };
    ranges
        .into_iter()
        .map(|(start, end)| {
            let mut sum = [0.0; 12];
            for unit in &units[start..end] {
                for (total, value) in sum.iter_mut().zip(unit) {
                    *total += value;
                }
            }
            WindowedKey {
                start_quarter: start,
                end_quarter: end,
                best: correlate_key_profile(&sum, profile).into_iter().next(),
            }
        })
        .collect()
}

/// Per-measure keys smoothed over neighbouring measures (music21
/// `floatingKey.KeyAnalyzer`): each measure's 24 correlations are added to
/// those of up to `radius` measures on either side, divided by distance + 1,
/// and the best sum wins. Measures without notes are skipped.
///
/// Every neighbour contributes its own unsmoothed correlations. music21
/// 10.5.2 returns its cached dictionaries by reference and so adds values it
/// has already smoothed; with that aliasing removed the two agree exactly.
pub fn floating_keys(score: &Score, profile: KeyProfile, radius: usize) -> Vec<MeasureKey> {
    let measures = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map_or(0, |staff| staff.measures.len());
    let mut distributions = vec![[0.0; 12]; measures];
    for event in sounding_events(score) {
        if let Some(d) = distributions.get_mut(event.address.measure) {
            d[event.midi.rem_euclid(12) as usize] += event.end - event.start;
        }
    }
    let per_measure: Vec<Vec<KeyCorrelation>> = distributions
        .iter()
        .map(|d| correlate_key_profile(d, profile))
        .collect();
    let index =
        |k: &KeyCorrelation| usize::from(k.tonic) + if k.mode == KeyMode::Minor { 12 } else { 0 };
    let mut result = Vec::new();
    for (measure, base) in per_measure.iter().enumerate() {
        if base.is_empty() {
            continue;
        }
        let mut totals = [0.0; 24];
        for key in base {
            totals[index(key)] = key.correlation;
        }
        let lo = measure.saturating_sub(radius);
        let hi = (measure + radius).min(measures - 1);
        for (other, keys) in per_measure.iter().enumerate().take(hi + 1).skip(lo) {
            if other == measure {
                continue;
            }
            let distance = other.abs_diff(measure) as f64;
            for key in keys {
                totals[index(key)] += key.correlation / (distance + 1.0);
            }
        }
        // First maximum in music21's dict order: the measure's own ranking.
        let best = base
            .iter()
            .fold(None::<&KeyCorrelation>, |best, key| match best {
                Some(b) if totals[index(b)] >= totals[index(key)] => Some(b),
                _ => Some(key),
            })
            .expect("non-empty");
        result.push(MeasureKey {
            measure,
            tonic: best.tonic,
            mode: best.mode,
            key: best.key.clone(),
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Duration, Note, Pitch, Step};

    fn c_major_scale() -> Score {
        let mut score = Score::new("scale", 120, 4, 4, 0, 2);
        let steps = [
            Step::C,
            Step::D,
            Step::E,
            Step::F,
            Step::G,
            Step::A,
            Step::B,
            Step::C,
        ];
        for (bar, chunk) in steps.chunks(4).enumerate() {
            score.parts[0].staves[0].measures[bar].voices[0] = chunk
                .iter()
                .enumerate()
                .map(|(i, step)| {
                    let octave = if bar == 1 && i == 3 { 5 } else { 4 };
                    Note::new(Pitch::new(step.clone(), octave), Duration::Quarter)
                })
                .collect();
        }
        score
    }

    #[test]
    fn profiles_windows_and_floating_keys() {
        let score = c_major_scale();
        assert_eq!(pitch_class_durations(&score)[0], 2.0);
        for profile in KeyProfile::ALL {
            let keys = estimate_key_with_profile(&score, profile);
            assert_eq!(keys.len(), 24);
            assert!(
                keys.windows(2)
                    .all(|w| w[0].correlation >= w[1].correlation)
            );
        }
        let best = &estimate_key_with_profile(&score, KeyProfile::KrumhanslKessler)[0];
        assert_eq!((best.tonic, best.mode), (0, KeyMode::Major));
        let windows =
            windowed_key_analysis(&score, KeyProfile::AardenEssen, 4, WindowType::Overlap);
        assert_eq!(windows.len(), 5);
        let windows =
            windowed_key_analysis(&score, KeyProfile::AardenEssen, 3, WindowType::NoOverlap);
        assert_eq!(
            windows
                .iter()
                .map(|w| (w.start_quarter, w.end_quarter))
                .collect::<Vec<_>>(),
            [(0, 3), (3, 6), (6, 8)]
        );
        let floating = floating_keys(&score, KeyProfile::AardenEssen, 4);
        assert_eq!(floating.len(), 2);
        assert!(correlate_key_profile(&[0.0; 12], KeyProfile::AardenEssen).is_empty());
        assert_eq!(key_signature(1, KeyMode::Major).fifths, 7);
        assert_eq!(key_signature(3, KeyMode::Minor).fifths, -6);
    }
}
