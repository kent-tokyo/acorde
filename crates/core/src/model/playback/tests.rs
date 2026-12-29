use super::*;
use crate::model::{
    duration::Duration,
    pitch::{Pitch, Step},
    score::{MidiAftertouch, MidiControlChange, MidiPitchBend, MidiProgramChange, Note, Score},
};

fn opts(bpm: Option<u16>) -> PlaybackOptions {
    PlaybackOptions {
        bpm_override: bpm,
        ..Default::default()
    }
}

#[test]
fn shared_unison_policy_never_merges_different_routing_or_same_voice() {
    let mut score = Score::new("unison", 120, 4, 4, 0, 1);
    let note = Note::new(Pitch::new(Step::A, 3), Duration::Whole);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note.clone()];
    score.parts[0].staves[0].measures[0].voices[1] = vec![note];
    let events = to_playback_events(&score, &PlaybackOptions::default());
    assert_eq!(coalesce_shared_unisons(events.clone()).len(), 1);
    let mut different_program = events.clone();
    different_program[1].program += 1;
    assert_eq!(coalesce_shared_unisons(different_program).len(), 2);
    let mut different_expression = events.clone();
    different_expression[1].velocity += 1;
    assert_eq!(coalesce_shared_unisons(different_expression).len(), 2);
    let mut same_voice = events;
    let voice = same_voice[0].source.as_ref().unwrap().voice;
    same_voice[1].source.as_mut().unwrap().voice = voice;
    assert_eq!(coalesce_shared_unisons(same_voice).len(), 2);
}

#[test]
fn rest_pedal_controls_follow_swing_and_muted_parts() {
    let mut score = Score::new("rest pedal", 120, 2, 4, 0, 1);
    let first = Note::rest(Duration::Eighth);
    let mut second = Note::rest(Duration::Eighth);
    second.pedal_start = true;
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.pedal_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![first, second, note];
    let mut options = PlaybackOptions {
        swing: Some(0.67),
        ..Default::default()
    };
    let manifest =
        build_offline_render_manifest(&score, &options, &OfflineRenderRequest::default()).unwrap();
    let controls: Vec<_> = manifest
        .semantic_events
        .iter()
        .filter_map(|event| match event.kind {
            OfflineRenderSemanticEventKind::Pedal { down } => Some((event.frame, down)),
            _ => None,
        })
        .collect();
    assert_eq!(controls, vec![(16080, true), (24000, false)]);
    options.muted_parts.push(0);
    let muted =
        build_offline_render_manifest(&score, &options, &OfflineRenderRequest::default()).unwrap();
    assert!(
        !muted
            .semantic_events
            .iter()
            .any(|event| matches!(event.kind, OfflineRenderSemanticEventKind::Pedal { .. }))
    );
}

#[test]
fn playback_options_accepts_an_empty_json_object_as_defaults() {
    let parsed: PlaybackOptions = serde_json::from_str("{}").expect("default playback options");
    assert_eq!(parsed, PlaybackOptions::default());
}

#[test]
fn bounded_playback_events_match_unbounded_schedule_within_limit() {
    let score = Score::new("bounded", 120, 4, 4, 0, 1);
    let options = opts(Some(120));
    let unbounded = to_playback_events(&score, &options);
    let bounded = to_playback_events_bounded(&score, &options).expect("bounded schedule");
    assert_eq!(bounded, unbounded);
}

#[test]
fn bars_after_a_meter_change_keep_the_new_meter() {
    use crate::model::duration::Duration;
    use crate::{Note, Pitch, Step, TimeSignature};
    let mut score = Score::new("meter", 120, 4, 4, 0, 3);
    let staff = &mut score.parts[0].staves[0];
    staff.measures[1].time_sig = Some(TimeSignature {
        numerator: 3,
        denominator: 4,
    });
    for measure in &mut staff.measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    }
    let onsets: Vec<f64> = to_playback_events(&score, &opts(Some(120)))
        .iter()
        .filter(|event| event.address.is_some())
        .map(|event| event.time_beats)
        .collect();
    // 4/4, then two bars of 3/4: the third bar starts at 4 + 3, not 4 + 4.
    assert_eq!(onsets, vec![0.0, 4.0, 7.0]);
}

#[test]
fn tempo_written_on_either_part_governs_the_whole_score() {
    let mut score = Score::new("shared tempo", 120, 4, 4, 0, 2);
    let mut second = score.parts[0].clone();
    second.id = "second".into();
    score.parts.push(second);
    for part in &mut score.parts {
        for measure in &mut part.staves[0].measures {
            measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
        }
    }
    score.parts[0].staves[0].measures[0].tempo = Some(92);
    score.parts[1].staves[0].measures[1].tempo = Some(60);
    let options = PlaybackOptions {
        metronome: Some(MetronomeConfig::default()),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    for part_index in 0..2 {
        let first = events
            .iter()
            .find(|event| {
                event.part_index == part_index
                    && event
                        .source
                        .as_ref()
                        .is_some_and(|source| source.measure == 0)
            })
            .unwrap();
        let second = events
            .iter()
            .find(|event| {
                event.part_index == part_index
                    && event
                        .source
                        .as_ref()
                        .is_some_and(|source| source.measure == 1)
            })
            .unwrap();
        assert!((first.duration_secs - 60.0 / 92.0).abs() < 1e-9);
        assert!((second.time_secs - 4.0 * 60.0 / 92.0).abs() < 1e-9);
        assert!((second.duration_secs - 1.0).abs() < 1e-9);
    }
    let clicks: Vec<_> = events.iter().filter(|event| event.is_metronome).collect();
    assert!((clicks[1].time_secs - 60.0 / 92.0).abs() < 1e-9);
    assert!((clicks[4].time_secs - 4.0 * 60.0 / 92.0).abs() < 1e-9);
    let position = compute_playback_position(&score, &options, 1.5 * 60.0 / 92.0).unwrap();
    assert_eq!(position.measure_index, 0);
    assert!((position.beat - 1.5).abs() < 1e-9);
    let timeline_1 = offline_measure_times(&score, &options, 1, 0, &score_tempo_marks(&score));
    assert!((timeline_1[0].tempo.start_bpm - 92.0).abs() < 1e-9);
    assert!((timeline_1[1].tempo.start_bpm - 60.0).abs() < 1e-9);
}

#[test]
fn empty_score_no_events() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    assert!(to_playback_events(&score, &opts(None)).is_empty());
}

#[test]
fn single_note_at_beat_zero() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].address.as_deref(), Some("0:0:0:0:0"));
    assert_eq!(
        events[0].source,
        Some(NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        })
    );
    assert!((events[0].time_beats).abs() < 1e-9);
    assert_eq!(events[0].pitch_midi, 60);
    assert_eq!(events[0].velocity, 64);
    assert!((events[0].duration_beats - 1.0).abs() < 1e-9);
    assert_eq!(events[0].part_index, 0);
}

#[test]
fn tied_notes_are_one_continuous_playback_event() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    first.tie_start = true;
    let mut second = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    second.tie_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![first, second];

    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].source.as_ref().map(|address| address.note),
        Some(0)
    );
    assert!((events[0].time_beats).abs() < 1e-9);
    assert!((events[0].duration_beats - 2.0).abs() < 1e-9);
    assert!((events[0].duration_secs - 1.0).abs() < 1e-9);
}

#[test]
fn staccato_tied_across_barline_has_one_half_length_attack() {
    for marks in [[true, false], [false, true], [true, true]] {
        let mut score = Score::new("tied staccato", 120, 4, 4, 0, 2);
        let mut first = Note::new(Pitch::new(Step::D, 5), Duration::Eighth);
        first.tie_start = true;
        let mut second = Note::new(Pitch::new(Step::D, 5), Duration::Eighth);
        second.tie_end = true;
        if marks[0] {
            first.articulations.push(Articulation::Staccato);
        }
        if marks[1] {
            second.articulations.push(Articulation::Staccato);
        }
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::rest(Duration::Half),
            Note::rest(Duration::Quarter),
            Note::rest(Duration::Eighth),
            first,
        ];
        score.parts[0].staves[0].measures[1].voices[0] = vec![second];
        let events = to_playback_events(&score, &opts(None));
        assert_eq!(events.len(), 1, "articulations: {marks:?}");
        assert_eq!(events[0].pitch_midi, 74);
        assert_eq!(events[0].time_beats, 3.5);
        assert!(events[0].articulations.contains(&Articulation::Staccato));
        assert!((events[0].duration_beats - 0.5).abs() < 1e-9);
        assert!((events[0].duration_secs - 0.25).abs() < 1e-9);
    }
}

#[test]
fn tied_staccato_uses_tempo_at_sounding_end() {
    let mut score = Score::new("tied tempo", 120, 4, 4, 0, 2);
    let mut first = Note::new(Pitch::new(Step::D, 5), Duration::Eighth);
    first.tie_start = true;
    first.articulations.push(Articulation::Staccato);
    let mut second = Note::new(Pitch::new(Step::D, 5), Duration::Quarter);
    second.dot_count = 1;
    second.tie_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::rest(Duration::Half),
        Note::rest(Duration::Quarter),
        Note::rest(Duration::Eighth),
        first,
    ];
    score.parts[0].staves[0].measures[1].tempo = Some(60);
    score.parts[0].staves[0].measures[1].voices[0] = vec![second];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 1);
    assert!((events[0].duration_beats - 1.0).abs() < 1e-9);
    assert!((events[0].duration_secs - 0.75).abs() < 1e-9);
}

#[test]
fn a_tie_on_one_chord_pitch_holds_only_that_pitch() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    // C–G chord tied on C only into another C–G chord: G re-strikes, C sustains.
    let chord = || {
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.pitches.push(Pitch::new(Step::G, 4));
        note
    };
    let mut first = chord();
    first.set_pitch_ties(&[true, false], &[false, false]);
    let mut second = chord();
    second.set_pitch_ties(&[false, false], &[true, false]);
    assert!(first.tie_start && second.tie_end);
    score.parts[0].staves[0].measures[0].voices[0] = vec![first, second];

    let events = to_playback_events(&score, &opts(None));
    let durations = |midi: u8| {
        events
            .iter()
            .filter(|event| event.pitch_midi == midi)
            .map(|event| event.duration_beats)
            .collect::<Vec<_>>()
    };
    assert_eq!(durations(60), vec![2.0]);
    assert_eq!(durations(67), vec![1.0, 1.0]);
}

#[test]
fn ties_cross_measure_boundaries_and_tempo_changes_without_retriggering() {
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    let first_measure = &mut score.parts[0].staves[0].measures[0];
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    first.tie_start = true;
    first_measure.voices[0] = vec![first];

    let second_measure = &mut score.parts[0].staves[0].measures[1];
    second_measure.tempo = Some(60);
    let mut second = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    second.tie_end = true;
    second_measure.voices[0] = vec![second];

    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].source.as_ref().map(|address| address.measure),
        Some(0)
    );
    assert!((events[0].time_beats).abs() < 1e-9);
    assert!((events[0].duration_beats - 8.0).abs() < 1e-9);
    assert!((events[0].duration_secs - 6.0).abs() < 1e-9);
}

#[test]
fn ties_continue_across_voice_and_staff_changes() {
    let whole_c = || Note::new(Pitch::new(Step::C, 4), Duration::Whole);

    let mut voice_score = Score::new("voice change", 120, 4, 4, 0, 2);
    let mut start = whole_c();
    start.tie_start = true;
    let mut end = whole_c();
    end.tie_end = true;
    voice_score.parts[0].staves[0].measures[0].voices[0] = vec![start.clone()];
    voice_score.parts[0].staves[0].measures[1].voices[1] = vec![end.clone()];
    let events = to_playback_events(&voice_score, &opts(None));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].time_beats, 0.0);
    assert_eq!(events[0].duration_beats, 8.0);

    let mut staff_score = Score::new("staff change", 120, 4, 4, 0, 2);
    let second_staff = staff_score.parts[0].staves[0].clone();
    staff_score.parts[0].staves.push(second_staff);
    staff_score.parts[0].staves[0].measures[0].voices[0] = vec![start];
    staff_score.parts[0].staves[1].measures[1].voices[0] = vec![end];
    let events = to_playback_events(&staff_score, &opts(None));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].time_beats, 0.0);
    assert_eq!(events[0].duration_beats, 8.0);
}

