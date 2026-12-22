use super::*;

/// Coalesce adjacent playback events that are connected by authored ties.
///
/// Ties are a notational continuation, not repeated attacks. The event keeps the first
/// source address. The notated duration determines continuity; articulations on any segment
/// affect the combined note once. Malformed or non-contiguous tie endings remain independent.
pub(super) fn merge_tied_events(
    score: &Score,
    options: &PlaybackOptions,
    events: Vec<PlaybackEvent>,
) -> Vec<PlaybackEvent> {
    use std::collections::HashMap;

    struct PendingTie {
        index: usize,
        staff: usize,
        voice: usize,
        measure: usize,
        note: usize,
        notated_end_beats: f64,
        staccato: bool,
    }

    let mut merged = Vec::with_capacity(events.len());
    let mut pending: HashMap<(usize, i32), Vec<PendingTie>> = HashMap::new();
    let mut clock = None;
    for event in events {
        let Some(source) = event.source.as_ref() else {
            merged.push(event);
            continue;
        };
        let tied_staff = score
            .parts
            .get(source.part)
            .and_then(|part| part.staves.get(source.staff));
        let tied_note = tied_staff
            .and_then(|staff| staff.measures.get(source.measure))
            .and_then(|measure| measure.voices.get(source.voice))
            .and_then(|voice| voice.get(source.note));
        let (Some(staff), Some(note)) = (tied_staff, tied_note) else {
            merged.push(event);
            continue;
        };
        // A chord may tie only some of its pitches: use the flags of the pitch that sounds here.
        let transpose_cents = i32::from(staff.transpose_semitones) * 100;
        let pitch_index = note
            .pitches
            .iter()
            .position(|pitch| pitch.to_midi_cents() + transpose_cents == event.pitch_midi_cents);
        let (tie_start, tie_end, partial_end) = match pitch_index {
            Some(index) => (
                note.pitch_tie_start(index),
                note.pitch_tie_end(index),
                note.pitch_incoming_partial_ties.get(index) == Some(&true),
            ),
            None => (note.tie_start, note.tie_end, false),
        };
        let mut articulation_scale = 1.0;
        let mut staccato = false;
        for articulation in &note.articulations {
            match articulation {
                Articulation::Staccato | Articulation::Staccatissimo => {
                    articulation_scale *= 0.5;
                    staccato = true;
                }
                Articulation::Fermata
                    if options.fermata_multiplier.is_finite()
                        && options.fermata_multiplier < 1.0 =>
                {
                    articulation_scale *= options.fermata_multiplier.max(0.0)
                }
                _ => {}
            }
        }
        let notated_duration = if articulation_scale.is_finite()
            && articulation_scale > 0.0
            && event.duration_beats.is_finite()
        {
            event.duration_beats / articulation_scale
        } else {
            note.beats()
        };
        let explicit_source = pitch_index
            .and_then(|index| note.pitch_tie_sources.get(index))
            .and_then(Option::as_ref);
        let written_onset = |address: &NoteAddr| -> Option<f64> {
            let notes = &score
                .parts
                .get(address.part)?
                .staves
                .get(address.staff)?
                .measures
                .get(address.measure)?
                .voices
                .get(address.voice)?;
            Some(
                notes
                    .iter()
                    .take(address.note)
                    .filter(|note| !note.is_grace && !note.is_cue)
                    .map(Note::beats)
                    .sum(),
            )
        };
        let target_onset = written_onset(source);
        let source_staff = source.staff;
        let source_voice = source.voice;
        let source_measure = source.measure;
        let source_note = source.note;
        let key = (source.part, event.pitch_midi_cents);
        if let Some(candidates) = pending.get_mut(&key) {
            candidates.retain(|candidate| candidate.notated_end_beats >= event.time_beats - 1e-9);
            if tie_end || partial_end {
                let matching = candidates
                    .iter()
                    .enumerate()
                    .filter(|(_, candidate)| {
                        let jumped = source.measure != candidate.measure.saturating_add(1)
                            && (source.measure != candidate.measure
                                || source.note <= candidate.note);
                        let previous_address = NoteAddr {
                            part: source.part,
                            staff: candidate.staff,
                            measure: candidate.measure,
                            voice: candidate.voice,
                            note: candidate.note,
                        };
                        let source_matches = explicit_source.is_none_or(|location| {
                            written_onset(&previous_address)
                                .zip(target_onset)
                                .is_some_and(|(previous, target)| {
                                    location.matches(source, &previous_address, previous - target)
                                })
                        });
                        let partial_matches = partial_end
                            && jumped
                            && candidate.staff == source.staff
                            && candidate.voice == source.voice;
                        source_matches
                            && (tie_end || partial_matches)
                            && (candidate.notated_end_beats - event.time_beats).abs() < 1e-9
                    })
                    .max_by_key(|(_, candidate)| {
                        (
                            candidate.staff == source.staff,
                            candidate.voice == source.voice,
                        )
                    })
                    .map(|(position, _)| position);
                if let Some(position) = matching {
                    let mut candidate = candidates.remove(position);
                    let previous = &mut merged[candidate.index];
                    for articulation in event.articulations.iter().filter(|articulation| {
                        matches!(
                            articulation,
                            Articulation::Staccato | Articulation::Staccatissimo
                        )
                    }) {
                        if !previous.articulations.contains(articulation) {
                            previous.articulations.push(articulation.clone());
                        }
                    }
                    candidate.notated_end_beats = event.time_beats + notated_duration;
                    candidate.staccato |= staccato;
                    previous.duration_beats += event.duration_beats;
                    previous.duration_secs += event.duration_secs;
                    if candidate.staccato {
                        previous.duration_beats =
                            (candidate.notated_end_beats - previous.time_beats) * 0.5;
                        let timeline =
                            clock.get_or_insert_with(|| playback_measure_clock(score, options));
                        if let Some(end_secs) = playback_secs_at_beat(
                            timeline,
                            previous.time_beats + previous.duration_beats,
                        ) {
                            previous.duration_secs = end_secs - previous.time_secs;
                        }
                    }
                    if tie_start {
                        candidate.staff = source.staff;
                        candidate.voice = source.voice;
                        candidate.measure = source.measure;
                        candidate.note = source.note;
                        candidates.push(candidate);
                    }
                    continue;
                }
            }
        }

        let index = merged.len();
        merged.push(event);
        if tie_start {
            pending.entry(key).or_default().push(PendingTie {
                index,
                staff: source_staff,
                voice: source_voice,
                measure: source_measure,
                note: source_note,
                notated_end_beats: merged[index].time_beats + notated_duration,
                staccato,
            });
        }
    }
    merged
}

