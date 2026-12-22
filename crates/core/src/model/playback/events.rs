use super::*;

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
                DynamicTimeline::for_staff(staff, &seq)
            } else {
                DynamicTimeline::for_staves(
                    &part.staves,
                    &seq,
                    Some(&measure_lengths),
                    Some((
                        part_index,
                        staff_index,
                        &shared_dynamic_keys,
                        &shared_hairpin_keys,
                    )),
                )
            };
            for voice_idx in 0..4usize {
                let mut time_beats = 0.0f64;
                let mut time_secs_cursor = 0.0f64;
                let mut current_bpm = bpm;
                let mut prior_note_events = 0..0;
                // Reconstruct channel state along the played prefix when playback starts
                // inside a selection, including repeats and skipped endings.
                let mut active_named_channel = None;
                if let Some(&first) = seq.first() {
                    for &idx in full_seq.iter().take_while(|&&idx| idx != first) {
                        if let Some(measure) = staff.measures.get(idx) {
                            let mut switches: Vec<_> = measure
                                .channel_switches
                                .iter()
                                .filter(|switch| {
                                    switch.voice == voice_idx && switch.position_beats.is_finite()
                                })
                                .collect();
                            switches.sort_by(|a, b| a.position_beats.total_cmp(&b.position_beats));
                            for switch in switches {
                                if let Some(channel) = part
                                    .named_channels
                                    .iter()
                                    .find(|channel| channel.name == switch.channel_name)
                                {
                                    active_named_channel = Some(channel);
                                }
                            }
                        }
                    }
                }
                for (seq_position, &idx) in seq.iter().enumerate() {
                    let measure = match staff.measures.get(idx) {
                        Some(m) => m,
                        None => continue,
                    };
                    let instrument = measure
                        .instrument_change
                        .as_ref()
                        .or(part.instrument.as_ref());
                    let base_channel =
                        instrument.map_or(part.midi_channel, |value| value.midi_channel);
                    let default_program =
                        instrument.map_or(part.midi_program, |value| value.midi_program);
                    let instrument_id = instrument.map(|value| value.id.clone());
                    let tempo = tempo_marks
                        .get(idx)
                        .cloned()
                        .unwrap_or_default()
                        .measure_tempo(options, current_bpm);
                    let measure_beats = measure_lengths[idx];
                    let grid_offset_beats = if idx == 0
                        && measure_beats
                            < staff
                                .meter_at(idx, &score.settings.time_signature)
                                .total_beats()
                    {
                        (staff
                            .meter_at(idx, &score.settings.time_signature)
                            .total_beats()
                            - measure_beats)
                            .max(0.0)
                    } else {
                        0.0
                    };
                    let measure_start_beats = time_beats;
                    let measure_start_secs = time_secs_cursor;
                    let mut local_beats = 0.0f64;
                    // Unswung position, which dynamic markings are keyed by.
                    let mut written_beats = 0.0f64;
                    let mut swing_second = false;
                    let mut switches: Vec<_> = measure
                        .channel_switches
                        .iter()
                        .filter(|switch| {
                            switch.voice == voice_idx && switch.position_beats.is_finite()
                        })
                        .collect();
                    switches.sort_by(|a, b| a.position_beats.total_cmp(&b.position_beats));
                    let mut next_switch = 0;
                    for (note_index, note) in measure.voices[voice_idx].iter().enumerate() {
                        if note.is_grace || note.is_cue {
                            continue;
                        }
                        let onset_written_beats = written_beats;
                        while let Some(switch) = switches
                            .get(next_switch)
                            .filter(|switch| switch.position_beats <= onset_written_beats + 1e-9)
                        {
                            if let Some(channel) = part
                                .named_channels
                                .iter()
                                .find(|channel| channel.name == switch.channel_name)
                            {
                                active_named_channel = Some(channel);
                            }
                            next_switch += 1;
                        }
                        let channel =
                            active_named_channel.map_or(base_channel, |value| value.midi_channel);
                        written_beats += note.beats();
                        let dur = if let Some(ratio) = swing_ratio {
                            if swing_second {
                                swing_second = false;
                                (1.0 - ratio) * note.beats() * 2.0
                            } else if starts_swing_pair(
                                &measure.voices[voice_idx],
                                note_index,
                                onset_written_beats,
                                grid_offset_beats,
                                measure_beats,
                                &options.swing_unit,
                            ) {
                                swing_second = true;
                                ratio * note.beats() * 2.0
                            } else {
                                note.beats()
                            }
                        } else {
                            note.beats()
                        };
                        if !note.is_rest {
                            // MIDI program changes are keyed to the source's physical tick
                            // timeline. Use the written onset, so opt-in swing does not move a
                            // change across the note it belongs to.
                            let source_tick = measure_tick_starts[idx]
                                .saturating_add((onset_written_beats * 480.0).round() as u64);
                            let mut program = default_program;
                            let mut latest_change_tick = 0_u64;
                            for change in &part.midi_program_changes {
                                if change.channel == channel
                                    && change.tick <= source_tick
                                    && change.tick >= latest_change_tick
                                {
                                    program = change.program;
                                    latest_change_tick = change.tick;
                                }
                            }
                            if let Some(named) = active_named_channel {
                                program = named.program;
                            }
                            let mut velocity =
                                dynamics.velocity(seq_position, onset_written_beats, note.dynamic);
                            let mut sounding_dur = dur;
                            for art in &note.articulations {
                                match art {
                                    Articulation::Staccato | Articulation::Staccatissimo => {
                                        sounding_dur *= 0.5;
                                    }
                                    Articulation::Accent | Articulation::Marcato => {
                                        velocity = velocity.saturating_add(20).min(127);
                                    }
                                    // Extensions are applied score-wide after tie resolution.
                                    // Values below one retain their existing shortening behavior.
                                    Articulation::Fermata
                                        if options.fermata_multiplier.is_finite()
                                            && options.fermata_multiplier < 1.0 =>
                                    {
                                        sounding_dur *= options.fermata_multiplier.max(0.0);
                                    }
                                    _ => {}
                                }
                            }
                            // Keep the legacy note-on hint when an independent pedal-down
                            // happens exactly at this note's written onset.
                            let pedal = (note.pedal_start
                                && !timed_pedal_anchors.contains(&(
                                    part_index,
                                    staff_index,
                                    idx,
                                    voice_idx,
                                    note_index,
                                    true,
                                )))
                                || measure.timed_pedals.iter().any(|pedal| {
                                    pedal.down
                                        && (pedal.position_beats - onset_written_beats).abs() < 1e-9
                                });
                            let fermata_hold_beats = if options.fermata_hold_beats.is_finite() {
                                options.fermata_hold_beats.max(0.0)
                            } else {
                                0.0
                            };
                            let post_note_pause_beats =
                                note.articulations
                                    .iter()
                                    .fold(0.0f64, |pause, articulation| {
                                        pause.max(match articulation {
                                            Articulation::BreathMark => 0.25,
                                            Articulation::Caesura => 0.5,
                                            Articulation::Fermata => fermata_hold_beats,
                                            _ => 0.0,
                                        })
                                    });
                            let transpose = if channel == 9 {
                                0i8
                            } else {
                                staff.transpose_semitones.saturating_add(
                                    instrument.map_or(0, |value| value.transpose_semitones),
                                )
                            };
                            let main_event_start = events.len();
                            for (pitch_index, pitch) in note.pitches.iter().enumerate() {
                                // An unpitched note sounds its instrument's percussion key.
                                let percussion = part.percussion_key(note, pitch_index);
                                let transpose = if percussion.is_some() { 0 } else { transpose };
                                let midi = percussion.map_or_else(
                                    || (pitch.to_midi() + transpose as i16).clamp(0, 127) as u8,
                                    |key| key.min(127),
                                );
                                events.push(PlaybackEvent {
                                    address: Some(format!(
                                        "{part_index}:{staff_index}:{idx}:{voice_idx}:{note_index}"
                                    )),
                                    source: Some(NoteAddr {
                                        part: part_index,
                                        staff: staff_index,
                                        measure: idx,
                                        voice: voice_idx,
                                        note: note_index,
                                    }),
                                    source_voice_number: measure.source_voice_numbers[voice_idx],
                                    time_beats: measure_start_beats + local_beats,
                                    time_secs: measure_start_secs
                                        + tempo.seconds(measure_beats, local_beats),
                                    pitch_midi: midi,
                                    pitch_midi_cents: if percussion.is_some() {
                                        i32::from(midi) * 100
                                    } else {
                                        pitch.to_midi_cents() + transpose as i32 * 100
                                    },
                                    pitch_bend_curve: note.guitar_bend_curve.clone(),
                                    post_note_pause_beats,
                                    articulations: note.articulations.clone(),
                                    chord_symbol: note.chord_symbol.clone(),
                                    guitar_technique: note.guitar_technique.clone(),
                                    velocity,
                                    duration_beats: sounding_dur,
                                    duration_secs: tempo
                                        .seconds(measure_beats, local_beats + sounding_dur)
                                        - tempo.seconds(measure_beats, local_beats),
                                    pedal,
                                    part_index,
                                    channel,
                                    program,
                                    instrument_id: instrument_id.clone(),
                                    is_metronome: false,
                                });
                            }
                            let main_event_end = events.len();
                            let voice = &measure.voices[voice_idx];
                            let mut grace_start = note_index;
                            while grace_start > 0 && voice[grace_start - 1].is_grace {
                                grace_start -= 1;
                            }
                            if grace_start < note_index && main_event_start < main_event_end {
                                let graces = &voice[grace_start..note_index];
                                // A short written grace group occupies part of the preceding
                                // rhythmic slot. At the start of playback it takes time from
                                // the following main note instead; the bar length is unchanged.
                                let written: Vec<f64> = graces
                                    .iter()
                                    .map(|grace| {
                                        (grace.duration.beats(grace.dot_count) * 0.25).min(0.25)
                                    })
                                    .collect();
                                let requested: f64 = written.iter().sum();
                                let prior_onset = prior_note_events
                                    .clone()
                                    .next()
                                    .map(|index| events[index].time_beats - measure_start_beats)
                                    .unwrap_or(0.0);
                                let before = requested
                                    .min(local_beats * 0.5)
                                    .min((local_beats - prior_onset).max(0.0) * 0.5);
                                let take_from_previous = before > 0.0;
                                let grace_total = if take_from_previous {
                                    before
                                } else {
                                    requested.min(sounding_dur * 0.5)
                                };
                                if grace_total > 0.0 {
                                    let grace_start_beat = if take_from_previous {
                                        local_beats - grace_total
                                    } else {
                                        local_beats
                                    };
                                    let grace_start_secs = measure_start_secs
                                        + tempo.seconds(measure_beats, grace_start_beat);
                                    if take_from_previous {
                                        for event in &mut events[prior_note_events.clone()] {
                                            if event.time_beats + event.duration_beats
                                                > measure_start_beats + grace_start_beat
                                            {
                                                event.duration_beats = measure_start_beats
                                                    + grace_start_beat
                                                    - event.time_beats;
                                                event.duration_secs =
                                                    grace_start_secs - event.time_secs;
                                            }
                                        }
                                    } else {
                                        let shifted_beat = local_beats + grace_total;
                                        let shifted_secs = measure_start_secs
                                            + tempo.seconds(measure_beats, shifted_beat);
                                        for event in &mut events[main_event_start..main_event_end] {
                                            event.time_beats = measure_start_beats + shifted_beat;
                                            event.time_secs = shifted_secs;
                                            event.duration_beats -= grace_total;
                                            event.duration_secs = tempo
                                                .seconds(measure_beats, local_beats + sounding_dur)
                                                - tempo.seconds(measure_beats, shifted_beat);
                                        }
                                    }
                                    let mut cursor = grace_start_beat;
                                    for (offset, grace) in graces.iter().enumerate() {
                                        let grace_beats = grace_total * written[offset] / requested;
                                        let grace_end = cursor + grace_beats;
                                        for (pitch_index, pitch) in grace.pitches.iter().enumerate()
                                        {
                                            let percussion =
                                                part.percussion_key(grace, pitch_index);
                                            let pitch_transpose =
                                                if percussion.is_some() { 0 } else { transpose };
                                            let mut event = events[main_event_start].clone();
                                            event.address = Some(format!(
                                                "{part_index}:{staff_index}:{idx}:{voice_idx}:{}",
                                                grace_start + offset
                                            ));
                                            event.source = Some(NoteAddr {
                                                part: part_index,
                                                staff: staff_index,
                                                measure: idx,
                                                voice: voice_idx,
                                                note: grace_start + offset,
                                            });
                                            event.pitch_midi = percussion.map_or_else(
                                                || {
                                                    (pitch.to_midi() + pitch_transpose as i16)
                                                        .clamp(0, 127)
                                                        as u8
                                                },
                                                |key| key.min(127),
                                            );
                                            event.pitch_midi_cents = if percussion.is_some() {
                                                i32::from(event.pitch_midi) * 100
                                            } else {
                                                pitch.to_midi_cents()
                                                    + i32::from(pitch_transpose) * 100
                                            };
                                            event.time_beats = measure_start_beats + cursor;
                                            event.time_secs = measure_start_secs
                                                + tempo.seconds(measure_beats, cursor);
                                            event.duration_beats = grace_beats;
                                            event.duration_secs = tempo
                                                .seconds(measure_beats, grace_end)
                                                - tempo.seconds(measure_beats, cursor);
                                            event.articulations = grace.articulations.clone();
                                            event.pitch_bend_curve =
                                                grace.guitar_bend_curve.clone();
                                            event.guitar_technique = grace.guitar_technique.clone();
                                            event.chord_symbol = grace.chord_symbol.clone();
                                            event.post_note_pause_beats = 0.0;
                                            event.velocity = dynamics.velocity(
                                                seq_position,
                                                onset_written_beats,
                                                grace.dynamic,
                                            );
                                            event.pedal = grace.pedal_start;
                                            events.push(event);
                                        }
                                        cursor = grace_end;
                                    }
                                }
                            }
                            prior_note_events = main_event_start..main_event_end;
                        }
                        local_beats += dur;
                    }
                    // A direction can occur after the final note or in an otherwise silent
                    // measure and must still affect this voice in the following measure.
                    for switch in switches
                        .iter()
                        .skip(next_switch)
                        .filter(|switch| switch.position_beats <= measure_beats + 1e-9)
                    {
                        if let Some(channel) = part
                            .named_channels
                            .iter()
                            .find(|channel| channel.name == switch.channel_name)
                        {
                            active_named_channel = Some(channel);
                        }
                    }
                    // A voice may omit rests, but the next measure still starts
                    // at the notated bar boundary. This also keeps sparse voices
                    // aligned with compute_playback_position and other voices.
                    time_beats = measure_start_beats + measure_beats;
                    time_secs_cursor =
                        measure_start_secs + tempo.seconds(measure_beats, measure_beats);
                    current_bpm = tempo.end_bpm(measure_beats);
                }
            }
        }
    }

    if let Some(ref metro) = options.metronome {
        let mut cursor_secs = 0.0f64;
        let mut cursor_beats = 0.0f64;
        let mut metro_bpm = bpm;
        for &idx in &seq {
            let first_staff = score.parts.first().and_then(|p| p.staves.first());
            let tempo = tempo_marks
                .get(idx)
                .cloned()
                .unwrap_or_default()
                .measure_tempo(options, metro_bpm);
            let ts = first_staff.map_or(&score.settings.time_signature, |s| {
                s.meter_at(idx, &score.settings.time_signature)
            });
            let measure_beats = measure_lengths[idx];
            let beat_unit = ts.beat_unit_beats();
            let num_beats = (measure_beats / beat_unit).round() as u32;
            for b in 0..num_beats {
                let is_accent = b == 0;
                let beat_offset_beats = b as f64 * beat_unit;
                let beat_offset_secs = tempo.seconds(measure_beats, beat_offset_beats);
                events.push(PlaybackEvent {
                    address: None,
                    source: None,
                    source_voice_number: None,
                    time_beats: cursor_beats + b as f64 * beat_unit,
                    time_secs: cursor_secs + beat_offset_secs,
                    pitch_midi: if is_accent {
                        metro.accent_pitch
                    } else {
                        metro.beat_pitch
                    },
                    pitch_midi_cents: i32::from(if is_accent {
                        metro.accent_pitch
                    } else {
                        metro.beat_pitch
                    }) * 100,
                    pitch_bend_curve: Vec::new(),
                    post_note_pause_beats: 0.0,
                    articulations: Vec::new(),
                    chord_symbol: None,
                    guitar_technique: None,
                    velocity: if is_accent {
                        metro.accent_velocity
                    } else {
                        metro.beat_velocity
                    },
                    duration_beats: beat_unit * 0.1,
                    duration_secs: tempo
                        .seconds(measure_beats, beat_offset_beats + beat_unit * 0.1)
                        - beat_offset_secs,
                    pedal: false,
                    part_index: usize::MAX,
                    channel: metro.channel,
                    program: 0,
                    instrument_id: None,
                    is_metronome: true,
                });
            }
            cursor_secs += tempo.seconds(measure_beats, measure_beats);
            cursor_beats += measure_beats;
            metro_bpm = tempo.end_bpm(measure_beats);
        }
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
    events = apply_realization_profile(score, events, options.realization_profile);
    events.sort_by(|a, b| {
        a.time_beats
            .partial_cmp(&b.time_beats)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    events
}
