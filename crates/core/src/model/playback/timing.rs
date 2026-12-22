use super::*;

/// Timing tolerances for comparing a host/backend event trace with acorde's schedule.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlaybackTimingTolerance {
    pub start_secs: f64,
    pub duration_secs: f64,
}

impl Default for PlaybackTimingTolerance {
    fn default() -> Self {
        Self {
            start_secs: 0.005,
            duration_secs: 0.005,
        }
    }
}

/// A typed difference in a host playback trace. Audio rendering is deliberately not compared.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub enum PlaybackTimingMismatch {
    EventCount { expected: usize, actual: usize },
    EventIdentity { index: usize },
    StartTime { index: usize, error_secs: f64 },
    Duration { index: usize, error_secs: f64 },
}

/// Deterministic report for a bounded playback timing comparison.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct PlaybackTimingReport {
    pub contract_version: u16,
    pub expected_events: usize,
    pub actual_events: usize,
    pub matched_events: usize,
    pub max_start_error_secs: f64,
    pub max_duration_error_secs: f64,
    pub within_tolerance: bool,
    pub mismatches: Vec<PlaybackTimingMismatch>,
}

/// Compare a host-provided event trace with the deterministic score schedule.
///
/// This contract covers event identity and timing only. Web Audio scheduling,
/// SoundFont decoding, device latency, and rendered PCM remain host/provider concerns.
pub fn compare_playback_timing(
    expected: &[PlaybackEvent],
    actual: &[PlaybackEvent],
    tolerance: &PlaybackTimingTolerance,
) -> Result<PlaybackTimingReport, crate::Error> {
    if !tolerance.start_secs.is_finite()
        || tolerance.start_secs < 0.0
        || !tolerance.duration_secs.is_finite()
        || tolerance.duration_secs < 0.0
    {
        return Err(crate::Error::InvalidPlaybackComparison);
    }
    if expected.len() > MAX_PLAYBACK_COMPARISON_EVENTS {
        return Err(crate::Error::PlaybackComparisonTooLarge(expected.len()));
    }
    if actual.len() > MAX_PLAYBACK_COMPARISON_EVENTS {
        return Err(crate::Error::PlaybackComparisonTooLarge(actual.len()));
    }
    let mut mismatches = Vec::new();
    if expected.len() != actual.len() {
        mismatches.push(PlaybackTimingMismatch::EventCount {
            expected: expected.len(),
            actual: actual.len(),
        });
    }
    let mut matched_events = 0;
    let mut max_start_error_secs: f64 = 0.0;
    let mut max_duration_error_secs: f64 = 0.0;
    for (index, (expected_event, actual_event)) in expected.iter().zip(actual).enumerate() {
        let source_identity_matches = match (&expected_event.source, &actual_event.source) {
            (Some(expected), Some(actual)) => expected == actual,
            _ => expected_event.address == actual_event.address,
        };
        let identity_matches = source_identity_matches
            && expected_event.pitch_midi_cents == actual_event.pitch_midi_cents
            && expected_event.velocity == actual_event.velocity
            && expected_event.part_index == actual_event.part_index
            && expected_event.channel == actual_event.channel
            && expected_event.program == actual_event.program
            && expected_event.instrument_id == actual_event.instrument_id
            && expected_event.pitch_bend_curve == actual_event.pitch_bend_curve
            && expected_event.post_note_pause_beats == actual_event.post_note_pause_beats
            && expected_event.articulations == actual_event.articulations
            && expected_event.chord_symbol == actual_event.chord_symbol
            && expected_event.guitar_technique == actual_event.guitar_technique
            && expected_event.is_metronome == actual_event.is_metronome;
        let start_error_secs = (expected_event.time_secs - actual_event.time_secs).abs();
        let duration_error_secs = (expected_event.duration_secs - actual_event.duration_secs).abs();
        if start_error_secs.is_finite() {
            max_start_error_secs = max_start_error_secs.max(start_error_secs);
        }
        if duration_error_secs.is_finite() {
            max_duration_error_secs = max_duration_error_secs.max(duration_error_secs);
        }
        let start_matches =
            start_error_secs.is_finite() && start_error_secs <= tolerance.start_secs;
        let duration_matches =
            duration_error_secs.is_finite() && duration_error_secs <= tolerance.duration_secs;
        if identity_matches && start_matches && duration_matches {
            matched_events += 1;
            continue;
        }
        if mismatches.len() < MAX_PLAYBACK_MISMATCHES {
            if !identity_matches {
                mismatches.push(PlaybackTimingMismatch::EventIdentity { index });
            }
            if !start_matches && mismatches.len() < MAX_PLAYBACK_MISMATCHES {
                mismatches.push(PlaybackTimingMismatch::StartTime {
                    index,
                    error_secs: start_error_secs,
                });
            }
            if !duration_matches && mismatches.len() < MAX_PLAYBACK_MISMATCHES {
                mismatches.push(PlaybackTimingMismatch::Duration {
                    index,
                    error_secs: duration_error_secs,
                });
            }
        }
    }
    Ok(PlaybackTimingReport {
        contract_version: PLAYBACK_COMPARISON_CONTRACT_VERSION,
        expected_events: expected.len(),
        actual_events: actual.len(),
        matched_events,
        max_start_error_secs,
        max_duration_error_secs,
        within_tolerance: mismatches.is_empty(),
        mismatches,
    })
}