#[test]
fn cross_voice_tie_keeps_independent_unison_attacks() {
    let mut score = Score::new("unison", 120, 4, 4, 0, 2);
    let mut start = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    start.tie_start = true;
    let mut end = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    end.tie_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![start];
    score.parts[0].staves[0].measures[0].voices[1] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    score.parts[0].staves[0].measures[1].voices[1] = vec![end];
    score.parts[0].staves[0].measures[1].voices[2] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];

    let mut durations: Vec<_> = to_playback_events(&score, &opts(None))
        .into_iter()
        .map(|event| event.duration_beats)
        .collect();
    durations.sort_by(f64::total_cmp);
    assert_eq!(durations, vec![4.0, 4.0, 8.0]);
}

#[test]
fn malformed_tie_end_does_not_drop_playback_event() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.tie_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 1);
    assert!((events[0].duration_beats - 1.0).abs() < 1e-9);
}

#[test]
fn microtonal_playback_event_keeps_exact_midi_cents() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![Note::new(
        Pitch::with_microtone(Step::C, 4, 0, 50),
        Duration::Quarter,
    )];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events[0].pitch_midi, 61);
    assert_eq!(events[0].pitch_midi_cents, 6050);
}

#[test]
fn chord_expands_to_multiple_events() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.pitches.push(Pitch::new(Step::E, 4));
    note.pitches.push(Pitch::new(Step::G, 4));
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 3);
    assert!(
        events
            .iter()
            .all(|event| event.address.as_deref() == Some("0:0:0:0:0"))
    );
    assert!(events.iter().all(|e| e.time_beats.abs() < 1e-9));
}

#[test]
fn playback_events_preserve_authored_chord_symbol_without_inventing_notes() {
    let mut score = Score::new("Harmony", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.chord_symbol = Some(ChordSymbol {
        root: "C".into(),
        kind: "major-seventh".into(),
        bass: Some("E".into()),
        placement: None,
        extender: false,
        harmonic_degree: None,
        harmony_function: None,
        harmony_type: None,
        chord_ref: None,
        written: None,
        range_end: None,
        degrees: Vec::new(),
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];

    let events = to_playback_events(&score, &PlaybackOptions::default());
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].pitch_midi, 60);
    assert_eq!(
        events[0]
            .chord_symbol
            .as_ref()
            .map(ChordSymbol::display_text),
        Some("Cmaj7/E".into())
    );
}

#[test]
fn authored_realization_default_keeps_ornament_as_one_semantic_event() {
    let mut score = Score::new("authored ornament", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations.push(Articulation::Trill);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];

    let events = to_playback_events(&score, &PlaybackOptions::default());
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].pitch_midi, 60);
    assert_eq!(events[0].articulations, vec![Articulation::Trill]);
}

fn v2_pitches(fifths: i8, notes: Vec<Note>) -> Vec<(u8, f64)> {
    let mut score = Score::new("diatonic ornament", 60, 4, 4, fifths, 1);
    score.parts[0].staves[0].measures[0].voices[0] = notes;
    to_playback_events(
        &score,
        &PlaybackOptions {
            realization_profile: PlaybackRealizationProfile::OrnamentArpeggioV2,
            ..Default::default()
        },
    )
    .into_iter()
    .map(|event| (event.pitch_midi, event.duration_secs))
    .collect()
}

fn ornamented(step: Step, octave: i8, alter: i8, mark: Articulation) -> Note {
    let mut pitch = Pitch::new(step, octave);
    pitch.alter = alter;
    let mut note = Note::new(pitch, Duration::Quarter);
    note.articulations.push(mark);
    note
}

fn v2_events(notes: Vec<Note>) -> Vec<PlaybackEvent> {
    let mut score = Score::new("guitar", 60, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = notes;
    to_playback_events(
        &score,
        &PlaybackOptions {
            realization_profile: PlaybackRealizationProfile::OrnamentArpeggioV2,
            ..Default::default()
        },
    )
}

#[test]
fn guitar_techniques_shape_length_velocity_and_pitch() {
    let plain = Note::new(Pitch::new(Step::E, 3), Duration::Quarter);
    let mut dead = plain.clone();
    dead.note_head = NoteHead::X;
    let mut muted = plain.clone();
    muted.technique_text = Some("P.M.".into());
    let mut ghost = plain.clone();
    ghost.set_parenthesized(0, true);
    let events = v2_events(vec![plain, dead, muted, ghost]);
    let base = events[0].velocity;
    assert!((events[0].duration_secs - 1.0).abs() < 1e-9);
    assert!((events[1].duration_secs - DEAD_NOTE_SECS).abs() < 1e-9);
    assert!(events[1].velocity < base);
    assert!((events[2].duration_secs - PALM_MUTE_SECS).abs() < 1e-9);
    assert!(events[2].velocity < base);
    assert!(events[3].velocity < base);
    assert!((events[3].duration_secs - 1.0).abs() < 1e-9);
}

#[test]
fn hammer_on_softens_the_next_note_and_harmonic_sounds_the_partial() {
    let mut hammer = Note::new(Pitch::new(Step::A, 3), Duration::Quarter);
    hammer.guitar_technique = Some(GuitarTechnique::HammerOn);
    let target = Note::new(Pitch::new(Step::B, 3), Duration::Quarter);
    // Fret 7 on the open A string (A2) is written E3 and sounds E4.
    let mut harmonic = Note::new(Pitch::new(Step::E, 3), Duration::Quarter);
    harmonic.articulations.push(Articulation::Harmonic);
    harmonic.tab_position = Some(TabPosition { string: 2, fret: 7 });
    // A source that already writes the sounding pitch is left alone.
    let mut sounding = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
    sounding.articulations.push(Articulation::Harmonic);
    sounding.tab_position = Some(TabPosition { string: 2, fret: 7 });
    let mut score = Score::new("guitar", 60, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(crate::TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![hammer, target, harmonic, sounding];
    let events = to_playback_events(
        &score,
        &PlaybackOptions {
            realization_profile: PlaybackRealizationProfile::OrnamentArpeggioV2,
            ..Default::default()
        },
    );
    assert_eq!(
        events[1].velocity + LEGATO_VELOCITY_DROP,
        events[0].velocity
    );
    assert_eq!(events[2].pitch_midi, 64);
    assert_eq!(events[2].pitch_midi_cents, 6_400);
    assert_eq!(events[3].pitch_midi, 64);
}

#[test]
fn let_ring_sounds_until_the_string_is_played_again() {
    let mut first = Note::new(Pitch::new(Step::G, 3), Duration::Eighth);
    first.technique_text = Some("let ring".into());
    first.tab_position = Some(TabPosition { string: 3, fret: 0 });
    let mut other = Note::new(Pitch::new(Step::B, 3), Duration::Eighth);
    other.tab_position = Some(TabPosition { string: 2, fret: 0 });
    let mut again = Note::new(Pitch::new(Step::A, 3), Duration::Quarter);
    again.tab_position = Some(TabPosition { string: 3, fret: 2 });
    let events = v2_events(vec![first, other, again]);
    // The G rings through the B until the third string is played again at one second.
    assert!((events[0].duration_secs - 1.0).abs() < 1e-9, "{events:?}");
    assert!((events[0].duration_beats - 1.0).abs() < 1e-9);
}

#[test]
fn diatonic_trill_uses_the_key_and_tempo() {
    // C major: C trills with D, fourteen notes in one second.
    let events = v2_pitches(0, vec![ornamented(Step::C, 4, 0, Articulation::Trill)]);
    assert_eq!(events.len(), 14);
    assert_eq!(events[0].0, 60);
    assert_eq!(events[1].0, 62);
    // G major: E trills with F sharp.
    let events = v2_pitches(1, vec![ornamented(Step::E, 4, 0, Articulation::Trill)]);
    assert_eq!(events[1].0, 66);
    // F major: A trills with B flat.
    let events = v2_pitches(-1, vec![ornamented(Step::A, 4, 0, Articulation::Trill)]);
    assert_eq!(events[1].0, 70);
    // B is a half step under C.
    let events = v2_pitches(
        0,
        vec![ornamented(Step::C, 5, 0, Articulation::InvertedMordent)],
    );
    assert_eq!(
        events.iter().map(|event| event.0).collect::<Vec<_>>(),
        vec![72, 71, 72]
    );
    assert!((events[2].1 - (1.0 - 2.0 / ORNAMENT_NOTES_PER_SEC)).abs() < 1e-9);
}

#[test]
fn diatonic_ornament_honours_an_earlier_accidental() {
    let mut sharp = Pitch::new(Step::D, 4);
    sharp.alter = 1;
    let events = v2_pitches(
        0,
        vec![
            Note::new(sharp, Duration::Quarter),
            ornamented(Step::C, 4, 0, Articulation::Turn),
        ],
    );
    assert_eq!(
        events.iter().map(|event| event.0).collect::<Vec<_>>(),
        vec![63, 63, 60, 59, 60]
    );
}

#[test]
fn ornament_arpeggio_profile_realizes_trill_with_pinned_timing() {
    let mut score = Score::new("realized ornament", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations.push(Articulation::Trill);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];

    let events = to_playback_events(
        &score,
        &PlaybackOptions {
            realization_profile: PlaybackRealizationProfile::OrnamentArpeggioV1,
            ..Default::default()
        },
    );
    assert_eq!(events.len(), 4);
    assert_eq!(
        events
            .iter()
            .map(|event| event.pitch_midi)
            .collect::<Vec<_>>(),
        vec![60, 61, 60, 61]
    );
    for (index, event) in events.iter().enumerate() {
        assert!((event.time_beats - index as f64 * 0.25).abs() < 1e-9);
        assert!((event.duration_beats - 0.25).abs() < 1e-9);
        assert!((event.time_secs - index as f64 * 0.125).abs() < 1e-9);
        assert!((event.duration_secs - 0.125).abs() < 1e-9);
        assert!(!event.articulations.contains(&Articulation::Trill));
    }
}

#[test]
fn ornament_arpeggio_profile_staggers_chord_in_authored_direction() {
    let mut score = Score::new("realized arpeggio", 120, 4, 4, 0, 1);
    let mut chord = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    chord.pitches.push(Pitch::new(Step::E, 4));
    chord.pitches.push(Pitch::new(Step::G, 4));
    chord.arpeggiate = Some(false);
    score.parts[0].staves[0].measures[0].voices[0] = vec![chord];

    let events = to_playback_events(
        &score,
        &PlaybackOptions {
            realization_profile: PlaybackRealizationProfile::OrnamentArpeggioV1,
            ..Default::default()
        },
    );
    assert_eq!(events.len(), 3);
    let by_pitch: BTreeMap<_, _> = events
        .iter()
        .map(|event| (event.pitch_midi, event.time_beats))
        .collect();
    assert!((by_pitch[&67] - 0.0).abs() < 1e-9);
    assert!((by_pitch[&64] - 0.09).abs() < 1e-9);
    assert!((by_pitch[&60] - 0.18).abs() < 1e-9);
}

#[test]
fn written_grace_steals_time_from_preceding_note() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let previous = Note::new(Pitch::new(Step::F, 4), Duration::Half);
    let mut grace = Note::new(Pitch::new(Step::B, 4), Duration::Eighth);
    grace.is_grace = true;
    let regular = Note::new(Pitch::new(Step::A, 4), Duration::Quarter);
    score.parts[0].staves[0].measures[0].voices[0] = vec![previous, grace, regular];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 3);
    assert_eq!(
        events
            .iter()
            .map(|event| event.pitch_midi)
            .collect::<Vec<_>>(),
        vec![65, 71, 69]
    );
    assert!((events[0].duration_beats - 1.875).abs() < 1e-9);
    assert!((events[1].time_beats - 1.875).abs() < 1e-9);
    assert!((events[1].duration_beats - 0.125).abs() < 1e-9);
    assert!((events[2].time_beats - 2.0).abs() < 1e-9);
    assert!((events[1].time_secs - 0.9375).abs() < 1e-9);
}

#[test]
fn opening_grace_borrows_from_main_note_without_moving_later_notes() {
    let mut score = Score::new("opening grace", 120, 4, 4, 0, 1);
    let mut grace = Note::new(Pitch::new(Step::D, 4), Duration::Eighth);
    grace.is_grace = true;
    let main = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    let next = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
    score.parts[0].staves[0].measures[0].voices[0] = vec![grace, main, next];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 3);
    assert_eq!(
        events
            .iter()
            .map(|event| event.pitch_midi)
            .collect::<Vec<_>>(),
        vec![62, 60, 64]
    );
    assert!((events[0].time_beats).abs() < 1e-9);
    assert!((events[0].duration_beats - 0.125).abs() < 1e-9);
    assert!((events[1].time_beats - 0.125).abs() < 1e-9);
    assert!((events[1].duration_beats - 0.875).abs() < 1e-9);
    assert!((events[2].time_beats - 1.0).abs() < 1e-9);
}

