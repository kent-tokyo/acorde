use super::*;

mod grace;
mod metronome;
mod voice;
use metronome::push_metronome;
use voice::VoiceProjection;

/// The score's played bar order and clock, shared by every voice.
struct Timeline<'a> {
    score: &'a Score,
    options: &'a PlaybackOptions,
    bpm: f64,
    tempo_marks: Vec<ScoreTempoMark>,
    measure_lengths: Vec<f64>,
    measure_tick_starts: Vec<u64>,
    full_seq: Vec<usize>,
    seq: Vec<usize>,
    swing_ratio: Option<f64>,
    timed_pedal_anchors: BTreeSet<(usize, usize, usize, usize, usize, bool)>,
}

/// Convert a [`Score`] into a flat, time-ordered list of [`PlaybackEvent`]s.
///
/// All parts, staves, and voices are included unless excluded via [`PlaybackOptions`].
/// Repeat sections and volta brackets are expanded using [`measure_sequence`].
/// Events are sorted by `time_beats`.
pub fn to_playback_events(score: &Score, options: &PlaybackOptions) -> Vec<PlaybackEvent> {
    // A pedal held only as a typed spanner still presses the pedal on its first note.
    let materialized = score.with_legacy_spanner_flags();
    let score: &Score = &materialized;
    let timed_pedal_anchors = timed_pedal_spanner_endpoints(score);
    let bpm = initial_tempo_bpm(score, options);
    let tempo_marks = score_tempo_marks(score);
    let measure_lengths: Vec<f64> = (0..tempo_marks.len())
        .map(|index| score.playback_measure_beats(index))
        .collect();
    let mut measure_tick_starts = Vec::with_capacity(measure_lengths.len());
    let mut next_tick = 0_u64;
    for beats in &measure_lengths {
        measure_tick_starts.push(next_tick);
        next_tick = next_tick.saturating_add((beats * 480.0).round() as u64);
    }
    let swing_ratio = options
        .swing
        .filter(|ratio| ratio.is_finite() && *ratio > 0.5 && *ratio < 1.0);
    let full_seq = measure_sequence(score);
    let seq: Vec<usize> = if let Some((lo, hi)) = options.loop_region {
        full_seq
            .iter()
            .copied()
            .filter(|&idx| idx >= lo && idx <= hi)
            .collect()
    } else {
        full_seq.clone()
    };
    let timeline = Timeline {
        score,
        options,
        bpm,
        tempo_marks,
        measure_lengths,
        measure_tick_starts,
        full_seq,
        seq,
        swing_ratio,
        timed_pedal_anchors,
    };
    let seq = &timeline.seq;
    let measure_lengths = &timeline.measure_lengths;
    let mut events: Vec<PlaybackEvent> = Vec::new();

    for (part_index, part) in score.parts.iter().enumerate() {
        if options.muted_parts.contains(&part_index) {
            continue;
        }
        let selected_note = |address: &NoteAddr| {
            (address.part == part_index).then_some(())?;
            part.staves
                .get(address.staff)?
                .measures
                .get(address.measure)?
                .voices
                .get(address.voice)?
                .get(address.note)
        };
        let shared_dynamic_keys: BTreeSet<ExpressionKey> = options
            .shared_dynamics
            .iter()
            .filter(|address| {
                selected_note(address).is_some_and(|note| !note.is_rest && note.dynamic.is_some())
            })
            .map(expression_key)
            .collect();
        let shared_hairpin_keys: BTreeSet<ExpressionKey> = options
            .shared_hairpins
            .iter()
            .filter(|address| {
                selected_note(address).is_some_and(|note| note.hairpin_start.is_some())
            })
            .map(expression_key)
            .collect();
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let has_shared_foreign = shared_dynamic_keys
                .iter()
                .chain(&shared_hairpin_keys)
                .any(|key| key.1 != staff_index);
            let dynamics = if !has_shared_foreign {
                DynamicTimeline::for_staff(staff, seq)
            } else {
                DynamicTimeline::for_staves(
                    &part.staves,
                    seq,
                    Some(measure_lengths),
                    Some((
                        part_index,
                        staff_index,
                        &shared_dynamic_keys,
                        &shared_hairpin_keys,
                    )),
                )
            };
            for voice_idx in 0..4usize {
                let voice = VoiceProjection {
                    score,
                    options,
                    part,
                    staff,
                    part_index,
                    staff_index,
                    voice_idx,
                    dynamics: &dynamics,
                    timeline: &timeline,
                };
                voice.project(&mut events);
            }
        }
    }

    if let Some(ref metro) = options.metronome {
        push_metronome(&mut events, &timeline, metro);
    }

    // Parts, staves and voices are projected separately. Sort before resolving ties so a
    // continuation moved to another staff or voice follows its start on the shared clock.
    events.sort_by(|a, b| {
        a.time_beats
            .partial_cmp(&b.time_beats)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    events = merge_tied_events(score, options, events);
    events = realize_single_tremolos(score, options, events);
    apply_fermata_holds(&mut events, &score_fermata_holds(score, options));
    events = apply_realization_profile(score, events, options);
    events.sort_by(|a, b| {
        a.time_beats
            .partial_cmp(&b.time_beats)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    events
}
