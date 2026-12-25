use super::voice::{MainEvents, PlayedBar, PlayedNote, VoiceProjection};
use super::*;

impl VoiceProjection<'_> {
    /// The grace notes written before a note, timed out of the slot before it.
    pub(super) fn push_graces(
        &self,
        events: &mut Vec<PlaybackEvent>,
        bar: &PlayedBar<'_>,
        played: &PlayedNote<'_>,
        main: &MainEvents,
        prior_note_events: std::ops::Range<usize>,
    ) {
        let &VoiceProjection {
            part,
            part_index,
            staff_index,
            voice_idx,
            dynamics,
            ..
        } = self;
        let &PlayedBar {
            measure,
            idx,
            seq_position,
            measure_beats,
            start_beats: measure_start_beats,
            start_secs: measure_start_secs,
            ..
        } = bar;
        let tempo = &bar.tempo;
        let &PlayedNote {
            note_index,
            onset_written_beats,
            local_beats,
            ..
        } = played;
        let &MainEvents {
            sounding_dur,
            transpose,
            ..
        } = main;
        let (main_event_start, main_event_end) = (main.range.start, main.range.end);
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
                .map(|grace| (grace.duration.beats(grace.dot_count) * 0.25).min(0.25))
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
                let grace_start_secs =
                    measure_start_secs + tempo.seconds(measure_beats, grace_start_beat);
                if take_from_previous {
                    for event in &mut events[prior_note_events.clone()] {
                        if event.time_beats + event.duration_beats
                            > measure_start_beats + grace_start_beat
                        {
                            event.duration_beats =
                                measure_start_beats + grace_start_beat - event.time_beats;
                            event.duration_secs = grace_start_secs - event.time_secs;
                        }
                    }
                } else {
                    let shifted_beat = local_beats + grace_total;
                    let shifted_secs =
                        measure_start_secs + tempo.seconds(measure_beats, shifted_beat);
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
                    for (pitch_index, pitch) in grace.pitches.iter().enumerate() {
                        let percussion = part.percussion_key(grace, pitch_index);
                        let pitch_transpose = if percussion.is_some() { 0 } else { transpose };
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
                            || (pitch.to_midi() + pitch_transpose as i16).clamp(0, 127) as u8,
                            |key| key.min(127),
                        );
                        event.pitch_midi_cents = if percussion.is_some() {
                            i32::from(event.pitch_midi) * 100
                        } else {
                            pitch.to_midi_cents() + i32::from(pitch_transpose) * 100
                        };
                        event.time_beats = measure_start_beats + cursor;
                        event.time_secs = measure_start_secs + tempo.seconds(measure_beats, cursor);
                        event.duration_beats = grace_beats;
                        event.duration_secs = tempo.seconds(measure_beats, grace_end)
                            - tempo.seconds(measure_beats, cursor);
                        event.articulations = grace.articulations.clone();
                        event.pitch_bend_curve = grace.guitar_bend_curve.clone();
                        event.guitar_technique = grace.guitar_technique.clone();
                        event.chord_symbol = grace.chord_symbol.clone();
                        event.post_note_pause_beats = 0.0;
                        event.velocity =
                            dynamics.velocity(seq_position, onset_written_beats, grace.dynamic);
                        event.pedal = grace.pedal_start;
                        events.push(event);
                    }
                    cursor = grace_end;
                }
            }
        }
    }
}