#[test]
fn consecutive_graces_are_ordered_and_cue_notes_remain_silent() {
    let mut score = Score::new("two graces", 120, 4, 4, 0, 1);
    let mut first_grace = Note::new(Pitch::new(Step::D, 4), Duration::Sixteenth);
    first_grace.is_grace = true;
    let mut second_grace = Note::new(Pitch::new(Step::E, 4), Duration::Sixteenth);
    second_grace.is_grace = true;
    let mut cue = Note::new(Pitch::new(Step::B, 4), Duration::Eighth);
    cue.is_cue = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        first_grace,
        second_grace,
        Note::new(Pitch::new(Step::F, 4), Duration::Quarter),
        cue,
    ];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(
        events
            .iter()
            .map(|event| event.pitch_midi)
            .collect::<Vec<_>>(),
        vec![60, 62, 64, 65]
    );
    assert_eq!(
        events
            .iter()
            .map(|event| event.time_beats)
            .collect::<Vec<_>>(),
        vec![0.0, 0.875, 0.9375, 1.0]
    );
    assert!((events[0].duration_beats - 0.875).abs() < 1e-9);
}

#[test]
fn metronome_events_have_no_source_address() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let options = PlaybackOptions {
        metronome: Some(MetronomeConfig::default()),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    assert!(!events.is_empty());
    assert!(events.iter().all(|event| event.address.is_none()));
}

#[test]
fn second_note_has_correct_time() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 2);
    assert!((events[0].time_beats).abs() < 1e-9);
    assert!((events[1].time_beats - 1.0).abs() < 1e-9);
}

#[test]
fn sparse_voice_keeps_measure_boundaries() {
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    let note = || Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    score.parts[0].staves[0].measures[0].voices[1] = vec![note()];
    score.parts[0].staves[0].measures[1].voices[1] = vec![note()];

    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 2);
    assert!((events[0].time_beats).abs() < 1e-9);
    assert!((events[1].time_beats - 4.0).abs() < 1e-9);
    assert!((events[1].time_secs - 2.0).abs() < 1e-9);
}

#[test]
fn time_secs_120_bpm_quarter_note_is_half_second() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let events = to_playback_events(&score, &opts(None));
    assert!((events[0].time_secs).abs() < 1e-9);
    assert!((events[0].duration_secs - 0.5).abs() < 1e-9);
}

#[test]
fn bpm_override_changes_time_secs() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    let events = to_playback_events(&score, &opts(Some(60)));
    assert!((events[0].time_secs).abs() < 1e-9);
    assert!((events[1].time_secs - 1.0).abs() < 1e-9);
}

#[test]
fn tempo_multiplier_preserves_written_tempo_changes_and_ramps() {
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].tempo_ramp_to = Some(60);
    score.parts[0].staves[0].measures[1].tempo = Some(90);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    score.parts[0].staves[0].measures[1].voices[0] =
        vec![Note::new(Pitch::new(Step::D, 4), Duration::Quarter)];
    let options = PlaybackOptions {
        tempo_multiplier: 0.5,
        ..Default::default()
    };

    let events = to_playback_events(&score, &options);
    let second_measure_start = tempo_ramp_seconds(60.0, Some(30.0), 4.0, 4.0);
    assert!((events[1].time_secs - second_measure_start).abs() < 1e-9);

    let one_beat_into_ramp = tempo_ramp_seconds(60.0, Some(30.0), 4.0, 1.0);
    let position = compute_playback_position(&score, &options, one_beat_into_ramp).unwrap();
    assert_eq!(position.measure_index, 0);
    assert!((position.beat - 1.0).abs() < 1e-9);

    let second_measure_position =
        compute_playback_position(&score, &options, second_measure_start + 60.0 / 45.0).unwrap();
    assert_eq!(second_measure_position.measure_index, 1);
    assert!((second_measure_position.beat - 1.0).abs() < 1e-9);
}

#[test]
fn bpm_override_suppresses_written_tempo_changes_and_ramps() {
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].tempo_ramp_to = Some(60);
    score.parts[0].staves[0].measures[1].tempo = Some(90);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    score.parts[0].staves[0].measures[1].voices[0] =
        vec![Note::new(Pitch::new(Step::D, 4), Duration::Quarter)];
    let options = PlaybackOptions {
        bpm_override: Some(120),
        ..Default::default()
    };

    let events = to_playback_events(&score, &options);
    assert!((events[1].time_secs - 2.0).abs() < 1e-9);
    let position = compute_playback_position(&score, &options, 2.5).unwrap();
    assert_eq!(position.measure_index, 1);
    assert!((position.beat - 1.0).abs() < 1e-9);
}

#[test]
fn playback_position_tracks_repeats_rests_and_meter_changes_with_a_tempo_multiplier() {
    use crate::model::notation::{Barline, TimeSignature};

    let mut score = Score::new("transport", 120, 4, 4, 0, 3);
    let staff = &mut score.parts[0].staves[0];
    staff.measures[0].barline_left = Barline::RepeatStart;
    staff.measures[1].time_sig = Some(TimeSignature {
        numerator: 3,
        denominator: 4,
    });
    staff.measures[2].barline_right = Barline::RepeatEnd;
    staff.measures[0].voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    staff.measures[1].voices[0] = vec![Note::rest(Duration::Quarter)];
    staff.measures[2].voices[0] = vec![Note::new(Pitch::new(Step::D, 4), Duration::Quarter)];
    let options = PlaybackOptions {
        tempo_multiplier: 0.5,
        ..Default::default()
    };

    let events = to_playback_events(&score, &options);
    let note_starts: Vec<f64> = events
        .iter()
        .filter(|event| event.address.is_some())
        .map(|event| event.time_secs)
        .collect();
    // 4/4 (4s), then 3/4 rest (3s) and note (3s). The repeat restarts at 10s.
    assert_eq!(note_starts, vec![0.0, 7.0, 10.0, 17.0]);

    let middle = compute_playback_position(&score, &options, 5.0).unwrap();
    assert_eq!(middle.measure_index, 1);
    assert!((middle.beat - 1.0).abs() < 1e-9);

    let repeated = compute_playback_position(&score, &options, 10.5).unwrap();
    assert_eq!(repeated.measure_index, 0);
    assert!((repeated.beat - 0.5).abs() < 1e-9);
}

#[test]
fn transpose_semitones_shifts_midi_output() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].transpose_semitones = -2;
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].pitch_midi, 58);
}

#[test]
fn percussion_channel_9_ignores_transpose_semitones() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].midi_channel = 9;
    score.parts[0].staves[0].transpose_semitones = -2;
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].pitch_midi, 60);
}

#[test]
fn staccato_halves_duration_beats() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations
        .push(crate::model::notation::Articulation::Staccato);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 1);
    assert!((events[0].duration_beats - 0.5).abs() < 1e-9);
}

#[test]
fn staccatissimo_also_halves_duration() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations
        .push(crate::model::notation::Articulation::Staccatissimo);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let events = to_playback_events(&score, &opts(None));
    assert!((events[0].duration_beats - 0.5).abs() < 1e-9);
}

#[test]
fn staccato_does_not_shift_next_note_time() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut n1 = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    n1.articulations
        .push(crate::model::notation::Articulation::Staccato);
    let n2 = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    score.parts[0].staves[0].measures[0].voices[0] = vec![n1, n2];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 2);
    assert!((events[1].time_beats - 1.0).abs() < 1e-9);
}

#[test]
fn dynamics_hold_until_the_next_marking_across_voices_and_bars() {
    use crate::model::notation::Dynamic;
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    let quarters = |dynamics: [Option<Dynamic>; 4]| -> Vec<Note> {
        dynamics
            .into_iter()
            .map(|dynamic| {
                let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
                note.dynamic = dynamic;
                note
            })
            .collect()
    };
    // Bar 1: p, (p), sf, (p) ; bar 2: fp, (p), pf, (f). Voice 2 in bar 1 holds a half
    // note at beat 2, when voice 1's sf sounds, and one at beat 0.
    score.parts[0].staves[0].measures[0].voices[0] =
        quarters([Some(Dynamic::P), None, Some(Dynamic::Sf), None]);
    score.parts[0].staves[0].measures[0].voices[1] = vec![
        Note::new(Pitch::new(Step::C, 3), Duration::Half),
        Note::new(Pitch::new(Step::C, 3), Duration::Half),
    ];
    score.parts[0].staves[0].measures[1].voices[0] =
        quarters([Some(Dynamic::Fp), None, Some(Dynamic::Pf), None]);
    let events = to_playback_events(&score, &opts(None));
    let velocities = |pitch: u8| -> Vec<u8> {
        events
            .iter()
            .filter(|event| event.pitch_midi == pitch)
            .map(|event| event.velocity)
            .collect()
    };
    let (p, f, sf) = (
        Dynamic::P.to_velocity(),
        Dynamic::F.to_velocity(),
        Dynamic::Sf.to_velocity(),
    );
    assert_eq!(velocities(60), vec![p, p, sf, p, f, p, p, f]);
    assert_eq!(velocities(48), vec![p, sf]);
    // Before any marking, notes keep the historical default.
    assert_eq!(
        DynamicTimeline::default().velocity(0, 0.0, None),
        DynamicTimeline::DEFAULT_VELOCITY
    );
}

#[test]
fn timed_dynamic_affects_notes_after_its_beat() {
    use crate::{Dynamic, TimedDynamicDirection};
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = (0..4)
        .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
        .collect();
    measure.timed_dynamics.push(TimedDynamicDirection {
        position_beats: 1.5,
        dynamic: Dynamic::P,
        above: None,
        components: Vec::new(),
    });
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 4);
    assert_eq!(events[1].velocity, DynamicTimeline::DEFAULT_VELOCITY);
    assert_eq!(events[2].velocity, Dynamic::P.to_velocity());
    assert_eq!(events[3].velocity, Dynamic::P.to_velocity());
}

#[test]
fn hairpins_ramp_towards_the_following_marking_or_two_steps() {
    use crate::model::notation::{Dynamic, HairpinKind};
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    let mut bar = |index: usize, dynamics: [Option<Dynamic>; 4], end: Option<Dynamic>| {
        let mut notes: Vec<Note> = dynamics
            .into_iter()
            .map(|dynamic| {
                let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
                note.dynamic = dynamic;
                note
            })
            .collect();
        notes[0].hairpin_start = Some(HairpinKind::Crescendo);
        notes[2].hairpin_end = true;
        notes[3].dynamic = end;
        score.parts[0].staves[0].measures[index].voices[0] = notes;
    };
    // Bar 1: p < (three beats) f. Bar 2: < with nothing after: two steps above f.
    bar(0, [Some(Dynamic::P), None, None, None], Some(Dynamic::F));
    bar(1, [None, None, None, None], None);
    let events = to_playback_events(&score, &opts(None));
    let velocities: Vec<u8> = events.iter().map(|event| event.velocity).collect();
    assert_eq!(&velocities[..4], &[48, 60, 72, 84]);
    assert_eq!(&velocities[4..], &[84, 92, 100, 108]);
}

#[test]
fn explicit_dynamic_at_hairpin_end_overrides_terminal_level_in_all_voices() {
    use crate::{Dynamic, HairpinKind};
    for (hairpin, dynamic, attack, sustain) in [
        (HairpinKind::Crescendo, Dynamic::P, 48, 48),
        (HairpinKind::Decrescendo, Dynamic::F, 84, 84),
        (
            HairpinKind::Decrescendo,
            Dynamic::Sfz,
            Dynamic::Sfz.to_velocity(),
            40,
        ),
        (
            HairpinKind::Crescendo,
            Dynamic::Pf,
            Dynamic::Pf.to_velocity(),
            84,
        ),
    ] {
        let mut score = Score::new("endpoint", 120, 4, 4, 0, 2);
        let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
        first.hairpin_start = Some(hairpin);
        first.hairpin_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![first];
        let mut upper = Note::new(Pitch::new(Step::C, 5), Duration::Half);
        upper.dynamic = Some(dynamic);
        score.parts[0].staves[0].measures[1].voices[0] =
            vec![upper, Note::new(Pitch::new(Step::D, 5), Duration::Half)];
        score.parts[0].staves[0].measures[1].voices[1] = vec![
            Note::new(Pitch::new(Step::E, 4), Duration::Half),
            Note::new(Pitch::new(Step::F, 4), Duration::Half),
        ];
        let events = to_playback_events(&score, &opts(None));
        let at_start: Vec<_> = events
            .iter()
            .filter(|e| (e.time_beats - 4.0).abs() < 1e-9)
            .map(|e| e.velocity)
            .collect();
        let later: Vec<_> = events
            .iter()
            .filter(|e| (e.time_beats - 6.0).abs() < 1e-9)
            .map(|e| e.velocity)
            .collect();
        assert_eq!(at_start, vec![attack, attack]);
        assert_eq!(later, vec![sustain, sustain]);
    }
}

