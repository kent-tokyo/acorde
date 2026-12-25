use super::*;
use crate::{InstrumentDefinition, NamedInstrumentChannel};

/// One voice of one staff, played through the bar order.
pub(super) struct VoiceProjection<'a> {
    pub(super) score: &'a Score,
    pub(super) options: &'a PlaybackOptions,
    pub(super) part: &'a crate::Part,
    pub(super) staff: &'a crate::Staff,
    pub(super) part_index: usize,
    pub(super) staff_index: usize,
    pub(super) voice_idx: usize,
    pub(super) dynamics: &'a DynamicTimeline,
    pub(super) timeline: &'a Timeline<'a>,
}

/// Where the current bar falls and which instrument plays it.
pub(super) struct PlayedBar<'a> {
    pub(super) measure: &'a Measure,
    pub(super) idx: usize,
    pub(super) seq_position: usize,
    pub(super) instrument: Option<&'a InstrumentDefinition>,
    pub(super) instrument_id: Option<String>,
    pub(super) tempo: MeasureTempo,
    pub(super) measure_beats: f64,
    pub(super) start_beats: f64,
    pub(super) start_secs: f64,
}

/// One sounding note of the bar.
pub(super) struct PlayedNote<'a> {
    pub(super) note: &'a Note,
    pub(super) note_index: usize,
    pub(super) channel: u8,
    pub(super) program: u8,
    pub(super) onset_written_beats: f64,
    pub(super) local_beats: f64,
    pub(super) dur: f64,
}

/// What a sounded note leaves for its grace notes.
pub(super) struct MainEvents {
    pub(super) range: std::ops::Range<usize>,
    pub(super) sounding_dur: f64,
    pub(super) transpose: i8,
}

impl<'a> VoiceProjection<'a> {
    pub(super) fn project(&self, events: &mut Vec<PlaybackEvent>) {
        let &VoiceProjection {
            options,
            part,
            staff,
            voice_idx,
            timeline,
            score,
            ..
        } = self;
        let Timeline {
            tempo_marks,
            measure_lengths,
            seq,
            swing_ratio,
            ..
        } = timeline;
        let swing_ratio = *swing_ratio;
        let bpm = timeline.bpm;
        let mut time_beats = 0.0f64;
        let mut time_secs_cursor = 0.0f64;
        let mut current_bpm = bpm;
        let mut prior_note_events = 0..0;
        let mut active_named_channel = self.channel_at_start();
        for (seq_position, &idx) in seq.iter().enumerate() {
            let measure = match staff.measures.get(idx) {
                Some(m) => m,
                None => continue,
            };
            let instrument = measure
                .instrument_change
                .as_ref()
                .or(part.instrument.as_ref());
            let base_channel = instrument.map_or(part.midi_channel, |value| value.midi_channel);
            let default_program = instrument.map_or(part.midi_program, |value| value.midi_program);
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
                .filter(|switch| switch.voice == voice_idx && switch.position_beats.is_finite())
                .collect();
            switches.sort_by(|a, b| a.position_beats.total_cmp(&b.position_beats));
            let mut next_switch = 0;
            let bar = PlayedBar {
                measure,
                idx,
                seq_position,
                instrument,
                instrument_id,
                tempo,
                measure_beats,
                start_beats: measure_start_beats,
                start_secs: measure_start_secs,
            };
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
                let channel = active_named_channel.map_or(base_channel, |value| value.midi_channel);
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
                    let source_tick = timeline.measure_tick_starts[idx]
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
                    let played = PlayedNote {
                        note,
                        note_index,
                        channel,
                        program,
                        onset_written_beats,
                        local_beats,
                        dur,
                    };
                    let main = self.push_note(events, &bar, &played);
                    self.push_graces(events, &bar, &played, &main, prior_note_events.clone());
                    prior_note_events = main.range;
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
            time_secs_cursor = measure_start_secs + bar.tempo.seconds(measure_beats, measure_beats);
            current_bpm = bar.tempo.end_bpm(measure_beats);
        }
    }

    /// Reconstruct channel state along the played prefix when playback starts
    /// inside a selection, including repeats and skipped endings.
    fn channel_at_start(&self) -> Option<&'a NamedInstrumentChannel> {
        let &VoiceProjection {
            part,
            staff,
            voice_idx,
            timeline,
            ..
        } = self;
        let Timeline { seq, full_seq, .. } = timeline;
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
        active_named_channel
    }

    /// The events of a note's own pitches.
    fn push_note(
        &self,
        events: &mut Vec<PlaybackEvent>,
        bar: &PlayedBar<'_>,
        played: &PlayedNote<'_>,
    ) -> MainEvents {
        let &VoiceProjection {
            options,
            part,
            staff,
            part_index,
            staff_index,
            voice_idx,
            dynamics,
            timeline,
            ..
        } = self;
        let &PlayedBar {
            measure,
            idx,
            seq_position,
            instrument,
            measure_beats,
            start_beats: measure_start_beats,
            start_secs: measure_start_secs,
            ..
        } = bar;
        let (tempo, instrument_id) = (&bar.tempo, &bar.instrument_id);
        let &PlayedNote {
            note,
            note_index,
            channel,
            program,
            onset_written_beats,
            local_beats,
            dur,
        } = played;
        let mut velocity = dynamics.velocity(seq_position, onset_written_beats, note.dynamic);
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
            && !timeline.timed_pedal_anchors.contains(&(
                part_index,
                staff_index,
                idx,
                voice_idx,
                note_index,
                true,
            )))
            || measure.timed_pedals.iter().any(|pedal| {
                pedal.down && (pedal.position_beats - onset_written_beats).abs() < 1e-9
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
            staff
                .transpose_semitones
                .saturating_add(instrument.map_or(0, |value| value.transpose_semitones))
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
                time_secs: measure_start_secs + tempo.seconds(measure_beats, local_beats),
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
                duration_secs: tempo.seconds(measure_beats, local_beats + sounding_dur)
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
        MainEvents {
            range: main_event_start..main_event_end,
            sounding_dur,
            transpose,
        }
    }
}