#[derive(Clone)]
pub(super) struct PlaybackClockMeasure {
    pub(super) start_beats: f64,
    pub(super) start_secs: f64,
    pub(super) tempo: MeasureTempo,
    pub(super) beats: f64,
}

pub(super) fn playback_measure_clock(
    score: &Score,
    options: &PlaybackOptions,
) -> Vec<PlaybackClockMeasure> {
    let marks = score_tempo_marks(score);
    let mut bpm = initial_tempo_bpm(score, options);
    let mut start_beats = 0.0;
    let mut start_secs = 0.0;
    let mut clock = Vec::new();
    for index in measure_sequence(score).into_iter().filter(|index| {
        options
            .loop_region
            .is_none_or(|(start, end)| *index >= start && *index <= end)
    }) {
        let tempo = marks
            .get(index)
            .cloned()
            .unwrap_or_default()
            .measure_tempo(options, bpm);
        let beats = score.playback_measure_beats(index);
        let duration = tempo.seconds(beats, beats);
        bpm = tempo.end_bpm(beats);
        clock.push(PlaybackClockMeasure {
            start_beats,
            start_secs,
            tempo,
            beats,
        });
        start_beats += beats;
        start_secs += duration;
    }
    clock
}

/// A pause inserted into the shared score clock at a written note/rest end.
#[derive(Clone, Copy, Debug)]
pub(super) struct FermataHold {
    pub(super) at_beat: f64,
    pub(super) at_secs: f64,
    pub(super) extra_beats: f64,
    pub(super) extra_secs: f64,
    pub(super) cumulative_beats: f64,
    pub(super) cumulative_secs: f64,
}