#[test]
fn dynamic_names_round_trip_and_compounds_continue_at_their_second_level() {
    use crate::model::notation::Dynamic;
    for dynamic in Dynamic::ALL {
        assert_eq!(
            Dynamic::from_musicxml_str(dynamic.to_musicxml_str()),
            Some(dynamic)
        );
    }
    assert_eq!(Dynamic::from_musicxml_str("fffff"), Some(Dynamic::Ffff));
    assert_eq!(Dynamic::Sfpp.sustained_level(), Some(Dynamic::Pp));
    assert_eq!(Dynamic::Sfz.sustained_level(), None);
    assert_eq!(Dynamic::from_musicxml_str("other"), None);
}

#[test]
fn accent_boosts_velocity_clamped() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations
        .push(crate::model::notation::Articulation::Accent);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events[0].velocity, 84);
}

#[test]
fn accent_clamped_at_127() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.dynamic = Some(crate::model::notation::Dynamic::Ffff);
    note.articulations
        .push(crate::model::notation::Articulation::Accent);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events[0].velocity, 127);
}

#[test]
fn tenuto_keeps_full_duration() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations
        .push(crate::model::notation::Articulation::Tenuto);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let events = to_playback_events(&score, &opts(None));
    assert!((events[0].duration_beats - 1.0).abs() < 1e-9);
}

#[test]
fn pedal_start_sets_pedal_field() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.pedal_start = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let events = to_playback_events(&score, &opts(None));
    assert!(events[0].pedal);
}

#[test]
fn no_pedal_start_pedal_is_false() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let events = to_playback_events(&score, &opts(None));
    assert!(!events[0].pedal);
}

#[test]
fn set_tempo_at_measure_changes_time_secs() {
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    score.parts[0].staves[0].measures[1].tempo = Some(60);
    score.parts[0].staves[0].measures[1].voices[0] =
        vec![Note::new(Pitch::new(Step::D, 4), Duration::Whole)];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 2);
    assert!((events[0].time_secs).abs() < 1e-9);
    assert!((events[0].duration_secs - 2.0).abs() < 1e-9);
    assert!((events[1].time_secs - 2.0).abs() < 1e-9);
    assert!((events[1].duration_secs - 4.0).abs() < 1e-9);
}

#[test]
fn muted_part_produces_no_events() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let options = PlaybackOptions {
        muted_parts: vec![0],
        ..Default::default()
    };
    assert!(to_playback_events(&score, &options).is_empty());
}

#[test]
fn part_index_field_set_correctly() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events[0].part_index, 0);
}

// ── loop_region ───────────────────────────────────────────────────────────

#[test]
fn loop_region_filters_measures() {
    // 3 measures; notes in measures 0, 1, 2. Loop on [1,2] → only events from 1,2.
    let mut score = Score::new("T", 120, 4, 4, 0, 3);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    }
    let options = PlaybackOptions {
        loop_region: Some((1, 2)),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    assert_eq!(events.len(), 2);
    // First event in the region should start at beat 0 (region-relative)
    assert!((events[0].time_beats).abs() < 1e-9);
}

#[test]
fn loop_region_none_plays_all_measures() {
    let mut score = Score::new("T", 120, 4, 4, 0, 3);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    }
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events.len(), 3);
}

// ── Fermata ───────────────────────────────────────────────────────────────

#[test]
fn whole_measure_rest_fermata_uses_three_four_bar_length() {
    let mut score = Score::new("Measure rest fermata", 120, 3, 4, 0, 2);
    let mut rest = Note::rest(Duration::Whole);
    rest.articulations.push(Articulation::Fermata);
    score.parts[0].staves[0].measures[0].voices[0] = vec![rest];
    score.parts[0].staves[0].measures[1].voices[0] =
        vec![Note::new(Pitch::new(Step::D, 4), Duration::Quarter)];

    let options = PlaybackOptions::default();
    assert_eq!(playback_fermata_pauses(&score, &options), vec![(3.0, 1.5)]);
    let events = to_playback_events(&score, &options);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].time_beats, 4.5);

    // A simultaneous pitched fermata is one shared hold at the barline.
    let mut held = Note::new(Pitch::new(Step::C, 4), Duration::Half);
    held.dot_count = 1;
    held.articulations.push(Articulation::Fermata);
    score.parts[0].staves[0].measures[0].voices[1] = vec![held];
    assert_eq!(playback_fermata_pauses(&score, &options), vec![(3.0, 1.5)]);
    let events = to_playback_events(&score, &options);
    assert_eq!(
        events
            .iter()
            .find(|event| event.pitch_midi == 62)
            .unwrap()
            .time_beats,
        4.5
    );
}

#[test]
fn fermata_holds_a_shared_clock_across_voices_and_repeat_traversal() {
    use crate::model::notation::Barline;
    let mut score = Score::new("Shared fermata", 120, 3, 4, 0, 1);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.barline_left = Barline::RepeatStart;
    measure.barline_right = Barline::RepeatEnd;
    let mut held = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    held.articulations.push(Articulation::Fermata);
    measure.voices[0] = vec![
        held,
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::E, 4), Duration::Quarter),
    ];
    measure.voices[1] = vec![
        Note::new(Pitch::new(Step::C, 3), Duration::Half),
        Note::new(Pitch::new(Step::G, 3), Duration::Quarter),
    ];
    let events = to_playback_events(&score, &PlaybackOptions::default());
    let onsets = |pitch| {
        events
            .iter()
            .filter(|event| event.pitch_midi == pitch)
            .map(|event| event.time_beats)
            .collect::<Vec<_>>()
    };
    assert_eq!(onsets(60), vec![0.0, 3.5]);
    assert_eq!(onsets(62), vec![1.5, 5.0]);
    assert_eq!(onsets(64), vec![2.5, 6.0]);
    assert_eq!(onsets(55), vec![2.5, 6.0]);
    let bass = events.iter().find(|event| event.pitch_midi == 48).unwrap();
    assert_eq!(bass.duration_beats, 2.5);
    assert_eq!(bass.duration_secs, 1.25);
    assert!((super::super::score::score_duration_secs(&score) - 3.5).abs() < 1e-9);
    assert!((super::super::score::score_duration_secs_region(&score, (0, 0)) - 3.5).abs() < 1e-9);
}

#[test]
fn simultaneous_fermatas_hold_once_and_delay_rest_pedal_and_position() {
    let mut score = Score::new("Two staves", 120, 3, 4, 0, 1);
    let mut held = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    held.articulations.push(Articulation::Fermata);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        held.clone(),
        Note::new(Pitch::new(Step::D, 4), Duration::Half),
    ];
    let mut lower = score.parts[0].staves[0].clone();
    held.pitches[0] = Pitch::new(Step::C, 3);
    let mut rest = Note::rest(Duration::Quarter);
    rest.pedal_start = true;
    lower.measures[0].voices[0] = vec![
        held,
        rest,
        Note::new(Pitch::new(Step::E, 3), Duration::Quarter),
    ];
    lower.measures[0].voices[1] = vec![
        Note::new(Pitch::new(Step::C, 2), Duration::Half),
        Note::rest(Duration::Quarter),
    ];
    score.parts[0].staves.push(lower);
    let opts = PlaybackOptions::default();
    let events = to_playback_events(&score, &opts);
    assert_eq!(
        events
            .iter()
            .find(|event| event.pitch_midi == 62)
            .unwrap()
            .time_beats,
        1.5
    );
    assert_eq!(
        events
            .iter()
            .find(|event| event.pitch_midi == 36)
            .unwrap()
            .duration_beats,
        2.5
    );
    let manifest = build_offline_render_manifest(
        &score,
        &opts,
        &OfflineRenderRequest {
            sample_rate_hz: 48_000,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(manifest.semantic_events.iter().any(|event| matches!(
        event.kind,
        OfflineRenderSemanticEventKind::Pedal { down: true }
    ) && event.frame == 36_000));
    let position = compute_playback_position(&score, &opts, 0.625).unwrap();
    assert!((position.beat - 1.0).abs() < 1e-9);
    let position = compute_playback_position(&score, &opts, 1.0).unwrap();
    assert!((position.beat - 1.5).abs() < 1e-9);
}

#[test]
fn fermata_multiplier_extends_duration() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations
        .push(crate::model::notation::Articulation::Fermata);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let options = PlaybackOptions {
        fermata_multiplier: 2.0,
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    assert_eq!(events.len(), 1);
    assert!((events[0].duration_beats - 2.0).abs() < 1e-9);
}

#[test]
fn a_fermata_on_a_swung_note_holds_for_its_swung_length() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut notes: Vec<Note> = [Step::C, Step::D, Step::E, Step::F]
        .into_iter()
        .map(|step| Note::new(Pitch::new(step, 4), Duration::Eighth))
        .collect();
    notes[1]
        .articulations
        .push(crate::model::notation::Articulation::Fermata);
    notes.push(Note::rest(Duration::Half));
    score.parts[0].staves[0].measures[0].voices[0] = notes;
    let options = PlaybackOptions {
        swing: Some(2.0 / 3.0),
        fermata_multiplier: 2.0,
        ..Default::default()
    };
    let times: Vec<f64> = to_playback_events(&score, &options)
        .iter()
        .map(|event| event.time_beats)
        .collect();
    // The swung pair is 2/3 + 1/3 of a beat; the fermata doubles the short 1/3 beat.
    let expected = [0.0, 2.0 / 3.0, 4.0 / 3.0, 4.0 / 3.0 + 2.0 / 3.0];
    assert_eq!(times.len(), expected.len(), "{times:?}");
    for (time, expected) in times.iter().zip(expected) {
        assert!((time - expected).abs() < 1e-9, "{times:?}");
    }
}

#[test]
fn metronome_fields_left_out_take_their_documented_defaults() {
    let config: MetronomeConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(config, MetronomeConfig::default());
    let options: PlaybackOptions = serde_json::from_str("{}").unwrap();
    assert_eq!(options, PlaybackOptions::default());
}

#[test]
fn fermata_default_multiplier_is_1_5() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations
        .push(crate::model::notation::Articulation::Fermata);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let events = to_playback_events(&score, &PlaybackOptions::default());
    assert_eq!(events.len(), 1);
    assert!((events[0].duration_beats - 1.5).abs() < 1e-9);
}

#[test]
fn fermata_hold_is_an_explicit_post_note_request_separate_from_extension() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations
        .push(crate::model::notation::Articulation::Fermata);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let options = PlaybackOptions {
        fermata_multiplier: 2.0,
        fermata_hold_beats: 0.75,
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    assert!((events[0].duration_beats - 2.0).abs() < 1e-9);
    assert!((events[0].post_note_pause_beats - 0.75).abs() < 1e-9);
}

#[test]
fn invalid_fermata_hold_is_safely_ignored() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.articulations
        .push(crate::model::notation::Articulation::Fermata);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let options = PlaybackOptions {
        fermata_hold_beats: f64::NAN,
        ..Default::default()
    };
    assert_eq!(
        to_playback_events(&score, &options)[0].post_note_pause_beats,
        0.0
    );
}

#[test]
fn non_fermata_note_unaffected_by_fermata_multiplier() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let options = PlaybackOptions {
        fermata_multiplier: 3.0,
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    assert!((events[0].duration_beats - 1.0).abs() < 1e-9);
}

// ── swing ─────────────────────────────────────────────────────────────────

