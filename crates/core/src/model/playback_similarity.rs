//! How alike two scores or event lists sound, as symbolic playback events.
//!
//! This compares scheduled note events, not audio. It tells what a conversion changed in the
//! performance; it is not a model of how a listener would judge two recordings (see
//! arXiv:2608.04511, where an audio embedding tracks listeners best).
//!
//! Events are matched one to one by sounding pitch and start time, whatever part or voice they
//! come from, so a conversion that reorganizes parts (such as MIDI) still compares.

use super::playback::{MAX_PLAYBACK_COMPARISON_EVENTS, PlaybackEvent};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Largest differences that still count as the same.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct PlaybackSimilarityOptions {
    /// Start times this close can be matched.
    pub onset_tolerance_secs: f64,
    /// Matched notes whose lengths are this close keep their length.
    pub duration_tolerance_secs: f64,
    /// Matched notes whose MIDI velocities are this close keep their loudness.
    pub velocity_tolerance: u8,
}

impl Default for PlaybackSimilarityOptions {
    fn default() -> Self {
        Self {
            onset_tolerance_secs: 0.05,
            duration_tolerance_secs: 0.05,
            velocity_tolerance: 2,
        }
    }
}

/// Result of [`playback_similarity`]. Rates are 0 to 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PlaybackSimilarity {
    pub reference_events: usize,
    pub candidate_events: usize,
    pub matched_events: usize,
    /// Matched over candidate events; 1 when the candidate is empty.
    pub precision: f64,
    /// Matched over reference events; 1 when the reference is empty.
    pub recall: f64,
    pub f1: f64,
    /// Mean start difference of matched notes, in seconds.
    pub mean_onset_error_secs: f64,
    /// Share of matched notes with the same length; `None` when nothing matched.
    pub duration_match_rate: Option<f64>,
    /// Share of matched notes with the same velocity; `None` when nothing matched.
    pub velocity_match_rate: Option<f64>,
}

type ByPitch<'a> = BTreeMap<i32, Vec<&'a PlaybackEvent>>;

fn by_pitch(events: &[PlaybackEvent]) -> ByPitch<'_> {
    let mut map = ByPitch::new();
    for event in events.iter().filter(|event| !event.is_metronome) {
        map.entry(event.pitch_midi_cents).or_default().push(event);
    }
    for list in map.values_mut() {
        list.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    }
    map
}

/// Match `candidate` against `reference`. Metronome clicks are ignored.
pub fn playback_similarity(
    reference: &[PlaybackEvent],
    candidate: &[PlaybackEvent],
    options: &PlaybackSimilarityOptions,
) -> Result<PlaybackSimilarity, crate::Error> {
    let onset = options.onset_tolerance_secs;
    let duration = options.duration_tolerance_secs;
    if !onset.is_finite() || onset < 0.0 || !duration.is_finite() || duration < 0.0 {
        return Err(crate::Error::InvalidPlaybackComparison);
    }
    for events in [reference, candidate] {
        if events.len() > MAX_PLAYBACK_COMPARISON_EVENTS {
            return Err(crate::Error::PlaybackComparisonTooLarge(events.len()));
        }
    }
    let (a, b) = (by_pitch(reference), by_pitch(candidate));
    let (mut matched, mut same_duration, mut same_velocity) = (0_usize, 0_usize, 0_usize);
    let mut onset_error = 0.0;
    for (pitch, expected) in &a {
        let Some(actual) = b.get(pitch) else {
            continue;
        };
        let (mut i, mut j) = (0, 0);
        while i < expected.len() && j < actual.len() {
            let difference = actual[j].time_secs - expected[i].time_secs;
            if difference.abs() <= onset + 1e-9 {
                matched += 1;
                onset_error += difference.abs();
                if (actual[j].duration_secs - expected[i].duration_secs).abs() <= duration + 1e-9 {
                    same_duration += 1;
                }
                if actual[j].velocity.abs_diff(expected[i].velocity) <= options.velocity_tolerance {
                    same_velocity += 1;
                }
                i += 1;
                j += 1;
            } else if difference > 0.0 {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    let reference_events: usize = a.values().map(Vec::len).sum();
    let candidate_events: usize = b.values().map(Vec::len).sum();
    let share = |part: usize, whole: usize| {
        if whole == 0 {
            1.0
        } else {
            part as f64 / whole as f64
        }
    };
    let precision = share(matched, candidate_events);
    let recall = share(matched, reference_events);
    let f1 = if precision + recall > 0.0 {
        2.0 * precision * recall / (precision + recall)
    } else {
        0.0
    };
    let of_matched = |count: usize| (matched > 0).then_some(count as f64 / matched as f64);
    Ok(PlaybackSimilarity {
        reference_events,
        candidate_events,
        matched_events: matched,
        precision,
        recall,
        f1,
        mean_onset_error_secs: if matched == 0 {
            0.0
        } else {
            onset_error / matched as f64
        },
        duration_match_rate: of_matched(same_duration),
        velocity_match_rate: of_matched(same_velocity),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(pitch: i32, time: f64, length: f64) -> PlaybackEvent {
        PlaybackEvent {
            pitch_midi_cents: pitch,
            time_secs: time,
            duration_secs: length,
            velocity: 80,
            ..Default::default()
        }
    }

    #[test]
    fn reordered_and_equal_events_match_fully() {
        let a = [event(6000, 0.0, 0.5), event(6400, 0.0, 0.5)];
        let b = [event(6400, 0.01, 0.5), event(6000, 0.0, 0.5)];
        let result = playback_similarity(&a, &b, &Default::default()).unwrap();
        assert_eq!((result.matched_events, result.f1), (2, 1.0));
        assert_eq!(result.duration_match_rate, Some(1.0));
    }

    #[test]
    fn missing_extra_and_shortened_notes_are_counted() {
        let a = [
            event(6000, 0.0, 0.5),
            event(6200, 0.5, 0.5),
            event(6400, 1.0, 0.5),
        ];
        let b = [
            event(6000, 0.0, 0.2),
            event(6400, 1.0, 0.5),
            event(7000, 1.0, 0.5),
        ];
        let result = playback_similarity(&a, &b, &Default::default()).unwrap();
        assert_eq!(result.matched_events, 2);
        assert_eq!(result.recall, 2.0 / 3.0);
        assert_eq!(result.precision, 2.0 / 3.0);
        assert_eq!(result.duration_match_rate, Some(0.5));
    }

    #[test]
    fn empty_and_invalid_input() {
        let none = playback_similarity(&[], &[], &Default::default()).unwrap();
        assert_eq!((none.f1, none.duration_match_rate), (1.0, None));
        let bad = PlaybackSimilarityOptions {
            onset_tolerance_secs: f64::NAN,
            ..Default::default()
        };
        assert!(playback_similarity(&[], &[], &bad).is_err());
    }
}