pub(super) fn score_fermata_holds(score: &Score, options: &PlaybackOptions) -> Vec<FermataHold> {
    let multiplier = options.fermata_multiplier;
    if !multiplier.is_finite()
        || multiplier <= 1.0
        || !score
            .parts
            .iter()
            .flat_map(|part| &part.staves)
            .flat_map(|staff| &staff.measures)
            .flat_map(|measure| &measure.voices)
            .flatten()
            .any(|note| note.articulations.contains(&Articulation::Fermata))
    {
        return Vec::new();
    }
    let sequence = measure_sequence(score).into_iter().filter(|index| {
        options
            .loop_region
            .is_none_or(|(start, end)| *index >= start && *index <= end)
    });
    let clock = playback_measure_clock(score, options);
    let swing = options
        .swing
        .filter(|ratio| ratio.is_finite() && *ratio > 0.5 && *ratio < 1.0);
    let mut holds = Vec::new();
    for (index, measure_clock) in sequence.zip(clock.iter()) {
        for staff in score.parts.iter().flat_map(|part| &part.staves) {
            let Some(measure) = staff.measures.get(index) else {
                continue;
            };
            let grid_offset = if index == 0 {
                let meter = staff
                    .meter_at(index, &score.settings.time_signature)
                    .total_beats();
                (meter - measure_clock.beats).max(0.0)
            } else {
                0.0
            };
            for voice in &measure.voices {
                let (mut local, mut written) = (0.0, 0.0);
                let mut swing_second = false;
                for (note_index, note) in voice.iter().enumerate() {
                    if note.is_grace || note.is_cue {
                        continue;
                    }
                    // A lone plain whole rest occupies the authored measure, even
                    // in meters shorter than 4/4. Its fermata belongs at the
                    // barline, not after four quarter-note beats.
                    let notated_duration = if voice.len() == 1 && note.is_plain_whole_rest() {
                        measure_clock.beats
                    } else {
                        note.beats()
                    };
                    let duration = if let Some(ratio) = swing {
                        if swing_second {
                            swing_second = false;
                            (1.0 - ratio) * notated_duration * 2.0
                        } else if starts_swing_pair(
                            voice,
                            note_index,
                            written,
                            grid_offset,
                            measure_clock.beats,
                            &options.swing_unit,
                        ) {
                            swing_second = true;
                            ratio * notated_duration * 2.0
                        } else {
                            notated_duration
                        }
                    } else {
                        notated_duration
                    };
                    written += notated_duration;
                    local += duration;
                    if note.articulations.contains(&Articulation::Fermata) && duration > 0.0 {
                        let at_beat = measure_clock.start_beats + local;
                        let Some(at_secs) = playback_secs_at_beat(&clock, at_beat) else {
                            continue;
                        };
                        let bpm = measure_clock.tempo.bpm_at(measure_clock.beats, local);
                        let extra_beats = duration * (multiplier - 1.0);
                        holds.push(FermataHold {
                            at_beat,
                            at_secs,
                            extra_beats,
                            extra_secs: extra_beats * 60.0 / bpm,
                            cumulative_beats: 0.0,
                            cumulative_secs: 0.0,
                        });
                    }
                }
            }
        }
    }
    holds.sort_by(|a, b| a.at_beat.total_cmp(&b.at_beat));
    let mut unique: Vec<FermataHold> = Vec::new();
    for hold in holds {
        if let Some(last) = unique.last_mut()
            && (last.at_beat - hold.at_beat).abs() < 1e-9
        {
            if hold.extra_beats > last.extra_beats {
                *last = hold;
            }
        } else {
            unique.push(hold);
        }
    }
    let (mut beats, mut seconds) = (0.0, 0.0);
    for hold in &mut unique {
        beats += hold.extra_beats;
        seconds += hold.extra_secs;
        hold.cumulative_beats = beats;
        hold.cumulative_secs = seconds;
    }
    unique
}

pub(crate) fn fermata_total_secs(score: &Score, region: Option<(usize, usize)>) -> f64 {
    let options = PlaybackOptions {
        loop_region: region,
        ..Default::default()
    };
    score_fermata_holds(score, &options)
        .last()
        .map_or(0.0, |hold| hold.cumulative_secs)
}