#[test]
fn swing_triplet_first_eighth_is_long() {
    // Two eighth notes in one measure; swing=0.67 → first=0.67, second=0.33
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::D, 4), Duration::Eighth),
    ];
    let options = PlaybackOptions {
        swing: Some(0.67),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    // events are sorted by time_beats; C comes first (time_beats=0), D second
    let e_c = events.iter().find(|e| e.pitch_midi == 60).unwrap();
    let e_d = events.iter().find(|e| e.pitch_midi == 62).unwrap();
    assert!(
        (e_c.duration_beats - 0.67).abs() < 1e-9,
        "first eighth should be 0.67"
    );
    assert!(
        (e_d.duration_beats - 0.33).abs() < 1e-9,
        "second eighth should be 0.33"
    );
    // D starts at 0.67, not 0.5
    assert!(
        (e_d.time_beats - 0.67).abs() < 1e-9,
        "second note start should be at 0.67"
    );
}

#[test]
fn swing_does_not_stretch_an_unpaired_eighth() {
    let mut score = Score::new("unpaired", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    let events = to_playback_events(
        &score,
        &PlaybackOptions {
            swing: Some(2.0 / 3.0),
            ..Default::default()
        },
    );
    assert!((events[0].duration_beats - 0.5).abs() < 1e-9);
    assert!((events[1].time_beats - 0.5).abs() < 1e-9);
}

#[test]
fn cue_note_does_not_sound_or_pair_with_a_written_eighth() {
    let mut score = Score::new("cue", 120, 4, 4, 0, 1);
    let mut cue = Note::new(Pitch::new(Step::D, 4), Duration::Eighth);
    cue.is_cue = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Eighth),
        cue,
        Note::new(Pitch::new(Step::E, 4), Duration::Eighth),
    ];
    let events = to_playback_events(
        &score,
        &PlaybackOptions {
            swing: Some(2.0 / 3.0),
            ..Default::default()
        },
    );
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].pitch_midi, 60);
    assert_eq!(events[0].duration_beats, 0.5);
    assert_eq!(events[1].pitch_midi, 64);
    assert_eq!(events[1].time_beats, 0.5);
}

#[test]
fn swing_requires_metric_alignment_and_a_matching_next_note() {
    let mut score = Score::new("metric boundary", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::E, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::F, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::G, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::A, 4), Duration::Eighth),
    ];
    let events = to_playback_events(
        &score,
        &PlaybackOptions {
            swing: Some(2.0 / 3.0),
            ..Default::default()
        },
    );
    assert!((events[0].time_beats).abs() < 1e-9);
    assert!((events[0].duration_beats - 0.5).abs() < 1e-9);
    assert!((events[2].time_beats - 1.5).abs() < 1e-9);
    assert!((events[2].duration_beats - 0.5).abs() < 1e-9);
    assert!((events[3].time_beats - 2.0).abs() < 1e-9);
    assert!((events[3].duration_beats - 2.0 / 3.0).abs() < 1e-9);
    assert!((events[4].time_beats - 8.0 / 3.0).abs() < 1e-9);
    assert!((events[4].duration_beats - 1.0 / 3.0).abs() < 1e-9);
    assert!((events[5].time_beats - 3.0).abs() < 1e-9);
    assert!((events[5].duration_beats - 0.5).abs() < 1e-9);
}

#[test]
fn swing_keeps_the_offbeat_delay_after_an_eighth_rest() {
    let mut score = Score::new("rest swing", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::rest(Duration::Eighth),
        Note::new(Pitch::new(Step::C, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    let events = to_playback_events(
        &score,
        &PlaybackOptions {
            swing: Some(2.0 / 3.0),
            ..Default::default()
        },
    );
    assert!((events[0].time_beats - 2.0 / 3.0).abs() < 1e-9);
    assert!((events[0].duration_beats - 1.0 / 3.0).abs() < 1e-9);
    assert!((events[1].time_beats - 1.0).abs() < 1e-9);
}

#[test]
fn invalid_swing_ratios_keep_straight_finite_timing() {
    let mut score = Score::new("invalid swing", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::D, 4), Duration::Eighth),
    ];
    for ratio in [f64::NAN, f64::INFINITY, -1.0, 0.5, 1.0] {
        let events = to_playback_events(
            &score,
            &PlaybackOptions {
                swing: Some(ratio),
                ..Default::default()
            },
        );
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].duration_beats, 0.5);
        assert_eq!(events[1].time_beats, 0.5);
        assert_eq!(events[1].duration_beats, 0.5);
        assert!(events.iter().all(|event| event.time_secs.is_finite()));
    }
}

#[test]
fn pickup_swing_uses_metric_position_in_the_full_bar() {
    let mut score = Score::new("pickup swing", 120, 4, 4, 0, 1);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.actual_length = Some(crate::MeasureLength {
        numerator: 3,
        denominator: 8,
    });
    measure.voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::D, 4), Duration::Eighth),
        Note::new(Pitch::new(Step::E, 4), Duration::Eighth),
    ];
    let events = to_playback_events(
        &score,
        &PlaybackOptions {
            swing: Some(2.0 / 3.0),
            ..Default::default()
        },
    );
    assert_eq!(events[0].duration_beats, 0.5);
    assert!((events[1].time_beats - 0.5).abs() < 1e-9);
    assert!((events[1].duration_beats - 2.0 / 3.0).abs() < 1e-9);
    assert!((events[2].time_beats - 7.0 / 6.0).abs() < 1e-9);
    assert!((events[2].duration_beats - 1.0 / 3.0).abs() < 1e-9);
}

#[test]
fn swing_non_eighth_not_affected() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let options = PlaybackOptions {
        swing: Some(0.67),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    assert!(
        (events[0].duration_beats - 1.0).abs() < 1e-9,
        "quarter note unaffected"
    );
}

#[test]
fn swing_none_is_straight() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Eighth)];
    let options = PlaybackOptions {
        swing: None,
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    assert!(
        (events[0].duration_beats - 0.5).abs() < 1e-9,
        "no swing = straight eighth"
    );
}

#[test]
fn channel_matches_part_midi_channel() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].midi_channel = 3;
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events[0].channel, 3);
}

#[test]
fn swing_unit_default_is_eighth() {
    assert_eq!(PlaybackOptions::default().swing_unit, Duration::Eighth);
}

#[test]
fn swing_unit_sixteenth() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Sixteenth),
        Note::new(Pitch::new(Step::D, 4), Duration::Sixteenth),
    ];
    let options = PlaybackOptions {
        swing: Some(0.67),
        swing_unit: Duration::Sixteenth,
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    let e_c = events.iter().find(|e| e.pitch_midi == 60).unwrap();
    let e_d = events.iter().find(|e| e.pitch_midi == 62).unwrap();
    assert!(
        (e_c.duration_beats - 0.335).abs() < 1e-9,
        "first 16th should be 0.335"
    );
    assert!(
        (e_d.duration_beats - 0.165).abs() < 1e-9,
        "second 16th should be 0.165"
    );
}

#[test]
fn swing_resets_per_measure() {
    // 2 measures each with 2 eighth notes; each measure's first eighth should be "long"
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    let pair = || {
        vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Eighth),
            Note::new(Pitch::new(Step::D, 4), Duration::Eighth),
        ]
    };
    score.parts[0].staves[0].measures[0].voices[0] = pair();
    score.parts[0].staves[0].measures[1].voices[0] = pair();
    let options = PlaybackOptions {
        swing: Some(0.67),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    // Four events sorted by time: m0-C, m0-D, m1-C, m1-D
    let durations: Vec<f64> = events.iter().map(|e| e.duration_beats).collect();
    // m0 first (long)
    assert!((durations[0] - 0.67).abs() < 1e-9, "m0 first note long");
    // m0 second (short)
    assert!((durations[1] - 0.33).abs() < 1e-9, "m0 second note short");
    // m1 first (long again — reset)
    assert!(
        (durations[2] - 0.67).abs() < 1e-9,
        "m1 first note long (reset)"
    );
    // m1 second (short)
    assert!((durations[3] - 0.33).abs() < 1e-9, "m1 second note short");
}

#[test]
fn multi_voice_events_preserve_source_voice_addresses() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    score.parts[0].staves[0].measures[0].voices[1] =
        vec![Note::new(Pitch::new(Step::E, 4), Duration::Quarter)];

    let events = to_playback_events(&score, &PlaybackOptions::default());
    let addresses: Vec<&str> = events
        .iter()
        .filter_map(|event| event.address.as_deref())
        .collect();
    assert!(addresses.contains(&"0:0:0:0:0"));
    assert!(addresses.contains(&"0:0:0:1:0"));
}

#[test]
fn playback_exposes_original_musicxml_voice_number_alongside_slot_address() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[1] = vec![Note::new(Pitch::new(Step::E, 4), Duration::Quarter)];
    measure.source_voice_numbers[1] = Some(5);

    let events = to_playback_events(&score, &PlaybackOptions::default());
    let event = events
        .iter()
        .find(|event| event.address.as_deref() == Some("0:0:0:1:0"))
        .expect("event from slot 1");
    assert_eq!(event.source.as_ref().map(|source| source.voice), Some(1));
    assert_eq!(event.source_voice_number, Some(5));
}

// ── compute_playback_position ─────────────────────────────────────────────

#[test]
fn playback_position_at_zero_is_measure_0_beat_0() {
    let score = Score::new("T", 120, 4, 4, 0, 4);
    let pos = compute_playback_position(&score, &PlaybackOptions::default(), 0.0).unwrap();
    assert_eq!(pos.measure_index, 0);
    assert!(pos.beat.abs() < 1e-9);
}

#[test]
fn playback_position_at_half_measure_is_beat_2() {
    // 4/4, 120 BPM → 1 measure = 2.0 s; 0.5 s = beat 1.0
    let score = Score::new("T", 120, 4, 4, 0, 4);
    let pos = compute_playback_position(&score, &PlaybackOptions::default(), 0.5).unwrap();
    assert_eq!(pos.measure_index, 0);
    assert!(
        (pos.beat - 1.0).abs() < 1e-9,
        "expected beat 1.0, got {}",
        pos.beat
    );
}

#[test]
fn playback_position_beyond_score_is_none() {
    // 4/4, 120 BPM, 1 measure = 2.0 s; 10.0 s is beyond
    let score = Score::new("T", 120, 4, 4, 0, 1);
    assert!(compute_playback_position(&score, &PlaybackOptions::default(), 10.0).is_none());
}

#[test]
fn playback_position_tempo_change_takes_effect() {
    // measure 0: 120 BPM (2.0 s), measure 1: 60 BPM (4.0 s)
    // At elapsed=2.5 s → inside measure 1, 0.5 s into it → beat 0.5
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[1].tempo = Some(60);
    let pos = compute_playback_position(&score, &PlaybackOptions::default(), 2.5).unwrap();
    assert_eq!(pos.measure_index, 1);
    assert!(
        (pos.beat - 0.5).abs() < 1e-9,
        "expected beat 0.5, got {}",
        pos.beat
    );
}

#[test]
fn playback_position_loop_region_starts_at_zero() {
    // loop_region=[1,2] → elapsed=0 should map to measure 1, beat 0
    let score = Score::new("T", 120, 4, 4, 0, 4);
    let options = PlaybackOptions {
        loop_region: Some((1, 2)),
        ..Default::default()
    };
    let pos = compute_playback_position(&score, &options, 0.0).unwrap();
    assert_eq!(pos.measure_index, 1);
    assert!(pos.beat.abs() < 1e-9);
}

// ── MetronomeConfig ───────────────────────────────────────────────────────

