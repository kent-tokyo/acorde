use super::*;

/// The click track: one event per beat of every played bar.
pub(super) fn push_metronome(
    events: &mut Vec<PlaybackEvent>,
    timeline: &Timeline<'_>,
    metro: &MetronomeConfig,
) {
    let &Timeline {
        score,
        options,
        bpm,
        ..
    } = timeline;
    let Timeline {
        tempo_marks,
        measure_lengths,
        seq,
        ..
    } = timeline;
    let mut cursor_secs = 0.0f64;
    let mut cursor_beats = 0.0f64;
    let mut metro_bpm = bpm;
    for &idx in seq {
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
                duration_secs: tempo.seconds(measure_beats, beat_offset_beats + beat_unit * 0.1)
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