/// Score-clock pauses as (written beat, added beats), including repeats and loop filtering.
/// Use these when projecting the same score to a separate beat-based transport such as MIDI.
pub fn playback_fermata_pauses(score: &Score, options: &PlaybackOptions) -> Vec<(f64, f64)> {
    score_fermata_holds(score, options)
        .into_iter()
        .map(|hold| (hold.at_beat, hold.extra_beats))
        .collect()
}

pub(super) fn apply_fermata_holds(events: &mut [PlaybackEvent], holds: &[FermataHold]) {
    let before = |index: usize| index.checked_sub(1).and_then(|i| holds.get(i));
    for event in events {
        let start = event.time_beats;
        let end = start + event.duration_beats;
        let first = holds.partition_point(|hold| hold.at_beat <= start + 1e-9);
        let last = holds.partition_point(|hold| hold.at_beat <= end + 1e-9);
        let start_beats = before(first).map_or(0.0, |hold| hold.cumulative_beats);
        let start_secs = before(first).map_or(0.0, |hold| hold.cumulative_secs);
        let end_beats = before(last).map_or(0.0, |hold| hold.cumulative_beats);
        let end_secs = before(last).map_or(0.0, |hold| hold.cumulative_secs);
        event.time_beats += start_beats;
        event.time_secs += start_secs;
        event.duration_beats += end_beats - start_beats;
        event.duration_secs += end_secs - start_secs;
    }
}

pub(super) fn fermata_warp_secs(seconds: f64, holds: &[FermataHold]) -> f64 {
    let count = holds.partition_point(|hold| hold.at_secs <= seconds + 1e-9);
    seconds
        + count
            .checked_sub(1)
            .map_or(0.0, |index| holds[index].cumulative_secs)
}

pub(super) fn fermata_unwarp_secs(seconds: f64, holds: &[FermataHold]) -> f64 {
    let count = holds
        .partition_point(|hold| hold.at_secs + hold.cumulative_secs - hold.extra_secs <= seconds);
    if count == 0 {
        return seconds;
    }
    let hold = holds[count - 1];
    let start = hold.at_secs + hold.cumulative_secs - hold.extra_secs;
    if seconds < start + hold.extra_secs {
        hold.at_secs
    } else {
        seconds - hold.cumulative_secs
    }
}

pub(super) fn playback_secs_at_beat(clock: &[PlaybackClockMeasure], beat: f64) -> Option<f64> {
    let index = clock.partition_point(|measure| measure.start_beats <= beat);
    let measure = clock.get(index.saturating_sub(1))?;
    let offset = beat - measure.start_beats;
    if offset > measure.beats + 1e-9 {
        return None;
    }
    Some(
        measure.start_secs
            + measure
                .tempo
                .seconds(measure.beats, offset.clamp(0.0, measure.beats)),
    )
}

/// Convert a score into playback events while enforcing the host-comparison event bound.
pub fn to_playback_events_bounded(
    score: &Score,
    options: &PlaybackOptions,
) -> Result<Vec<PlaybackEvent>, crate::Error> {
    let events = to_playback_events(score, options);
    if events.len() > MAX_PLAYBACK_COMPARISON_EVENTS {
        return Err(crate::Error::PlaybackComparisonTooLarge(events.len()));
    }
    Ok(events)
}

/// One opt-in shared-unison attack and all notated notes represented by it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SharedUnisonPlaybackEvent {
    pub event: PlaybackEvent,
    pub sources: Vec<NoteAddr>,
}