#[test]
fn metronome_injects_beat_events() {
    // 4/4, 1 measure → should inject 4 metronome events
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let options = PlaybackOptions {
        metronome: Some(MetronomeConfig::default()),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    let metro_events: Vec<_> = events.iter().filter(|e| e.is_metronome).collect();
    assert_eq!(metro_events.len(), 4, "expected 4 metronome clicks in 4/4");
}

#[test]
fn metronome_accent_is_first_beat() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let metro = MetronomeConfig::default();
    let options = PlaybackOptions {
        metronome: Some(metro.clone()),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    let mut metro_events: Vec<_> = events.iter().filter(|e| e.is_metronome).collect();
    metro_events.sort_by(|a, b| a.time_beats.partial_cmp(&b.time_beats).unwrap());
    assert_eq!(metro_events[0].pitch_midi, metro.accent_pitch);
    assert_eq!(metro_events[0].velocity, metro.accent_velocity);
}

#[test]
fn metronome_regular_beat_pitch() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let metro = MetronomeConfig::default();
    let options = PlaybackOptions {
        metronome: Some(metro.clone()),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    let mut metro_events: Vec<_> = events.iter().filter(|e| e.is_metronome).collect();
    metro_events.sort_by(|a, b| a.time_beats.partial_cmp(&b.time_beats).unwrap());
    for ev in &metro_events[1..] {
        assert_eq!(ev.pitch_midi, metro.beat_pitch);
        assert_eq!(ev.velocity, metro.beat_velocity);
    }
}

#[test]
fn metronome_integrates_measure_tempo_ramp_and_carries_ending_tempo() {
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].tempo_ramp_to = Some(60);
    let options = PlaybackOptions {
        metronome: Some(MetronomeConfig::default()),
        ..Default::default()
    };

    let mut clicks: Vec<_> = to_playback_events(&score, &options)
        .into_iter()
        .filter(|event| event.is_metronome)
        .collect();
    clicks.sort_by(|left, right| left.time_beats.total_cmp(&right.time_beats));

    let expected_second_beat = tempo_ramp_seconds(120.0, Some(60.0), 4.0, 1.0);
    let expected_second_measure = tempo_ramp_seconds(120.0, Some(60.0), 4.0, 4.0);
    assert!((clicks[1].time_secs - expected_second_beat).abs() < 1e-9);
    assert!((clicks[4].time_secs - expected_second_measure).abs() < 1e-9);
    assert!((clicks[5].time_secs - (expected_second_measure + 1.0)).abs() < 1e-9);
}

#[test]
fn metronome_events_are_marked() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let options = PlaybackOptions {
        metronome: Some(MetronomeConfig::default()),
        ..Default::default()
    };
    let events = to_playback_events(&score, &options);
    assert!(events.iter().any(|e| e.is_metronome));
}

#[test]
fn metronome_none_produces_no_extra_events() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let events = to_playback_events(&score, &PlaybackOptions::default());
    assert!(events.iter().all(|e| !e.is_metronome));
}

#[test]
fn offline_render_manifest_uses_event_end_as_exact_frame_length() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0][0] =
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    let request = OfflineRenderRequest {
        format: OfflineRenderFormat::Flac,
        sample_rate_hz: 48_000,
        channels: 2,
        provider_identity: Some("test-provider@1".into()),
        ..Default::default()
    };

    let manifest = build_offline_render_manifest(&score, &PlaybackOptions::default(), &request)
        .expect("valid render manifest");
    assert_eq!(manifest.contract_version, OFFLINE_RENDER_CONTRACT_VERSION);
    assert!(manifest.validate().is_ok());
    assert_eq!(manifest.format, OfflineRenderFormat::Flac);
    assert_eq!(manifest.duration_frames, 24_000);
    assert_eq!(manifest.events.len(), 1);
    assert_eq!(manifest.frame_events.len(), 1);
    assert_eq!(manifest.frame_events[0].start_frame, 0);
    assert_eq!(manifest.frame_events[0].duration_frames, 24_000);
    assert_eq!(manifest.frame_events[0].end_frame, 24_000);
    assert_eq!(manifest.playback_options, PlaybackOptions::default());
    assert_eq!(
        manifest.provider_identity.as_deref(),
        Some("test-provider@1")
    );
}

#[test]
fn offline_render_manifest_rejects_out_of_range_audio_shape() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let request = OfflineRenderRequest {
        sample_rate_hz: 0,
        ..Default::default()
    };
    assert!(matches!(
        build_offline_render_manifest(&score, &PlaybackOptions::default(), &request),
        Err(crate::Error::InvalidOfflineRenderRequest)
    ));
}

#[test]
fn offline_render_manifest_selection_keeps_source_address_and_release_tail() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    let events = to_playback_events(&score, &PlaybackOptions::default());
    score.parts[0].midi_control_changes.push(MidiControlChange {
        tick: 480,
        channel: 0,
        controller: 7,
        value: 100,
    });
    let request = OfflineRenderRequest {
        sample_rate_hz: 8_000,
        release_tail_millis: 125,
        scope: OfflineRenderScope::Selection {
            addresses: vec![events[1].source.clone().expect("source address")],
        },
        ..Default::default()
    };
    let manifest = build_offline_render_manifest(&score, &PlaybackOptions::default(), &request)
        .expect("selection manifest");
    assert_eq!(manifest.events.len(), 1);
    assert_eq!(manifest.events[0].source, events[1].source);
    assert_eq!(manifest.frame_events[0].start_frame, 0);
    assert!(manifest.semantic_events.iter().any(|event| matches!(
        event.kind,
        OfflineRenderSemanticEventKind::Controller {
            channel: 0,
            controller: 7,
            value: 100
        }
    ) && event.frame == 0));
    assert_eq!(manifest.release_tail_frames, 1_000);
    assert_eq!(manifest.duration_frames, 5_000);
}

#[test]
fn offline_render_request_owned_options_override_legacy_argument() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0][0] =
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    let request_options = PlaybackOptions {
        bpm_override: Some(60),
        ..Default::default()
    };
    let manifest = build_offline_render_manifest(
        &score,
        &PlaybackOptions::default(),
        &OfflineRenderRequest {
            sample_rate_hz: 48_000,
            playback_options: Some(request_options.clone()),
            ..Default::default()
        },
    )
    .expect("request-owned playback options");
    assert_eq!(manifest.playback_options, request_options);
    assert_eq!(manifest.frame_events[0].duration_frames, 48_000);
}

#[test]
fn offline_manifest_projects_typed_midi_events_to_exact_frames() {
    let mut score = Score::new("MIDI semantics", 120, 4, 4, 0, 1);
    score.parts[0].midi_pitch_bends.push(MidiPitchBend {
        tick: 480,
        channel: 2,
        value: -512,
    });
    score.parts[0].midi_program_changes.push(MidiProgramChange {
        tick: 480,
        channel: 2,
        program: 41,
    });
    score.parts[0].midi_aftertouch.push(MidiAftertouch {
        tick: 480,
        channel: 2,
        key: Some(64),
        value: 88,
    });
    let manifest = build_offline_render_manifest(
        &score,
        &PlaybackOptions::default(),
        &OfflineRenderRequest {
            sample_rate_hz: 48_000,
            ..Default::default()
        },
    )
    .expect("manifest builds");
    for kind in [
        OfflineRenderSemanticEventKind::PitchBend {
            channel: 2,
            value: -512,
        },
        OfflineRenderSemanticEventKind::ProgramChange {
            channel: 2,
            program: 41,
        },
        OfflineRenderSemanticEventKind::Aftertouch {
            channel: 2,
            key: Some(64),
            value: 88,
        },
    ] {
        assert!(manifest.semantic_events.iter().any(|event| {
            event.kind == kind
                && event.frame == 24_000
                && event
                    .measure
                    .as_ref()
                    .is_some_and(|address| address.part == 0 && address.measure == 0)
        }));
    }
}

#[test]
fn offline_manifest_frames_cover_repeat_ramp_fermata_pedal_bend_and_instrument_change() {
    let mut score = Score::new("fixture", 120, 4, 4, 0, 2);
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    first.pedal_start = true;
    first.articulations = vec![Articulation::Fermata, Articulation::BreathMark];
    first.guitar_bend_curve = vec![GuitarBendPoint {
        position_per_mille: 500,
        alter_cents: 100,
    }];
    score.parts[0].staves[0].measures[0].voices[0] = vec![first];
    score.parts[0].staves[0].measures[0].barline_left =
        super::super::notation::Barline::RepeatStart;
    score.parts[0].staves[0].measures[0].tempo_ramp_to = Some(60);
    score.parts[0].staves[0].measures[0].navigation = Some("Segno".to_string());
    score.parts[0].midi_control_changes.push(MidiControlChange {
        tick: 480,
        channel: 0,
        controller: 11,
        value: 96,
    });

    let mut second = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    second.pedal_end = true;
    score.parts[0].staves[0].measures[1].voices[0] = vec![second];
    score.parts[0].staves[0].measures[1].barline_right = super::super::notation::Barline::RepeatEnd;
    let mut flute = crate::InstrumentDefinition::new("flute", "Flute");
    flute.midi_channel = 2;
    flute.midi_program = 73;
    score.parts[0].staves[0].measures[1].instrument_change = Some(flute);

    let request = OfflineRenderRequest {
        sample_rate_hz: 48_000,
        playback_options: Some(PlaybackOptions {
            fermata_multiplier: 1.5,
            fermata_hold_beats: 0.25,
            ..Default::default()
        }),
        ..Default::default()
    };
    let manifest = build_offline_render_manifest(&score, &PlaybackOptions::default(), &request)
        .expect("fixture manifest");
    assert_eq!(manifest.frame_events.len(), 4);
    let measures: Vec<usize> = manifest
        .frame_events
        .iter()
        .map(|event| event.event.source.as_ref().unwrap().measure)
        .collect();
    assert_eq!(measures, vec![0, 1, 0, 1]);
    assert!(manifest.frame_events[0].event.pedal);
    assert_eq!(manifest.frame_events[0].event.post_note_pause_beats, 0.25);
    assert_eq!(manifest.frame_events[0].event.pitch_bend_curve.len(), 1);
    assert_eq!(
        manifest.frame_events[1].event.instrument_id.as_deref(),
        Some("flute")
    );
    assert_eq!(manifest.frame_events[3].event.program, 73);
    assert!(manifest.semantic_events.iter().any(|event| {
        matches!(
            &event.kind,
            OfflineRenderSemanticEventKind::InstrumentChange {
                instrument_id,
                channel: 2,
                program: 73,
                transpose_semitones: 0,
            } if instrument_id == "flute"
        ) && event
            .measure
            .as_ref()
            .is_some_and(|address| address.measure == 1)
            && event.frame == manifest.frame_events[1].start_frame
    }));
    assert!(manifest.semantic_events.iter().any(|event| matches!(
        event.kind,
        OfflineRenderSemanticEventKind::Pedal { down: true }
    ) && event.frame
        == manifest.frame_events[0].start_frame));
    assert!(manifest.semantic_events.iter().any(|event| matches!(
        event.kind,
        OfflineRenderSemanticEventKind::Pedal { down: false }
    ) && event.frame
        == manifest.frame_events[1].start_frame));
    assert!(manifest.semantic_events.iter().any(|event| matches!(
        event.kind,
        OfflineRenderSemanticEventKind::Articulation {
            articulation: Articulation::Fermata
        }
    )));
    assert!(manifest.semantic_events.iter().any(|event| matches!(
        event.kind,
        OfflineRenderSemanticEventKind::GuitarBend { .. }
    )));
    let tempo_events = manifest
        .semantic_events
        .iter()
        .filter(|event| matches!(event.kind, OfflineRenderSemanticEventKind::Tempo { .. }))
        .count();
    let navigation_events = manifest
        .semantic_events
        .iter()
        .filter(|event| {
            matches!(
                event.kind,
                OfflineRenderSemanticEventKind::Navigation { .. }
            )
        })
        .count();
    let control_frames: Vec<u64> = manifest
        .semantic_events
        .iter()
        .filter_map(|event| {
            matches!(
                event.kind,
                OfflineRenderSemanticEventKind::Controller {
                    channel: 0,
                    controller: 11,
                    value: 96
                }
            )
            .then_some(event.frame)
        })
        .collect();
    assert_eq!(tempo_events, 2);
    assert_eq!(navigation_events, 2);
    assert_eq!(control_frames.len(), 2);
    let ramp_duration = tempo_ramp_seconds(120.0, Some(60.0), 4.0, 4.0);
    // The first fermata holds for half a beat at the ramp's beat-one tempo.
    // On the repeat the ramp starts at 60 BPM, so the second hold is 0.5 s.
    let first_hold = 0.5 * 60.0 / 105.0;
    let second_hold = 0.5;
    assert_eq!(
        control_frames[0],
        ((tempo_ramp_seconds(120.0, Some(60.0), 4.0, 1.0) + first_hold) * 48_000.0).round() as u64
    );
    assert_eq!(
        control_frames[1],
        ((ramp_duration + 5.0 + first_hold + second_hold) * 48_000.0).round() as u64
    );

    let expected_starts = [
        0.0,
        ramp_duration + first_hold,
        ramp_duration + first_hold + 4.0,
        ramp_duration + first_hold + 8.0 + second_hold,
    ];
    for (frame_event, expected_secs) in manifest.frame_events.iter().zip(expected_starts) {
        assert_eq!(
            frame_event.start_frame,
            (expected_secs * 48_000.0).round() as u64
        );
    }
}