/// Version of the score-schedule timing corpus contract.
pub const PLAYBACK_TIMING_CORPUS_CONTRACT_VERSION: u16 = 1;
pub(super) const MAX_PLAYBACK_TIMING_CORPUS_CASES: usize = 256;

/// One score-backed timing case, independent from an audio synthesis backend.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PlaybackTimingCase {
    pub id: String,
    pub score: Score,
    #[serde(default)]
    pub options: PlaybackOptions,
    pub expected_events: Vec<PlaybackEvent>,
    #[serde(default)]
    pub tolerance: PlaybackTimingTolerance,
}

/// Result for one [`PlaybackTimingCase`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlaybackTimingCaseReport {
    pub id: String,
    pub report: PlaybackTimingReport,
}

/// Deterministic aggregate result for a score-schedule timing corpus.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlaybackTimingCorpusReport {
    pub contract_version: u16,
    pub total_cases: usize,
    pub passed_cases: usize,
    pub cases: Vec<PlaybackTimingCaseReport>,
}

/// Compare score-generated schedules against a bounded corpus of expected event traces.
///
/// The corpus verifies notation-to-event semantics only. It makes no assertion about synthesized
/// PCM, codec output, browser scheduling, or real-time device latency.
pub fn evaluate_playback_timing_corpus(
    cases: &[PlaybackTimingCase],
) -> Result<PlaybackTimingCorpusReport, crate::Error> {
    if cases.is_empty() || cases.len() > MAX_PLAYBACK_TIMING_CORPUS_CASES {
        return Err(crate::Error::InvalidPlaybackTimingCorpus);
    }
    let mut ids = BTreeSet::new();
    let mut reports = Vec::with_capacity(cases.len());
    let mut passed_cases = 0;
    for case in cases {
        if !valid_routing_id(&case.id) || !ids.insert(case.id.clone()) {
            return Err(crate::Error::InvalidPlaybackTimingCorpus);
        }
        let actual = to_playback_events_bounded(&case.score, &case.options)?;
        let report = compare_playback_timing(&case.expected_events, &actual, &case.tolerance)?;
        if report.within_tolerance {
            passed_cases += 1;
        }
        reports.push(PlaybackTimingCaseReport {
            id: case.id.clone(),
            report,
        });
    }
    Ok(PlaybackTimingCorpusReport {
        contract_version: PLAYBACK_TIMING_CORPUS_CONTRACT_VERSION,
        total_cases: cases.len(),
        passed_cases,
        cases: reports,
    })
}

/// Version of the host-neutral tablature performance projection contract.
pub const TAB_PERFORMANCE_CONTRACT_VERSION: u16 = 4;