/// Coalesce otherwise identical simultaneous events from different voices or staves of the
/// same part. This is an explicit host policy: the ordinary playback schedule stays unchanged.
/// Events with different expression, routing, duration or pedal data remain separate.
/// At most 256 candidate groups are compared per simultaneous pitch; additional distinct
/// groups remain separate to bound work on untrusted scores. Each group also retains
/// at most 256 sources; excess events remain separate.
pub fn coalesce_shared_unisons(events: Vec<PlaybackEvent>) -> Vec<SharedUnisonPlaybackEvent> {
    use std::collections::HashMap;
    let mut groups: Vec<SharedUnisonPlaybackEvent> = Vec::with_capacity(events.len());
    let mut buckets: HashMap<(usize, u64, i32, u8, u8), Vec<usize>> = HashMap::new();
    for event in events {
        let Some(source) = event.source.clone().filter(|_| !event.is_metronome) else {
            groups.push(SharedUnisonPlaybackEvent {
                event,
                sources: Vec::new(),
            });
            continue;
        };
        let key = (
            event.part_index,
            event.time_beats.to_bits(),
            event.pitch_midi_cents,
            event.channel,
            event.program,
        );
        let mut normalized = event.clone();
        normalized.address = None;
        normalized.source = None;
        normalized.source_voice_number = None;
        let candidates = buckets.entry(key).or_default();
        // Bound work for hostile scores with many simultaneous events at one pitch.
        let matching = candidates.iter().take(256).copied().find(|&index| {
            let group = &groups[index];
            if group.sources.len() >= 256
                || group
                    .sources
                    .iter()
                    .any(|other| other.staff == source.staff && other.voice == source.voice)
            {
                return false;
            }
            let mut other = group.event.clone();
            other.address = None;
            other.source = None;
            other.source_voice_number = None;
            normalized == other
        });
        if let Some(index) = matching {
            groups[index].sources.push(source);
        } else {
            if candidates.len() < 256 {
                candidates.push(groups.len());
            }
            groups.push(SharedUnisonPlaybackEvent {
                event,
                sources: vec![source],
            });
        }
    }
    groups
}

// ── PlaybackPosition + compute_playback_position ──────────────────────────────

/// Score position at a specific elapsed time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackPosition {
    /// Physical measure index (0-based), same coordinate space as [`PlaybackEvent`] fields.
    pub measure_index: usize,
    /// Beat offset within the measure (`0.0 … time_sig.total_beats()`).
    pub beat: f64,
}

pub(super) struct MeasureSegment {
    pub(super) measure_idx: usize,
    pub(super) start_secs: f64,
    pub(super) duration_secs: f64,
    pub(super) beats: f64,
    pub(super) tempo: MeasureTempo,
}

pub(super) fn build_measure_segments(
    score: &Score,
    options: &PlaybackOptions,
) -> Vec<MeasureSegment> {
    let init_bpm = initial_tempo_bpm(score, options);
    let tempo_marks = score_tempo_marks(score);
    let full_seq = measure_sequence(score);
    let seq: Vec<usize> = if let Some((lo, hi)) = options.loop_region {
        full_seq
            .into_iter()
            .filter(|&i| i >= lo && i <= hi)
            .collect()
    } else {
        full_seq
    };

    let mut segments = Vec::with_capacity(seq.len());
    let mut cursor_secs = 0.0f64;
    let mut current_bpm = init_bpm;

    for idx in seq {
        let tempo = tempo_marks
            .get(idx)
            .cloned()
            .unwrap_or_default()
            .measure_tempo(options, current_bpm);
        let beats = score.playback_measure_beats(idx);
        let duration_secs = tempo.seconds(beats, beats);
        current_bpm = tempo.end_bpm(beats);

        segments.push(MeasureSegment {
            measure_idx: idx,
            start_secs: cursor_secs,
            duration_secs,
            beats,
            tempo,
        });
        cursor_secs += duration_secs;
    }
    segments
}

/// Map `elapsed_secs` to a position within the score.
///
/// Returns `None` if `elapsed_secs` is negative or past the end of the last measure.
/// Pass the same [`PlaybackOptions`] used for [`to_playback_events`] so that `loop_region`
/// and tempo overrides are applied consistently.
pub fn compute_playback_position(
    score: &Score,
    options: &PlaybackOptions,
    elapsed_secs: f64,
) -> Option<PlaybackPosition> {
    if elapsed_secs < 0.0 {
        return None;
    }
    let holds = score_fermata_holds(score, options);
    let elapsed_secs = fermata_unwarp_secs(elapsed_secs, &holds);
    let segments = build_measure_segments(score, options);
    for seg in &segments {
        if elapsed_secs < seg.start_secs + seg.duration_secs + 1e-9 {
            let beat = seg
                .tempo
                .beats_at_seconds(seg.beats, elapsed_secs - seg.start_secs)
                .clamp(0.0, seg.beats);
            return Some(PlaybackPosition {
                measure_index: seg.measure_idx,
                beat,
            });
        }
    }
    None
}