#[test]
fn offline_render_manifest_reports_unresolved_selection_address() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let request = OfflineRenderRequest {
        scope: OfflineRenderScope::Selection {
            addresses: vec![NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 99,
            }],
        },
        ..Default::default()
    };
    let manifest = build_offline_render_manifest(&score, &PlaybackOptions::default(), &request)
        .expect("empty selection is representable");
    assert_eq!(manifest.events.len(), 0);
    assert_eq!(
        manifest.diagnostics,
        vec![
            OfflineRenderDiagnostic {
                kind: OfflineRenderDiagnosticKind::UnresolvedSelectionAddress,
                source: Some(NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 99,
                }),
            },
            OfflineRenderDiagnostic {
                kind: OfflineRenderDiagnosticKind::EmptySelection,
                source: None,
            },
        ]
    );
}

#[test]
fn offline_render_manifest_v1_json_migrates_with_v2_defaults() {
    let legacy = serde_json::json!({
        "contract_version": 1,
        "playback_contract_version": 2,
        "format": "Wav",
        "sample_rate_hz": 48_000,
        "channels": 2,
        "duration_frames": 0,
        "events": []
    });
    let manifest: OfflineRenderManifest =
        serde_json::from_value(legacy).expect("v1 manifest remains readable");
    assert_eq!(manifest.contract_version, 1);
    assert_eq!(manifest.scope, OfflineRenderScope::FullScore);
    assert_eq!(manifest.release_tail_frames, 0);
    assert_eq!(manifest.playback_options, PlaybackOptions::default());
    assert!(manifest.frame_events.is_empty());
    assert!(manifest.diagnostics.is_empty());
    assert!(manifest.validate().is_ok());
}

#[test]
fn offline_render_manifest_validation_rejects_tampered_frame_and_tail_boundaries() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let manifest = build_offline_render_manifest(
        &score,
        &PlaybackOptions::default(),
        &OfflineRenderRequest {
            sample_rate_hz: 48_000,
            release_tail_millis: 100,
            ..Default::default()
        },
    )
    .expect("manifest builds");
    assert!(manifest.validate().is_ok());

    let mut invalid_tail = manifest.clone();
    invalid_tail.duration_frames = invalid_tail.duration_frames.saturating_sub(1);
    assert!(matches!(
        invalid_tail.validate(),
        Err(crate::Error::InvalidOfflineRenderRequest)
    ));

    let mut invalid_frame = manifest;
    invalid_frame.frame_events[0].end_frame =
        invalid_frame.frame_events[0].end_frame.saturating_add(1);
    assert!(matches!(
        invalid_frame.validate(),
        Err(crate::Error::InvalidOfflineRenderRequest)
    ));
}

#[test]
fn routing_manifest_prefers_instrument_bus_and_isolates_metronome() {
    let mut score = Score::new("routing", 120, 4, 4, 0, 1);
    let mut instrument = crate::InstrumentDefinition::new("flute", "Flute");
    instrument.midi_channel = 2;
    instrument.midi_program = 73;
    score.parts[0].instrument = Some(instrument);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let options = PlaybackOptions {
        metronome: Some(MetronomeConfig::default()),
        ..Default::default()
    };
    let mut config = PlaybackRoutingConfig {
        provider_identity: Some("sf2-host@1".into()),
        ..Default::default()
    };
    config.part_buses.insert(0, "parts".into());
    config
        .instrument_buses
        .insert("flute".into(), "winds".into());
    config.aux_sends.push(PlaybackAuxSend {
        source_bus: "winds".into(),
        destination_bus: "reverb".into(),
        gain_db: -12.0,
    });
    config.effect_routes.push(PlaybackEffectRoute {
        bus_id: "reverb".into(),
        effect_id: "convolution".into(),
        enabled: true,
    });

    let manifest =
        build_playback_routing_manifest(&score, &options, &config).expect("valid routing manifest");
    assert_eq!(manifest.contract_version, PLAYBACK_ROUTING_CONTRACT_VERSION);
    assert_eq!(manifest.provider_identity.as_deref(), Some("sf2-host@1"));
    assert!(manifest.routes.iter().any(|route| {
        route.instrument_id.as_deref() == Some("flute") && route.bus_id == "winds"
    }));
    assert!(
        manifest
            .routes
            .iter()
            .any(|route| route.is_metronome && route.bus_id == "metronome")
    );
    assert_eq!(manifest.aux_sends.len(), 1);
    assert_eq!(manifest.effect_routes.len(), 1);
}

#[test]
fn routing_manifest_rejects_unsafe_bus_and_non_finite_send_gain() {
    let score = Score::new("routing", 120, 4, 4, 0, 1);
    let config = PlaybackRoutingConfig {
        master_bus: "not a bus".into(),
        ..Default::default()
    };
    assert!(matches!(
        build_playback_routing_manifest(&score, &PlaybackOptions::default(), &config),
        Err(crate::Error::InvalidPlaybackRouting)
    ));

    let mut config = PlaybackRoutingConfig::default();
    config.aux_sends.push(PlaybackAuxSend {
        source_bus: "part".into(),
        destination_bus: "master".into(),
        gain_db: f64::NAN,
    });
    assert!(matches!(
        build_playback_routing_manifest(&score, &PlaybackOptions::default(), &config),
        Err(crate::Error::InvalidPlaybackRouting)
    ));
}

#[test]
fn timing_corpus_reports_score_schedule_results_without_audio_claims() {
    let mut score = Score::new("corpus", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let expected_events = to_playback_events(&score, &PlaybackOptions::default());
    let report = evaluate_playback_timing_corpus(&[PlaybackTimingCase {
        id: "quarter-note".into(),
        score,
        options: PlaybackOptions::default(),
        expected_events,
        tolerance: PlaybackTimingTolerance::default(),
    }])
    .expect("valid timing corpus");
    assert_eq!(
        report.contract_version,
        PLAYBACK_TIMING_CORPUS_CONTRACT_VERSION
    );
    assert_eq!(report.total_cases, 1);
    assert_eq!(report.passed_cases, 1);
    assert!(report.cases[0].report.within_tolerance);
}

#[test]
fn timing_corpus_rejects_empty_or_duplicate_case_ids() {
    assert!(matches!(
        evaluate_playback_timing_corpus(&[]),
        Err(crate::Error::InvalidPlaybackTimingCorpus)
    ));
    let score = Score::new("corpus", 120, 4, 4, 0, 1);
    let case = PlaybackTimingCase {
        id: "duplicate".into(),
        expected_events: to_playback_events(&score, &PlaybackOptions::default()),
        score,
        options: PlaybackOptions::default(),
        tolerance: PlaybackTimingTolerance::default(),
    };
    assert!(matches!(
        evaluate_playback_timing_corpus(&[case.clone(), case]),
        Err(crate::Error::InvalidPlaybackTimingCorpus)
    ));
}

fn comparison_event(time_secs: f64, duration_secs: f64) -> PlaybackEvent {
    PlaybackEvent {
        address: Some("0:0:0:0:0".into()),
        source: Some(NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        }),
        source_voice_number: None,
        time_beats: 0.0,
        time_secs,
        pitch_midi: 60,
        pitch_midi_cents: 6000,
        pitch_bend_curve: Vec::new(),
        post_note_pause_beats: 0.0,
        articulations: Vec::new(),
        chord_symbol: None,
        guitar_technique: None,
        velocity: 64,
        duration_beats: 1.0,
        duration_secs,
        pedal: false,
        part_index: 0,
        channel: 0,
        program: 0,
        instrument_id: None,
        is_metronome: false,
    }
}

#[test]
fn legacy_playback_event_json_defaults_bend_curve() {
    let event: PlaybackEvent = serde_json::from_str(
            r#"{"address":null,"source":null,"source_voice_number":null,"time_beats":0.0,"time_secs":0.0,"pitch_midi":60,"pitch_midi_cents":6000,"velocity":64,"duration_beats":1.0,"duration_secs":0.5,"pedal":false,"part_index":0,"channel":0,"is_metronome":false}"#,
        )
        .expect("legacy playback event remains readable");
    assert!(event.pitch_bend_curve.is_empty());
    assert_eq!(event.guitar_technique, None);
}

#[test]
fn tempo_ramp_uses_integrated_event_timing_and_carries_target_forward() {
    let mut score = Score::new("ramp", 120, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![
            crate::Note::new(crate::Pitch::new(crate::Step::C, 4), crate::Duration::Half),
            crate::Note::new(crate::Pitch::new(crate::Step::D, 4), crate::Duration::Half),
        ];
    }
    score.parts[0].staves[0].measures[0].tempo_ramp_to = Some(60);
    let events = to_playback_events(&score, &PlaybackOptions::default());
    assert_eq!(events.len(), 4);
    let expected_measure_secs = 4.0 * 60.0 / (60.0 - 120.0) * (60.0f64 / 120.0).ln();
    assert!((events[2].time_secs - expected_measure_secs).abs() < 1e-9);
    assert!((events[0].duration_secs - 1.1507282898).abs() < 1e-6);
    assert!((events[2].duration_secs - 2.0).abs() < 1e-9);
}

#[test]
fn breath_and_caesura_expose_deterministic_post_note_pause() {
    let mut score = Score::new("pause", 120, 4, 4, 0, 1);
    let mut breath = crate::Note::new(
        crate::Pitch::new(crate::Step::C, 4),
        crate::Duration::Quarter,
    );
    breath.articulations.push(Articulation::BreathMark);
    let mut caesura = crate::Note::new(
        crate::Pitch::new(crate::Step::D, 4),
        crate::Duration::Quarter,
    );
    caesura
        .articulations
        .extend([Articulation::BreathMark, Articulation::Caesura]);
    score.parts[0].staves[0].measures[0].voices[0] = vec![breath, caesura];

    let events = to_playback_events(&score, &PlaybackOptions::default());
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].post_note_pause_beats, 0.25);
    assert_eq!(events[1].post_note_pause_beats, 0.5);
    assert_eq!(
        events[1].articulations,
        vec![Articulation::BreathMark, Articulation::Caesura]
    );
}

#[test]
fn measure_instrument_change_resolves_on_playback_events() {
    let mut score = Score::new("instrument", 120, 4, 4, 0, 2);
    let mut base = crate::InstrumentDefinition::new("piano", "Piano");
    base.midi_channel = 1;
    base.midi_program = 0;
    score.parts[0].instrument = Some(base);
    let mut change = crate::InstrumentDefinition::new("flute", "Flute");
    change.midi_channel = 2;
    change.midi_program = 73;
    change.transpose_semitones = -2;
    score.parts[0].staves[0].measures[1].instrument_change = Some(change);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![crate::Note::new(
            crate::Pitch::new(crate::Step::C, 4),
            crate::Duration::Whole,
        )];
    }

    let events = to_playback_events(&score, &PlaybackOptions::default());
    assert_eq!(events.len(), 2);
    assert_eq!(
        (
            events[0].channel,
            events[0].program,
            events[0].instrument_id.as_deref()
        ),
        (1, 0, Some("piano"))
    );
    assert_eq!(
        (
            events[1].channel,
            events[1].program,
            events[1].instrument_id.as_deref()
        ),
        (2, 73, Some("flute"))
    );
    assert_eq!(events[0].pitch_midi, 60);
    assert_eq!(events[1].pitch_midi, 58);
}

#[test]
fn authored_midi_program_change_selects_the_next_note_at_its_source_tick() {
    let mut score = Score::new("program", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::E, 4), Duration::Quarter),
    ];
    score.parts[0].midi_program_changes = vec![
        MidiProgramChange {
            tick: 480,
            channel: 1,
            program: 73,
        },
        MidiProgramChange {
            tick: 480,
            channel: 0,
            program: 40,
        },
    ];
    let events = to_playback_events(&score, &PlaybackOptions::default());
    assert_eq!(events.len(), 2);
    assert_eq!((events[0].program, events[1].program), (0, 40));
    assert_eq!((events[0].time_secs, events[1].time_secs), (0.0, 0.5));
}

#[test]
fn generic_playback_event_preserves_authored_guitar_technique() {
    let mut score = Score::new("technique", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
    note.guitar_technique = Some(GuitarTechnique::HammerOn);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];

    let event = to_playback_events(&score, &PlaybackOptions::default())
        .into_iter()
        .next()
        .expect("one note event");
    assert_eq!(event.guitar_technique, Some(GuitarTechnique::HammerOn));
}

#[test]
fn playback_timing_comparison_reports_tolerance_and_identity() {
    let expected = [comparison_event(1.0, 0.5)];
    let actual = [comparison_event(1.004, 0.503)];
    let report = compare_playback_timing(
        &expected,
        &actual,
        &PlaybackTimingTolerance {
            start_secs: 0.005,
            duration_secs: 0.005,
        },
    )
    .expect("comparison");
    assert!(report.within_tolerance);
    assert_eq!(report.matched_events, 1);
    assert_eq!(
        report.contract_version,
        PLAYBACK_COMPARISON_CONTRACT_VERSION
    );

    let mut typed_only = comparison_event(1.004, 0.503);
    typed_only.address = None;
    let report = compare_playback_timing(
        &expected,
        &[typed_only],
        &PlaybackTimingTolerance::default(),
    )
    .expect("typed source comparison");
    assert_eq!(report.matched_events, 1);

    let actual = [comparison_event(1.02, 0.6)];
    let report = compare_playback_timing(&expected, &actual, &PlaybackTimingTolerance::default())
        .expect("comparison");
    assert!(!report.within_tolerance);
    assert!(
        report
            .mismatches
            .iter()
            .any(|m| matches!(m, PlaybackTimingMismatch::StartTime { index: 0, .. }))
    );
    assert!(
        report
            .mismatches
            .iter()
            .any(|m| matches!(m, PlaybackTimingMismatch::Duration { index: 0, .. }))
    );
}

#[test]
fn playback_timing_comparison_rejects_instrument_route_mismatch() {
    let expected = comparison_event(0.0, 0.5);
    let mut actual = expected.clone();
    actual.program = 73;
    assert!(
        compare_playback_timing(&[expected], &[actual], &PlaybackTimingTolerance::default(),)
            .expect("comparison")
            .mismatches
            .iter()
            .any(|mismatch| matches!(mismatch, PlaybackTimingMismatch::EventIdentity { index: 0 }))
    );
}

#[test]
fn playback_timing_comparison_rejects_invalid_tolerance() {
    let error = compare_playback_timing(
        &[],
        &[],
        &PlaybackTimingTolerance {
            start_secs: -0.1,
            duration_secs: 0.0,
        },
    );
    assert!(matches!(
        error,
        Err(crate::Error::InvalidPlaybackComparison)
    ));
}

#[test]
fn tablature_performance_projection_keeps_position_and_reports_pitch_error() {
    let mut score = Score::new("Tab", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(super::super::notation::TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    });
    let notes = &mut score.parts[0].staves[0].measures[0].voices[0];
    *notes = vec![crate::Note::new(
        crate::Pitch::new(crate::Step::C, 4),
        crate::Duration::Quarter,
    )];
    notes[0].tab_position = Some(super::super::notation::TabPosition {
        string: 1,
        fret: 20,
    });
    notes[0].guitar_technique = Some(super::super::notation::GuitarTechnique::Bend);
    notes[0].guitar_bend_alter_cents = Some(150);
    notes[0].guitar_bend_curve = vec![
        super::super::score::GuitarBendPoint {
            position_per_mille: 0,
            alter_cents: 0,
        },
        super::super::score::GuitarBendPoint {
            position_per_mille: 500,
            alter_cents: 150,
        },
        super::super::score::GuitarBendPoint {
            position_per_mille: 1_000,
            alter_cents: 0,
        },
    ];
    let report = project_tablature_performance(&score, &PlaybackOptions::default())
        .expect("tablature projection");
    assert_eq!(report.events.len(), 1);
    assert_eq!(report.events[0].string, 1);
    assert_eq!(report.events[0].fret, 20);
    assert_eq!(
        report.events[0].technique,
        Some(super::super::notation::GuitarTechnique::Bend)
    );
    assert_eq!(report.events[0].bend_alter_cents, Some(150));
    assert_eq!(report.events[0].bend_curve.len(), 3);
    assert_eq!(report.events[0].bend_curve[1].position_per_mille, 500);
    assert_eq!(report.events[0].bend_curve[1].alter_cents, 150);
    assert_eq!(
        report.events[0].playback.pitch_bend_curve,
        report.events[0].bend_curve
    );
    assert!(report.diagnostics.is_empty());

    score.parts[0].staves[0].measures[0].voices[0][0].tab_position =
        Some(super::super::notation::TabPosition {
            string: 1,
            fret: 19,
        });
    let report = project_tablature_performance(&score, &PlaybackOptions::default())
        .expect("tablature projection");
    assert_eq!(report.events[0].pitch_error_cents, 100);
    assert!(matches!(
        report.diagnostics[0],
        TablaturePerformanceDiagnostic::PitchMismatch {
            error_cents: 100,
            ..
        }
    ));
}

#[test]
fn tablature_performance_projection_does_not_invent_missing_positions() {
    let mut score = Score::new("Tab", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(super::super::notation::TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    });
    score.parts[0].staves[0].measures[0].voices[0].push(crate::Note::new(
        crate::Pitch::new(crate::Step::C, 4),
        crate::Duration::Quarter,
    ));
    let report = project_tablature_performance(&score, &PlaybackOptions::default())
        .expect("tablature projection");
    assert!(report.events.is_empty());
    assert!(matches!(
        report.diagnostics[0],
        TablaturePerformanceDiagnostic::MissingPosition { .. }
    ));
}

#[test]
fn tablature_performance_reports_strings_off_the_staff_or_without_a_tuning() {
    for (string, tuning, expected) in [
        (7, vec![40, 45, 50, 55, 59, 64], "StringOutOfRange"),
        (0, vec![40, 45, 50, 55, 59, 64], "StringOutOfRange"),
        (5, vec![64, 59, 55, 50], "TuningUnavailable"),
    ] {
        let mut score = Score::new("Tab", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].tablature = Some(super::super::notation::TablatureConfig {
            lines: 6,
            tuning_midi: tuning,
            capo: 0,
        });
        let mut note = crate::Note::new(
            crate::Pitch::new(crate::Step::C, 4),
            crate::Duration::Quarter,
        );
        note.tab_position = Some(super::super::notation::TabPosition { string, fret: 1 });
        score.parts[0].staves[0].measures[0].voices[0].push(note);
        let report = project_tablature_performance(&score, &PlaybackOptions::default())
            .expect("tablature projection");
        assert!(report.events.is_empty(), "string {string}");
        let diagnostic = format!("{:?}", report.diagnostics[0]);
        assert!(
            diagnostic.starts_with(expected),
            "string {string}: {diagnostic}"
        );
        assert!(
            diagnostic.contains(&format!("string: {string}")),
            "{diagnostic}"
        );
    }
}

#[test]
fn tablature_performance_event_accepts_legacy_json_without_technique() {
    let mut score = Score::new("Tab", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(super::super::notation::TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    });
    let mut note = crate::Note::new(
        crate::Pitch::new(crate::Step::C, 4),
        crate::Duration::Quarter,
    );
    note.tab_position = Some(super::super::notation::TabPosition {
        string: 1,
        fret: 20,
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let report = project_tablature_performance(&score, &PlaybackOptions::default())
        .expect("tablature projection");
    let mut legacy = serde_json::to_value(&report.events[0]).expect("event JSON");
    legacy
        .as_object_mut()
        .expect("event object")
        .remove("technique");
    let restored: TablaturePerformanceEvent =
        serde_json::from_value(legacy).expect("legacy event JSON");
    assert_eq!(restored.technique, None);
}

#[test]
fn tablature_round_trip_report_preserves_authored_positions() {
    let mut score = Score::new("Tab", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(super::super::notation::TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 2,
    });
    let mut note = crate::Note::new(
        crate::Pitch::new(crate::Step::C, 4),
        crate::Duration::Quarter,
    );
    note.tab_positions = vec![crate::TabPosition { string: 5, fret: 1 }];
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let report = tablature_round_trip_report(&score).expect("tab round-trip report");
    assert!(report.equivalent);
    assert_eq!(report.checked_notes, 1);
    assert_eq!(report.positioned_notes, 1);
    assert!(report.diagnostics.is_empty());
}

#[test]
fn tablature_performance_uses_measure_local_tuning_change() {
    let mut score = Score::new("Local tuning", 120, 4, 4, 0, 2);
    let staff = &mut score.parts[0].staves[0];
    staff.tablature = Some(super::super::notation::TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    });
    staff.measures[1].tablature_change = Some(super::super::notation::TablatureConfig {
        lines: 6,
        tuning_midi: vec![38, 45, 50, 55, 59, 64],
        capo: 0,
    });
    let mut note = Note::new(Pitch::new(Step::C, 3), Duration::Quarter);
    note.tab_position = Some(TabPosition {
        string: 1,
        fret: 10,
    });
    staff.measures[1].voices[0] = vec![note];

    let report = project_tablature_performance(&score, &PlaybackOptions::default())
        .expect("tablature projection");
    assert_eq!(report.events.len(), 1);
    assert_eq!(report.events[0].expected_pitch_midi_cents, 4_800);
    assert!(!report.diagnostics.iter().any(|diagnostic| matches!(
        diagnostic,
        TablaturePerformanceDiagnostic::PitchMismatch { .. }
    )));
}

#[test]
fn trill_unit_sets_the_written_value_of_each_alternation() {
    let mut score = Score::new("trill unit", 60, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![ornamented(Step::C, 4, 0, Articulation::Trill)];
    let count = |unit| {
        to_playback_events(
            &score,
            &PlaybackOptions {
                realization_profile: PlaybackRealizationProfile::OrnamentArpeggioV2,
                trill_unit: unit,
                ..Default::default()
            },
        )
        .len()
    };
    assert_eq!(count(Some(Duration::Sixteenth)), 4);
    assert_eq!(count(Some(Duration::ThirtySecond)), 8);
    assert_eq!(count(None), 14);
}

#[test]
fn tone_midi_json_keeps_seconds_at_a_fixed_tempo() {
    let mut score = Score::new("tone", 60, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::rest(Duration::Quarter),
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
    ];
    let events = to_playback_events(&score, &PlaybackOptions::default());
    let json = to_tone_midi_json(&events);
    assert_eq!(json["header"]["ppq"], 480);
    let note = &json["tracks"][0]["notes"][0];
    assert_eq!(note["midi"], 60);
    assert_eq!(note["time"], 1.0);
    assert_eq!(note["ticks"], 960);
    assert_eq!(note["durationTicks"], 960);
}

#[test]
fn dynamics_on_rests_apply_from_the_rest_in_every_voice() {
    use crate::{Dynamic, HairpinKind};
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    let quarter = |pitch| Note::new(Pitch::new(pitch, 4), Duration::Quarter);
    let rest = |dynamic| {
        let mut note = Note::rest(Duration::Quarter);
        note.dynamic = Some(dynamic);
        note
    };
    // Bar 1: p on an opening rest; voice 2 starts a beat later. Bar 2: a crescendo that
    // ends on a rest carrying f, then an sf on a rest that no note attacks.
    let first = &mut score.parts[0].staves[0].measures[0];
    first.voices[0] = vec![
        rest(Dynamic::P),
        quarter(Step::C),
        quarter(Step::C),
        quarter(Step::C),
    ];
    first.voices[1] = vec![Note::rest(Duration::Quarter), quarter(Step::E)];
    let mut ramp_start = quarter(Step::D);
    ramp_start.hairpin_start = Some(HairpinKind::Crescendo);
    let mut ramp_end = quarter(Step::D);
    ramp_end.hairpin_end = true;
    score.parts[0].staves[0].measures[1].voices[0] =
        vec![ramp_start, ramp_end, rest(Dynamic::F), rest(Dynamic::Sf)];
    let events = to_playback_events(&score, &opts(None));
    let velocities = |pitch: u8| -> Vec<u8> {
        events
            .iter()
            .filter(|event| event.pitch_midi == pitch)
            .map(|event| event.velocity)
            .collect()
    };
    let p = Dynamic::P.to_velocity();
    let f = Dynamic::F.to_velocity();
    assert_eq!(velocities(60), vec![p, p, p]);
    assert_eq!(velocities(64), vec![p]);
    // The ramp runs from p to f over the two quarters before the marked rest.
    assert_eq!(velocities(62), vec![p, (p + f) / 2]);
}

#[test]
fn an_accent_on_a_rest_does_not_carry_to_the_next_note() {
    use crate::Dynamic;
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut rest = Note::rest(Duration::Quarter);
    rest.dynamic = Some(Dynamic::Sf);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        rest,
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
    ];
    let events = to_playback_events(&score, &opts(None));
    assert_eq!(events[0].velocity, DynamicTimeline::DEFAULT_VELOCITY);
}
