use super::*;
use crate::ScoreEngine;
use crate::model::pitch::Step;

fn default_engine_score() -> Score {
    let mut s = Score::default();
    for part in &mut s.parts {
        for staff in &mut part.staves {
            for (i, m) in staff.measures.iter_mut().enumerate() {
                m.number = i as u32 + 1;
            }
        }
    }
    s
}

#[test]
fn legacy_scale_voice_range_command_defaults_to_preserve_tuplet_ratio() {
    let command: Command = serde_json::from_str(
            r#"{"type":"scale_voice_range","part_index":0,"staff_index":0,"voice":0,"start_measure":0,"end_measure":0,"scale":"half"}"#,
        )
        .expect("legacy scale command deserializes");
    let Command::ScaleVoiceRange(command) = command else {
        panic!("expected scale command");
    };
    assert_eq!(command.tuplet_policy, TupletScalePolicy::PreserveRatio);
}

fn score_with_typed_spanner() -> Score {
    use crate::model::score::{NotationSpanner, NotationSpannerKind};

    let mut score = Score::new("Spanner edits", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = (0..4)
        .map(|offset| Note::new(Pitch::new(Step::C, 4 + offset), Duration::Quarter))
        .collect();
    score.spanners.push(NotationSpanner {
        id: "typed-glissando".to_string(),
        kind: NotationSpannerKind::Glissando,
        start: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 1,
        },
        end: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 2,
        },
        number: Some(1),
        line_type: None,
        text: None,
        placement: None,
        ottava_size: None,
        ottava_type: None,
        end_offset: None,
        start_offset: None,
        start_type: None,
        end_type: None,
    });
    score
}

#[test]
fn deleting_staff_remaps_spanners_and_undo_restores_them() {
    let mut score = score_with_typed_spanner();
    let staff = score.parts[0].staves[0].clone();
    score.parts[0].staves.extend([staff.clone(), staff]);
    score.parts.push(score.parts[0].clone());

    let mut shifted = score.spanners[0].clone();
    shifted.id = "shifted".into();
    shifted.start.staff = 2;
    shifted.end.staff = 2;
    let mut removed = score.spanners[0].clone();
    removed.id = "removed".into();
    removed.start.staff = 1;
    removed.end.staff = 1;
    let mut other_part = score.spanners[0].clone();
    other_part.id = "other-part".into();
    other_part.start.part = 1;
    other_part.end.part = 1;
    score.spanners.extend([shifted, removed, other_part]);
    let original = score.spanners.clone();

    let mut stack = CommandStack::new(8);
    stack
        .execute(
            Command::DeleteStaff(DeleteStaffCmd {
                part_index: 0,
                staff_index: 1,
            }),
            &mut score,
        )
        .unwrap();
    assert_eq!(score.parts[0].staves.len(), 2);
    assert!(!score.spanners.iter().any(|span| span.id == "removed"));
    let shifted = score
        .spanners
        .iter()
        .find(|span| span.id == "shifted")
        .unwrap();
    assert_eq!((shifted.start.staff, shifted.end.staff), (1, 1));
    let other = score
        .spanners
        .iter()
        .find(|span| span.id == "other-part")
        .unwrap();
    assert_eq!((other.start.part, other.end.part), (1, 1));

    stack.undo(&mut score).unwrap();
    assert_eq!(score.parts[0].staves.len(), 3);
    assert_eq!(score.spanners, original);
    stack.redo(&mut score).unwrap();
    assert_eq!(score.parts[0].staves.len(), 2);
    assert!(!score.spanners.iter().any(|span| span.id == "removed"));
}

#[test]
fn deleting_part_remaps_spanners_and_undo_restores_them() {
    let mut score = score_with_typed_spanner();
    score.parts.push(score.parts[0].clone());
    score.parts.push(score.parts[0].clone());
    let on_part = |id: &str, part: usize| {
        let mut spanner = score.spanners[0].clone();
        spanner.id = id.into();
        spanner.start.part = part;
        spanner.end.part = part;
        spanner
    };
    let removed = on_part("removed", 1);
    let shifted = on_part("shifted", 2);
    score.spanners.extend([removed, shifted]);
    let original = score.spanners.clone();

    let mut stack = CommandStack::new(8);
    stack
        .execute(
            Command::DeletePart(DeletePartCmd { part_index: 1 }),
            &mut score,
        )
        .unwrap();
    let parts: Vec<_> = score
        .spanners
        .iter()
        .map(|span| (span.id.as_str(), span.start.part, span.end.part))
        .collect();
    assert_eq!(parts, [("typed-glissando", 0, 0), ("shifted", 1, 1)]);
    stack.undo(&mut score).unwrap();
    assert_eq!(score.spanners, original);
}

#[test]
fn deleting_note_drops_its_spanners_and_shifts_later_ones() {
    let mut score = score_with_typed_spanner();
    let mut later = score.spanners[0].clone();
    later.id = "later".into();
    later.start.note = 2;
    later.end.note = 3;
    score.spanners.push(later);
    let original = score.spanners.clone();
    let note_id = score.parts[0].staves[0].measures[0].voices[0][1].id.clone();

    let mut stack = CommandStack::new(8);
    stack
        .execute(
            Command::DeleteNote(DeleteNoteCmd {
                note_id,
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
            }),
            &mut score,
        )
        .unwrap();
    let notes: Vec<_> = score
        .spanners
        .iter()
        .map(|span| (span.id.as_str(), span.start.note, span.end.note))
        .collect();
    assert_eq!(notes, [("later", 1, 2)]);
    stack.undo(&mut score).unwrap();
    assert_eq!(score.spanners, original);
}

fn insert_note_at(position: usize) -> Command {
    Command::AddNote(AddNoteCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        position,
        pitch: Some(Pitch::new(Step::D, 5)),
        duration: Duration::Quarter,
        dot_count: 0,
        is_rest: false,
        tuplet: None,
    })
}

#[test]
fn add_note_inserts_into_voice() {
    let mut score = default_engine_score();
    let cmd = Command::AddNote(AddNoteCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        position: 0,
        pitch: Some(Pitch::new(Step::C, 4)),
        duration: Duration::Quarter,
        dot_count: 0,
        is_rest: false,
        tuplet: None,
    });
    apply_command(&cmd, &mut score).unwrap();
    let first = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(!first.is_rest);
    assert_eq!(first.pitches[0].step, Step::C);
}

#[test]
fn typed_spanners_follow_note_insertions_at_every_relative_position() {
    for (position, expected_start, expected_end) in [
        (0, 2, 3), // before the span
        (1, 2, 3), // at its start endpoint
        (2, 1, 3), // inside the span
        (4, 1, 2), // at the end of the voice
        (3, 1, 2), // after the span
    ] {
        let mut score = score_with_typed_spanner();
        apply_command(&insert_note_at(position), &mut score).unwrap();
        let span = score.spanners.first().expect("span remains attached");
        assert_eq!(span.start.note, expected_start, "position {position}");
        assert_eq!(span.end.note, expected_end, "position {position}");
    }
}

#[test]
fn deleting_a_typed_spanner_endpoint_removes_the_whole_span_and_undo_redo_is_atomic() {
    let mut score = score_with_typed_spanner();
    let endpoint_id = score.parts[0].staves[0].measures[0].voices[0][1].id.clone();
    let mut stack = CommandStack::new(8);

    stack
        .execute(
            Command::DeleteNote(DeleteNoteCmd {
                note_id: endpoint_id,
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
            }),
            &mut score,
        )
        .unwrap();
    assert!(score.spanners.is_empty());

    stack.undo(&mut score).unwrap();
    assert_eq!(score.spanners[0].start.note, 1);
    assert_eq!(score.spanners[0].end.note, 2);

    stack.redo(&mut score).unwrap();
    assert!(score.spanners.is_empty());
}

#[test]
fn batched_structural_edits_remap_typed_spanners_and_restore_them_on_undo() {
    let mut score = score_with_typed_spanner();
    let mut stack = CommandStack::new(8);
    stack
        .batch_execute(
            vec![
                insert_note_at(0),
                Command::SetTempo(SetTempoCmd { bpm: 144 }),
            ],
            &mut score,
        )
        .unwrap();
    assert_eq!(score.spanners[0].start.note, 2);
    assert_eq!(score.spanners[0].end.note, 3);

    stack.undo(&mut score).unwrap();
    assert_eq!(score.spanners[0].start.note, 1);
    assert_eq!(score.spanners[0].end.note, 2);

    stack.redo(&mut score).unwrap();
    assert_eq!(score.spanners[0].start.note, 2);
    assert_eq!(score.spanners[0].end.note, 3);
}

#[test]
fn typed_spanners_remap_only_the_edited_endpoint_across_staff_and_voice() {
    use crate::model::score::{NotationSpanner, NotationSpannerKind, ScoreTemplate};

    let mut score = Score::template(ScoreTemplate::Piano);
    for staff in &mut score.parts[0].staves {
        let notes: Vec<Note> = (0..4)
            .map(|offset| Note::new(Pitch::new(Step::C, 4 + offset), Duration::Quarter))
            .collect();
        staff.measures[0].voices[0] = notes.clone();
        staff.measures[0].voices[1] = notes;
    }
    score.spanners.push(NotationSpanner {
        id: "cross-staff".to_string(),
        kind: NotationSpannerKind::Slur,
        start: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 1,
        },
        end: NoteAddr {
            part: 0,
            staff: 1,
            measure: 0,
            voice: 1,
            note: 2,
        },
        number: Some(2),
        line_type: None,
        text: None,
        placement: None,
        ottava_size: None,
        ottava_type: None,
        end_offset: None,
        start_offset: None,
        start_type: None,
        end_type: None,
    });

    let mut stack = CommandStack::new(8);
    stack.execute(insert_note_at(0), &mut score).unwrap();
    let span = &score.spanners[0];
    assert_eq!(span.start.note, 2);
    assert_eq!(span.end.staff, 1);
    assert_eq!(span.end.voice, 1);
    assert_eq!(span.end.note, 2);
}

#[test]
fn set_fingerings_keeps_first_legacy_value_in_sync() {
    let mut score = default_engine_score();
    apply_command(
        &Command::AddNote(AddNoteCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            position: 0,
            pitch: Some(Pitch::new(Step::C, 4)),
            duration: Duration::Quarter,
            dot_count: 0,
            is_rest: false,
            tuplet: None,
        }),
        &mut score,
    )
    .unwrap();
    apply_command(
        &Command::SetFingerings(SetFingeringsCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index: 0,
            fingerings: vec![1, 3, 4],
        }),
        &mut score,
    )
    .unwrap();
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.fingerings, vec![1, 3, 4]);
    assert_eq!(note.fingering, Some(1));
}

#[test]
fn set_figured_bass_replaces_measure_figures() {
    let mut score = default_engine_score();
    let figures = vec![FiguredBassFigure {
        number: "6".to_string(),
        alter: Some("-1".to_string()),
        prefix: Some("+".to_string()),
        suffix: None,
        extender: false,
    }];
    apply_command(
        &Command::SetFiguredBass(SetFiguredBassCmd {
            measure_index: 0,
            figures: figures.clone(),
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].staves[0].measures[0].figured_bass, figures);
}

#[test]
fn set_measure_text_supports_append_replace_remove_and_undo_redo() {
    let mut engine = crate::ScoreEngine::new();
    let address = SetMeasureTextCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        text_index: 0,
        text: Some(StyledText {
            enclosure: Some("rectangle".to_string()),
            position_beats: None,
            style: crate::TextStyle::Technique,
            text: "dolce".to_string(),
            placement: None,
            offset_x: None,
            offset_y: None,
            relative_x: None,
            relative_y: None,
            metronome: None,
            runs: Vec::new(),
            other_dynamics: false,
        }),
    };
    engine.apply(Command::SetMeasureText(address)).unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].texts[0],
        StyledText {
            enclosure: Some("rectangle".to_string()),
            position_beats: None,
            style: crate::TextStyle::Technique,
            text: "dolce".to_string(),
            placement: None,
            offset_x: None,
            offset_y: None,
            relative_x: None,
            relative_y: None,
            metronome: None,
            runs: Vec::new(),
            other_dynamics: false,
        }
    );

    engine
        .apply(Command::SetMeasureText(SetMeasureTextCmd {
            text_index: 0,
            text: Some(StyledText {
                enclosure: Some("rectangle".to_string()),
                position_beats: None,
                style: crate::TextStyle::RehearsalMark,
                text: "A".to_string(),
                placement: None,
                offset_x: None,
                offset_y: None,
                relative_x: None,
                relative_y: None,
                metronome: None,
                runs: Vec::new(),
                other_dynamics: false,
            }),
            ..SetMeasureTextCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                text_index: 0,
                text: None,
            }
        }))
        .unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].texts[0].style,
        crate::TextStyle::RehearsalMark
    );

    engine
        .apply(Command::SetMeasureText(SetMeasureTextCmd {
            text_index: 0,
            text: None,
            ..SetMeasureTextCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                text_index: 0,
                text: None,
            }
        }))
        .unwrap();
    assert!(engine.score.parts[0].staves[0].measures[0].texts.is_empty());
    engine.undo().unwrap();
    assert_eq!(engine.score.parts[0].staves[0].measures[0].texts.len(), 1);
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].texts[0]
            .enclosure
            .as_deref(),
        Some("rectangle")
    );
    engine.redo().unwrap();
    assert!(engine.score.parts[0].staves[0].measures[0].texts.is_empty());
}

#[test]
fn set_measure_text_rejects_invalid_index_atomically_and_round_trips_json() {
    let mut score = default_engine_score();
    let before = score.clone();
    let command = Command::SetMeasureText(SetMeasureTextCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        text_index: 2,
        text: Some(StyledText {
            enclosure: None,
            position_beats: None,
            style: crate::TextStyle::Expression,
            text: "espressivo".to_string(),
            placement: None,
            offset_x: None,
            offset_y: None,
            relative_x: None,
            relative_y: None,
            metronome: None,
            runs: Vec::new(),
            other_dynamics: false,
        }),
    });
    let json = serde_json::to_string(&command).unwrap();
    let restored: Command = serde_json::from_str(&json).unwrap();
    assert_eq!(
        serde_json::to_value(&restored).unwrap(),
        serde_json::to_value(&command).unwrap()
    );
    assert!(apply_command(&restored, &mut score).is_err());
    assert_eq!(
        serde_json::to_value(&score).unwrap(),
        serde_json::to_value(&before).unwrap()
    );
}

#[test]
fn set_score_text_supports_append_replace_remove_and_undo_redo() {
    let mut engine = crate::ScoreEngine::new();
    let text = StyledText {
        enclosure: None,
        position_beats: None,
        style: crate::TextStyle::Expression,
        text: "Title".to_string(),
        placement: None,
        offset_x: None,
        offset_y: None,
        relative_x: None,
        relative_y: None,
        metronome: None,
        runs: Vec::new(),
        other_dynamics: false,
    };
    engine
        .apply(Command::SetScoreText(SetScoreTextCmd {
            text_index: 0,
            text: Some(text.clone()),
        }))
        .unwrap();
    assert_eq!(engine.score.texts, vec![text.clone()]);

    let mut replacement = text.clone();
    replacement.text = "Subtitle".to_string();
    engine
        .apply(Command::SetScoreText(SetScoreTextCmd {
            text_index: 0,
            text: Some(replacement.clone()),
        }))
        .unwrap();
    assert_eq!(engine.score.texts, vec![replacement]);

    engine
        .apply(Command::SetScoreText(SetScoreTextCmd {
            text_index: 0,
            text: None,
        }))
        .unwrap();
    assert!(engine.score.texts.is_empty());
    engine.undo().unwrap();
    assert_eq!(engine.score.texts.len(), 1);
    engine.redo().unwrap();
    assert!(engine.score.texts.is_empty());
}

#[test]
fn set_score_style_overrides_is_undoable_and_rejects_invalid_values() {
    let mut engine = crate::ScoreEngine::new();
    let overrides = vec![ViewStyleOverride {
        property: super::super::score::ViewStyleProperty::SystemGap,
        value: 2.5,
    }];
    engine
        .apply(Command::SetScoreStyleOverrides(SetScoreStyleOverridesCmd {
            overrides: overrides.clone(),
        }))
        .unwrap();
    assert_eq!(engine.score.style_overrides, overrides);
    engine.undo().unwrap();
    assert!(engine.score.style_overrides.is_empty());
    engine.redo().unwrap();
    assert_eq!(engine.score.style_overrides, overrides);

    let before = engine.score.clone();
    assert!(
        engine
            .apply(Command::SetScoreStyleOverrides(SetScoreStyleOverridesCmd {
                overrides: vec![ViewStyleOverride {
                    property: super::super::score::ViewStyleProperty::TextScale,
                    value: f32::NAN,
                }],
            }))
            .is_err()
    );
    assert_eq!(
        serde_json::to_value(&engine.score).unwrap(),
        serde_json::to_value(&before).unwrap()
    );
}

#[test]
fn set_object_style_overrides_is_undoable_and_requires_existing_target() {
    let mut engine = crate::ScoreEngine::new();
    engine.score.texts.push(StyledText {
        enclosure: None,
        position_beats: None,
        style: crate::TextStyle::Expression,
        text: "Allegro".into(),
        placement: None,
        offset_x: None,
        offset_y: None,
        relative_x: None,
        relative_y: None,
        metronome: None,
        runs: Vec::new(),
        other_dynamics: false,
    });
    let overrides = vec![ObjectStyleOverride {
        target: super::super::score::ObjectStyleTarget::ScoreText { text_index: 0 },
        property: super::super::score::ViewStyleProperty::TextScale,
        value: 1.2,
        provenance: None,
    }];
    engine
        .apply(Command::SetObjectStyleOverrides(
            SetObjectStyleOverridesCmd {
                overrides: overrides.clone(),
            },
        ))
        .unwrap();
    assert_eq!(engine.score.object_style_overrides, overrides);
    engine.undo().unwrap();
    assert!(engine.score.object_style_overrides.is_empty());

    assert!(
        engine
            .apply(Command::SetObjectStyleOverrides(
                SetObjectStyleOverridesCmd {
                    overrides: vec![ObjectStyleOverride {
                        target: super::super::score::ObjectStyleTarget::ScoreText { text_index: 1 },
                        property: super::super::score::ViewStyleProperty::TextScale,
                        value: 1.2,
                        provenance: None,
                    }],
                }
            ))
            .is_err()
    );
}

#[test]
fn set_harmony_range_is_undoable_and_json_compatible() {
    let mut score = default_engine_score();
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    score.parts[0].staves[0].measures[0].voices[0][0].chord_symbol = Some(ChordSymbol {
        root: "C".to_owned(),
        kind: "major".to_owned(),
        bass: None,
        placement: None,
        extender: true,
        harmonic_degree: None,
        harmony_function: None,
        harmony_type: None,
        chord_ref: None,
        written: None,
        range_end: None,
        degrees: Vec::new(),
    });
    let mut engine = ScoreEngine::new();
    engine.replace_score(score);
    let command = Command::SetHarmonyRange(SetHarmonyRangeCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        note_index: 0,
        end: Some(NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        }),
    });
    let json = serde_json::to_string(&command).unwrap();
    let restored: Command = serde_json::from_str(&json).unwrap();
    engine.apply(restored).unwrap();
    assert!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .as_ref()
            .and_then(|chord| chord.range_end.as_ref())
            .is_some()
    );
    engine.undo().unwrap();
    assert!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .as_ref()
            .is_some_and(|chord| chord.range_end.is_none())
    );
}

#[test]
fn timed_dynamic_command_roundtrips_and_is_undoable() {
    let mut engine = ScoreEngine::new();
    engine.replace_score(default_engine_score());
    let command = Command::SetTimedDynamics(SetTimedDynamicsCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        dynamics: vec![TimedDynamicDirection {
            position_beats: 2.0,
            dynamic: Dynamic::P,
            above: Some(false),
            components: Vec::new(),
        }],
    });
    let json = serde_json::to_string(&command).unwrap();
    engine.apply(serde_json::from_str(&json).unwrap()).unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0]
            .timed_dynamics
            .len(),
        1
    );
    engine.undo().unwrap();
    assert!(
        engine.score.parts[0].staves[0].measures[0]
            .timed_dynamics
            .is_empty()
    );
    engine.redo().unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].timed_dynamics[0].position_beats,
        2.0
    );
}

#[test]
fn set_harp_pedal_diagrams_is_undoable_and_json_compatible() {
    let mut engine = ScoreEngine::new();
    let mut diagram = HarpPedalDiagram::default();
    diagram.positions[0] = super::super::score::HarpPedalPosition::Flat;
    diagram.positions[6] = super::super::score::HarpPedalPosition::Sharp;
    let command = Command::SetHarpPedalDiagrams(SetHarpPedalDiagramsCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        diagrams: vec![diagram.clone()],
    });
    let restored: Command =
        serde_json::from_str(&serde_json::to_string(&command).unwrap()).unwrap();
    engine.apply(restored).unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].harp_pedal_diagrams,
        vec![diagram]
    );
    engine.undo().unwrap();
    assert!(
        engine.score.parts[0].staves[0].measures[0]
            .harp_pedal_diagrams
            .is_empty()
    );
}

#[test]
fn set_note_placement_is_undoable_and_rejects_non_finite_values() {
    let mut score = default_engine_score();
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let mut engine = ScoreEngine::new();
    engine.replace_score(score);
    let first = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    // The engine method passes its four offsets through in x, y, relative x, relative y order.
    engine
        .set_note_placement(first, Some(12.5), Some(-3.0), Some(1.25), Some(-0.5))
        .unwrap();
    let note = &engine.score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(
        (
            note.offset_x,
            note.offset_y,
            note.relative_x,
            note.relative_y
        ),
        (Some(12.5), Some(-3.0), Some(1.25), Some(-0.5))
    );
    engine.undo().unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].offset_x,
        None
    );
    let invalid = Command::SetNotePlacement(SetNotePlacementCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        note_index: 0,
        offset_x: Some(f64::NAN),
        offset_y: None,
        relative_x: None,
        relative_y: None,
    });
    assert!(engine.apply(invalid).is_err());
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].offset_x,
        None
    );
}

#[test]
fn set_guitar_bend_alter_updates_note_and_can_clear() {
    let mut score = default_engine_score();
    apply_command(
        &Command::AddNote(AddNoteCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            position: 0,
            pitch: Some(Pitch::new(Step::G, 4)),
            duration: Duration::Quarter,
            dot_count: 0,
            is_rest: false,
            tuplet: None,
        }),
        &mut score,
    )
    .unwrap();
    let location = SetGuitarBendAlterCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        note_index: 0,
        alter_cents: Some(200),
    };
    apply_command(&Command::SetGuitarBendAlter(location.clone()), &mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].guitar_bend_alter_cents,
        Some(200)
    );
    let mut cleared = location;
    cleared.alter_cents = None;
    apply_command(&Command::SetGuitarBendAlter(cleared), &mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].guitar_bend_alter_cents,
        None
    );
}

#[test]
fn set_guitar_bend_curve_is_undoable_and_json_compatible() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let command = Command::SetGuitarBendCurve(SetGuitarBendCurveCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        note_index: 0,
        points: vec![
            crate::GuitarBendPoint {
                position_per_mille: 0,
                alter_cents: 0,
            },
            crate::GuitarBendPoint {
                position_per_mille: 500,
                alter_cents: 200,
            },
            crate::GuitarBendPoint {
                position_per_mille: 1000,
                alter_cents: 0,
            },
        ],
    });
    let decoded: Command = serde_json::from_str(&serde_json::to_string(&command).unwrap()).unwrap();
    let mut stack = CommandStack::new(16);
    stack.execute(decoded, &mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .guitar_bend_curve
            .len(),
        3
    );
    stack.undo(&mut score).unwrap();
    assert!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .guitar_bend_curve
            .is_empty()
    );
}

#[test]
fn set_duration_updates_note_and_preserves_measure_capacity() {
    let mut score = default_engine_score();
    apply_command(
        &Command::AddNote(AddNoteCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            position: 0,
            pitch: Some(Pitch::new(Step::C, 4)),
            duration: Duration::Quarter,
            dot_count: 0,
            is_rest: false,
            tuplet: None,
        }),
        &mut score,
    )
    .unwrap();
    apply_command(
        &Command::SetDuration(SetDurationCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index: 0,
            duration: Duration::Half,
            dot_count: 1,
        }),
        &mut score,
    )
    .unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice[0].duration, Duration::Half);
    assert_eq!(voice[0].dot_count, 1);
    assert!((voice.iter().map(|note| note.beats()).sum::<f64>() - 4.0).abs() < 1e-9);
}

#[test]
fn set_tempo_updates_score() {
    let mut score = default_engine_score();
    let cmd = Command::SetTempo(SetTempoCmd { bpm: 160 });
    apply_command(&cmd, &mut score).unwrap();
    assert_eq!(score.settings.tempo_bpm, 160);
}

#[test]
fn add_measure_increases_count() {
    let mut score = default_engine_score();
    let before = score.measure_count();
    apply_command(
        &Command::AddMeasure(AddMeasureCmd { after_index: 0 }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.measure_count(), before + 1);
}

#[test]
fn delete_measure_decreases_count() {
    let mut score = default_engine_score();
    let before = score.measure_count();
    apply_command(
        &Command::DeleteMeasure(DeleteMeasureCmd { measure_index: 0 }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.measure_count(), before - 1);
}

#[test]
fn undo_restores_score() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let before = score.settings.tempo_bpm;
    stack
        .execute(Command::SetTempo(SetTempoCmd { bpm: 200 }), &mut score)
        .unwrap();
    assert_eq!(score.settings.tempo_bpm, 200);
    stack.undo(&mut score).unwrap();
    assert_eq!(score.settings.tempo_bpm, before);
}

#[test]
fn redo_reapplies_command() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    stack
        .execute(Command::SetTempo(SetTempoCmd { bpm: 200 }), &mut score)
        .unwrap();
    stack.undo(&mut score).unwrap();
    stack.redo(&mut score).unwrap();
    assert_eq!(score.settings.tempo_bpm, 200);
}

#[test]
fn undo_nothing_returns_error() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    assert!(stack.undo(&mut score).is_err());
}

#[test]
fn add_part_appends_part() {
    let mut score = default_engine_score();
    let before = score.parts.len();
    apply_command(
        &Command::AddPart(AddPartCmd {
            name: "Violin".into(),
            short_name: "Vln.".into(),
            clefs: vec!["Treble".into()],
            midi_channel: 0,
            midi_program: 0,
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts.len(), before + 1);
}

#[test]
fn delete_part_removes_part() {
    let mut score = default_engine_score();
    apply_command(
        &Command::AddPart(AddPartCmd {
            name: "Violin".into(),
            short_name: "V.".into(),
            clefs: vec!["Treble".into()],
            midi_channel: 0,
            midi_program: 0,
        }),
        &mut score,
    )
    .unwrap();
    let before = score.parts.len();
    apply_command(
        &Command::DeletePart(DeletePartCmd { part_index: 0 }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts.len(), before - 1);
}

#[test]
fn delete_part_out_of_range_returns_err() {
    let mut score = default_engine_score();
    assert!(
        apply_command(
            &Command::DeletePart(DeletePartCmd { part_index: 99 }),
            &mut score
        )
        .is_err()
    );
}

#[test]
fn delete_part_undo_restores_part() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    apply_command(
        &Command::AddPart(AddPartCmd {
            name: "Violin".into(),
            short_name: "V.".into(),
            clefs: vec!["Treble".into()],
            midi_channel: 0,
            midi_program: 0,
        }),
        &mut score,
    )
    .unwrap();
    let before = score.parts.len();
    stack
        .execute(
            Command::DeletePart(DeletePartCmd { part_index: 0 }),
            &mut score,
        )
        .unwrap();
    assert_eq!(score.parts.len(), before - 1);
    stack.undo(&mut score).unwrap();
    assert_eq!(score.parts.len(), before);
}

#[test]
fn reorder_parts_remaps_linked_views_and_preserves_undo() {
    let mut engine = crate::ScoreEngine::new();
    engine
        .apply(Command::AddPart(AddPartCmd {
            name: "Flute".into(),
            short_name: "Fl.".into(),
            clefs: vec!["Treble".into()],
            midi_channel: 1,
            midi_program: 73,
        }))
        .unwrap();
    engine
        .score
        .views
        .push(ScoreView::linked_part("flute", "Flute", 1));
    engine.score.part_groups.push(PartGroup {
        first_part: 0,
        last_part: 1,
        symbol: super::super::score::PartGroupSymbol::Bracket,
        barlines_connect: false,
    });

    engine
        .apply(Command::ReorderParts(ReorderPartsCmd { order: vec![1, 0] }))
        .unwrap();
    assert_eq!(engine.score.parts[0].name, "Flute");
    assert_eq!(engine.score.views[0].parts, vec![0]);
    engine.undo().unwrap();
    assert_eq!(engine.score.parts[0].name, "Piano");
    assert_eq!(engine.score.views[0].parts, vec![1]);
}

#[test]
fn reorder_parts_rejects_splitting_a_part_group_without_mutation() {
    let mut score = Score::template(ScoreTemplate::StringQuartet);
    score.part_groups.push(PartGroup {
        first_part: 0,
        last_part: 1,
        symbol: super::super::score::PartGroupSymbol::Bracket,
        barlines_connect: false,
    });
    let before = serde_json::to_value(&score).unwrap();

    assert!(
        apply_command(
            &Command::ReorderParts(ReorderPartsCmd {
                order: vec![0, 2, 1, 3],
            }),
            &mut score,
        )
        .is_err()
    );
    assert_eq!(serde_json::to_value(&score).unwrap(), before);
}

#[test]
fn set_metadata_updates_title() {
    let mut score = default_engine_score();
    apply_command(
        &Command::SetMetadata(SetMetadataCmd {
            title: Some("New Title".into()),
            ..Default::default()
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.metadata.title, "New Title");
}

#[test]
fn set_metadata_updates_print_title_and_subtitle() {
    let mut score = default_engine_score();
    apply_command(
        &Command::SetMetadata(SetMetadataCmd {
            print_title: Some("Printed title".into()),
            print_subtitle: Some("Printed subtitle".into()),
            ..Default::default()
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.metadata.print_title, "Printed title");
    assert_eq!(score.metadata.print_subtitle, "Printed subtitle");
}

#[test]
fn set_metadata_none_fields_skipped() {
    let mut score = default_engine_score();
    let original_composer = score.metadata.composer.clone();
    apply_command(
        &Command::SetMetadata(SetMetadataCmd {
            title: Some("X".into()),
            ..Default::default()
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.metadata.composer, original_composer);
}

#[test]
fn set_volta_sets_bracket() {
    use crate::model::score::VoltaBracket;
    let mut score = default_engine_score();
    let volta = VoltaBracket {
        number: 1,
        kind: "begin_end".into(),
        numbers: Vec::new(),
    };
    apply_command(
        &Command::SetVolta(SetVoltaCmd {
            measure_index: 0,
            volta: Some(volta.clone()),
        }),
        &mut score,
    )
    .unwrap();
    assert!(score.parts[0].staves[0].measures[0].volta.is_some());
}

#[test]
fn set_volta_none_clears_bracket() {
    use crate::model::score::VoltaBracket;
    let mut score = default_engine_score();
    score.parts[0].staves[0].measures[0].volta = Some(VoltaBracket {
        number: 1,
        kind: "begin_end".into(),
        numbers: Vec::new(),
    });
    apply_command(
        &Command::SetVolta(SetVoltaCmd {
            measure_index: 0,
            volta: None,
        }),
        &mut score,
    )
    .unwrap();
    assert!(score.parts[0].staves[0].measures[0].volta.is_none());
}

#[test]
fn set_volta_undo_restores_old() {
    use crate::model::score::VoltaBracket;
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    stack
        .execute(
            Command::SetVolta(SetVoltaCmd {
                measure_index: 0,
                volta: Some(VoltaBracket {
                    number: 1,
                    kind: "begin_end".into(),
                    numbers: Vec::new(),
                }),
            }),
            &mut score,
        )
        .unwrap();
    stack.undo(&mut score).unwrap();
    assert!(score.parts[0].staves[0].measures[0].volta.is_none());
}

#[test]
fn set_clef_updates_staff_clef() {
    use crate::model::notation::Clef;
    let mut score = default_engine_score();
    apply_command(
        &Command::SetClef(SetClefCmd {
            part_index: 0,
            staff_index: 0,
            clef: Clef::Bass,
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].staves[0].clef, Clef::Bass);
}

#[test]
fn set_clef_out_of_range_returns_err() {
    use crate::model::notation::Clef;
    let mut score = default_engine_score();
    assert!(
        apply_command(
            &Command::SetClef(SetClefCmd {
                part_index: 99,
                staff_index: 0,
                clef: Clef::Bass,
            }),
            &mut score
        )
        .is_err()
    );
}

#[test]
fn set_part_name_updates_name() {
    let mut score = default_engine_score();
    apply_command(
        &Command::SetPartName(SetPartNameCmd {
            part_index: 0,
            name: "Violin".into(),
            short_name: "Vln.".into(),
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].name, "Violin");
    assert_eq!(score.parts[0].short_name, "Vln.");
}

#[test]
fn set_part_name_undo_restores_old() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let original = score.parts[0].name.clone();
    stack
        .execute(
            Command::SetPartName(SetPartNameCmd {
                part_index: 0,
                name: "Flute".into(),
                short_name: "Fl.".into(),
            }),
            &mut score,
        )
        .unwrap();
    stack.undo(&mut score).unwrap();
    assert_eq!(score.parts[0].name, original);
}

#[test]
fn set_metadata_undo_restores_old_title() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let original = score.metadata.title.clone();
    stack
        .execute(
            Command::SetMetadata(SetMetadataCmd {
                title: Some("Changed".into()),
                ..Default::default()
            }),
            &mut score,
        )
        .unwrap();
    assert_ne!(score.metadata.title, original);
    stack.undo(&mut score).unwrap();
    assert_eq!(score.metadata.title, original);
}

#[test]
fn set_midi_instrument_updates_channel_and_program() {
    let mut score = default_engine_score();
    apply_command(
        &Command::SetMidiInstrument(SetMidiInstrumentCmd {
            part_index: 0,
            midi_channel: 2,
            midi_program: 40,
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].midi_channel, 2);
    assert_eq!(score.parts[0].midi_program, 40);
}

#[test]
fn set_midi_instrument_clamps_channel_to_15() {
    let mut score = default_engine_score();
    apply_command(
        &Command::SetMidiInstrument(SetMidiInstrumentCmd {
            part_index: 0,
            midi_channel: 20,
            midi_program: 0,
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].midi_channel, 15);
}

#[test]
fn set_midi_instrument_undo_restores_old() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    score.parts[0].midi_channel = 3;
    score.parts[0].midi_program = 10;
    stack
        .execute(
            Command::SetMidiInstrument(SetMidiInstrumentCmd {
                part_index: 0,
                midi_channel: 9,
                midi_program: 114,
            }),
            &mut score,
        )
        .unwrap();
    stack.undo(&mut score).unwrap();
    assert_eq!(score.parts[0].midi_channel, 3);
    assert_eq!(score.parts[0].midi_program, 10);
}

#[test]
fn set_transpose_updates_staff() {
    let mut score = default_engine_score();
    apply_command(
        &Command::SetTranspose(SetTransposeCmd {
            part_index: 0,
            staff_index: 0,
            semitones: -2,
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].staves[0].transpose_semitones, -2);
}

#[test]
fn set_transpose_out_of_range_returns_err() {
    let mut score = default_engine_score();
    assert!(
        apply_command(
            &Command::SetTranspose(SetTransposeCmd {
                part_index: 99,
                staff_index: 0,
                semitones: -2,
            }),
            &mut score
        )
        .is_err()
    );
}

#[test]
fn transpose_staff_region_is_undoable_and_json_compatible() {
    let mut stack = CommandStack::new(50);
    let mut score = Score::new("Region", 120, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    }
    let command = Command::TransposeStaffRegion(TransposeStaffRegionCmd {
        part_index: 0,
        staff_index: 0,
        start_measure: 1,
        end_measure: 2,
        semitones: 2,
        target: RegionalTranspositionTarget::Written,
    });
    let json = serde_json::to_string(&command).expect("command serializes");
    let decoded: Command = serde_json::from_str(&json).expect("command deserializes");
    assert_eq!(command_key(&decoded), "TransposeStaffRegion");
    stack.execute(decoded, &mut score).expect("region applies");
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].pitches[0].to_midi(),
        60
    );
    assert_eq!(
        score.parts[0].staves[0].measures[1].voices[0][0].pitches[0].to_midi(),
        62
    );
    stack.undo(&mut score).expect("region undo applies");
    assert_eq!(
        score.parts[0].staves[0].measures[1].voices[0][0].pitches[0].to_midi(),
        60
    );
}

#[test]
fn set_tempo_at_measure_sets_tempo() {
    let mut score = default_engine_score();
    apply_command(
        &Command::SetTempoAtMeasure(SetTempoAtMeasureCmd {
            measure_index: 0,
            bpm: Some(80),
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].staves[0].measures[0].tempo, Some(80));
}

#[test]
fn set_tempo_at_measure_none_clears_tempo() {
    let mut score = default_engine_score();
    score.parts[0].staves[0].measures[0].tempo = Some(120);
    apply_command(
        &Command::SetTempoAtMeasure(SetTempoAtMeasureCmd {
            measure_index: 0,
            bpm: None,
        }),
        &mut score,
    )
    .unwrap();
    assert!(score.parts[0].staves[0].measures[0].tempo.is_none());
}

#[test]
fn set_tempo_ramp_at_measure_applies() {
    let mut score = default_engine_score();
    apply_command(
        &Command::SetTempoRampAtMeasure(SetTempoRampAtMeasureCmd {
            measure_index: 0,
            target_bpm: Some(72),
        }),
        &mut score,
    )
    .expect("tempo ramp applies");
    assert_eq!(score.parts[0].staves[0].measures[0].tempo_ramp_to, Some(72));
}

// ── batch_execute ─────────────────────────────────────────────────────────

#[test]
fn batch_execute_two_commands_single_undo() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let original_bpm = score.settings.tempo_bpm;
    stack
        .batch_execute(
            vec![
                Command::SetTempo(SetTempoCmd { bpm: 160 }),
                Command::SetTempo(SetTempoCmd { bpm: 180 }),
            ],
            &mut score,
        )
        .unwrap();
    assert_eq!(score.settings.tempo_bpm, 180);
    stack.undo(&mut score).unwrap();
    assert_eq!(score.settings.tempo_bpm, original_bpm);
}

#[test]
fn batch_execute_partial_failure_rollback() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let original_bpm = score.settings.tempo_bpm;
    let result = stack.batch_execute(
        vec![
            Command::SetTempo(SetTempoCmd { bpm: 160 }),
            Command::DeleteNote(DeleteNoteCmd {
                note_id: "nonexistent".into(),
                part_index: 99,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
            }),
        ],
        &mut score,
    );
    assert!(result.is_err());
    assert_eq!(score.settings.tempo_bpm, original_bpm);
}

#[test]
fn execute_rejects_invalid_candidate_without_mutating_or_recording_history() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    score.parts[0].staves[0].tablature = Some(crate::TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    });
    stack
        .execute(
            Command::AddNote(AddNoteCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
                position: 0,
                pitch: Some(Pitch::new(Step::C, 4)),
                duration: Duration::Quarter,
                dot_count: 0,
                is_rest: false,
                tuplet: None,
            }),
            &mut score,
        )
        .expect("valid pitched note should be accepted");
    let original = score.clone();
    let result = stack.execute(
        Command::SetTabPosition(SetTabPositionCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index: 0,
            position: Some(crate::TabPosition { string: 7, fret: 0 }),
        }),
        &mut score,
    );
    assert!(matches!(result, Err(Error::InvalidScore)));
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    let original_note = &original.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.pitches, original_note.pitches);
    assert_eq!(note.duration, original_note.duration);
    assert_eq!(note.tab_position, original_note.tab_position);
    assert_eq!(note.tab_positions, original_note.tab_positions);
    assert!(stack.can_undo());
}

#[test]
fn set_tablature_config_is_undoable_and_json_compatible() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let config = crate::TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 2,
    };
    let command = Command::SetTablatureConfig(SetTablatureConfigCmd {
        part_index: 0,
        staff_index: 0,
        config: Some(config.clone()),
    });
    let json = serde_json::to_string(&command).expect("command should serialize");
    let decoded: Command = serde_json::from_str(&json).expect("command should deserialize");
    assert_eq!(command_key(&decoded), "SetTablatureConfig");
    stack
        .execute(decoded, &mut score)
        .expect("config should apply");
    assert_eq!(score.parts[0].staves[0].tablature, Some(config));
    assert_eq!(
        score.parts[0].staves[0].presentation.kind,
        StaffKind::Tablature
    );
    stack.undo(&mut score).expect("config undo should apply");
    assert!(score.parts[0].staves[0].tablature.is_none());
    assert_eq!(
        score.parts[0].staves[0].presentation.kind,
        StaffKind::Standard
    );
    stack.redo(&mut score).expect("config redo should apply");
    assert_eq!(
        score.parts[0].staves[0]
            .tablature
            .as_ref()
            .map(|tab| tab.capo),
        Some(2)
    );
}

#[test]
fn set_staff_presentation_is_undoable_and_requires_tablature_config() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let tab = StaffPresentation {
        kind: StaffKind::Tablature,
        lines: 6,
        line_distance: 1.25,
        small: true,
        cutaway: false,
        visible: true,
        notehead_scheme: super::super::score::StaffNoteheadScheme::Standard,
        tablature_rhythm_display: super::super::score::TablatureRhythmDisplay::FretOnly,
        tablature_fret_mark_style: super::super::score::TablatureFretMarkStyle::Arabic,
    };
    let rejected = Command::SetStaffPresentation(SetStaffPresentationCmd {
        part_index: 0,
        staff_index: 0,
        presentation: tab.clone(),
    });
    let before = score.clone();
    assert!(stack.execute(rejected, &mut score).is_err());
    assert_eq!(
        score.parts[0].staves[0].presentation,
        before.parts[0].staves[0].presentation
    );
    assert!(!stack.can_undo());

    stack
        .execute(
            Command::SetTablatureConfig(SetTablatureConfigCmd {
                part_index: 0,
                staff_index: 0,
                config: Some(crate::TablatureConfig {
                    lines: 6,
                    tuning_midi: vec![40, 45, 50, 55, 59, 64],
                    capo: 0,
                }),
            }),
            &mut score,
        )
        .expect("tablature configuration should apply");
    stack
        .execute(
            Command::SetStaffPresentation(SetStaffPresentationCmd {
                part_index: 0,
                staff_index: 0,
                presentation: tab.clone(),
            }),
            &mut score,
        )
        .expect("staff presentation should apply");
    assert_eq!(stack.undo_key().as_deref(), Some("SetStaffPresentation"));
    assert_eq!(score.parts[0].staves[0].presentation, tab);
    stack
        .undo(&mut score)
        .expect("presentation undo should apply");
    assert_eq!(
        score.parts[0].staves[0].presentation.kind,
        StaffKind::Tablature
    );
    stack
        .redo(&mut score)
        .expect("presentation redo should apply");
    assert_eq!(
        score.parts[0].staves[0].presentation.kind,
        StaffKind::Tablature
    );
}

#[test]
fn set_instrument_definition_is_undoable_and_rejects_invalid_ranges() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let mut invalid = InstrumentDefinition::new("violin", "Violin");
    invalid.written_range = Some(InstrumentRange {
        lowest: 100,
        highest: 55,
    });
    let before = score.clone();
    assert!(
        stack
            .execute(
                Command::SetInstrumentDefinition(SetInstrumentDefinitionCmd {
                    part_index: 0,
                    definition: Some(invalid),
                }),
                &mut score,
            )
            .is_err()
    );
    assert_eq!(score.parts[0].instrument, before.parts[0].instrument);

    let mut definition = InstrumentDefinition::new("violin", "Violin");
    definition.short_name = "Vln.".to_string();
    definition.family = Some("strings".to_string());
    definition.written_range = Some(InstrumentRange {
        lowest: 55,
        highest: 103,
    });
    definition.sounding_range = definition.written_range;
    definition.default_clefs = vec![Clef::Treble];
    definition.midi_program = 40;
    let command = Command::SetInstrumentDefinition(SetInstrumentDefinitionCmd {
        part_index: 0,
        definition: Some(definition.clone()),
    });
    let json = serde_json::to_string(&command).expect("command should serialize");
    let decoded: Command = serde_json::from_str(&json).expect("command should deserialize");
    assert_eq!(command_key(&decoded), "SetInstrumentDefinition");
    stack
        .execute(decoded, &mut score)
        .expect("definition applies");
    assert_eq!(score.parts[0].instrument, Some(definition));
    stack.undo(&mut score).expect("definition undo applies");
    assert!(score.parts[0].instrument.is_none());
    stack.redo(&mut score).expect("definition redo applies");
    assert_eq!(
        score.parts[0]
            .instrument
            .as_ref()
            .map(|value| value.id.as_str()),
        Some("violin")
    );
}

#[test]
fn set_percussion_kit_is_undoable_and_rejects_invalid_entries() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let invalid = Command::SetPercussionKit(SetPercussionKitCmd {
        part_index: 0,
        instruments: vec![PercussionInstrument {
            id: "snare".to_string(),
            name: None,
            midi_unpitched: Some(38),
            staff_position: Some(33),
            notehead: None,
            preferred_voice: None,
            techniques: Vec::new(),
            midi_program: None,
        }],
    });
    assert!(stack.execute(invalid, &mut score).is_err());
    assert!(score.parts[0].percussion_instruments.is_empty());

    let kit = vec![PercussionInstrument {
        id: "snare".to_string(),
        name: Some("Acoustic Snare".to_string()),
        midi_unpitched: Some(38),
        staff_position: Some(0),
        notehead: Some(NoteHead::Cross),
        preferred_voice: Some(1),
        techniques: vec!["rim-shot".to_string()],
        midi_program: None,
    }];
    let command = Command::SetPercussionKit(SetPercussionKitCmd {
        part_index: 0,
        instruments: kit.clone(),
    });
    let json = serde_json::to_string(&command).expect("command serializes");
    let decoded: Command = serde_json::from_str(&json).expect("command deserializes");
    assert_eq!(command_key(&decoded), "SetPercussionKit");
    stack.execute(decoded, &mut score).expect("kit applies");
    assert_eq!(score.parts[0].percussion_instruments, kit);
    stack.undo(&mut score).expect("kit undo applies");
    assert!(score.parts[0].percussion_instruments.is_empty());
    stack.redo(&mut score).expect("kit redo applies");
    assert_eq!(score.parts[0].percussion_instruments, kit);
}

#[test]
fn set_measure_instrument_change_is_undoable_and_json_compatible() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let mut definition = InstrumentDefinition::new("clarinet-bb", "B-flat Clarinet");
    definition.transpose_semitones = -2;
    definition.midi_program = 71;
    let command = Command::SetMeasureInstrumentChange(SetMeasureInstrumentChangeCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 2,
        definition: Some(definition.clone()),
    });
    let json = serde_json::to_string(&command).expect("command should serialize");
    let decoded: Command = serde_json::from_str(&json).expect("command should deserialize");
    assert_eq!(command_key(&decoded), "SetMeasureInstrumentChange");
    stack.execute(decoded, &mut score).expect("change applies");
    assert_eq!(
        score.parts[0].staves[0].measures[2].instrument_change,
        Some(definition)
    );
    stack.undo(&mut score).expect("undo applies");
    assert!(
        score.parts[0].staves[0].measures[2]
            .instrument_change
            .is_none()
    );
}

#[test]
fn set_measure_tablature_change_is_undoable_and_uses_base_line_count() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let base = crate::TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    };
    score.parts[0].staves[0].tablature = Some(base.clone());
    let mut changed = base;
    changed.tuning_midi[0] = 38;
    changed.capo = 2;
    let command = Command::SetMeasureTablatureChange(SetMeasureTablatureChangeCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 2,
        config: Some(changed.clone()),
    });
    let json = serde_json::to_string(&command).expect("command serializes");
    let decoded: Command = serde_json::from_str(&json).expect("command deserializes");
    assert_eq!(command_key(&decoded), "SetMeasureTablatureChange");
    stack.execute(decoded, &mut score).expect("change applies");
    assert_eq!(
        score.parts[0].staves[0].tablature_at(1),
        score.parts[0].staves[0].tablature
    );
    assert_eq!(score.parts[0].staves[0].tablature_at(2), Some(changed));
    stack.undo(&mut score).expect("change undo applies");
    assert!(
        score.parts[0].staves[0].measures[2]
            .tablature_change
            .is_none()
    );

    let invalid = Command::SetMeasureTablatureChange(SetMeasureTablatureChangeCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 1,
        config: Some(crate::TablatureConfig {
            lines: 7,
            tuning_midi: vec![40, 45, 50, 55, 59, 64, 69],
            capo: 0,
        }),
    });
    assert!(stack.execute(invalid, &mut score).is_err());
}

#[test]
fn batch_execute_empty_is_noop() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    stack.batch_execute(vec![], &mut score).unwrap();
    assert!(!stack.can_undo());
}

// ── BatchCmd.label ────────────────────────────────────────────────────────

#[test]
fn batch_label_used_as_command_key() {
    let cmd = Command::Batch(BatchCmd {
        commands: vec![],
        label: Some("ApplyAI".to_string()),
    });
    assert_eq!(command_key(&cmd), "ApplyAI");
}

#[test]
fn batch_no_label_key_is_batch() {
    let cmd = Command::Batch(BatchCmd {
        commands: vec![],
        label: None,
    });
    assert_eq!(command_key(&cmd), "Batch");
}

#[test]
fn batch_label_survives_json_roundtrip() {
    let cmd = Command::Batch(BatchCmd {
        commands: vec![Command::SetTempo(SetTempoCmd { bpm: 120 })],
        label: Some("PasteSelection".to_string()),
    });
    let json = serde_json::to_string(&cmd).unwrap();
    let cmd2: Command = serde_json::from_str(&json).unwrap();
    assert_eq!(command_key(&cmd2), "PasteSelection");
}

#[test]
fn batch_label_in_undo_key() {
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    let cmd = Command::Batch(BatchCmd {
        commands: vec![Command::SetTempo(SetTempoCmd { bpm: 140 })],
        label: Some("ApplyAI".to_string()),
    });
    stack.execute(cmd, &mut score).unwrap();
    assert_eq!(stack.undo_key(), Some("ApplyAI".to_string()));
}

#[test]
fn undo_returns_change_hint() {
    use crate::model::change_hint::ChangeScope;
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    stack
        .execute(Command::SetTempo(SetTempoCmd { bpm: 200 }), &mut score)
        .unwrap();
    let hint = stack.undo(&mut score).unwrap();
    assert_eq!(hint.scope, ChangeScope::Global);
    assert!(hint.playback_dirty);
}

#[test]
fn redo_returns_change_hint() {
    use crate::model::change_hint::ChangeScope;
    let mut stack = CommandStack::new(50);
    let mut score = default_engine_score();
    stack
        .execute(Command::SetTempo(SetTempoCmd { bpm: 200 }), &mut score)
        .unwrap();
    stack.undo(&mut score).unwrap();
    let hint = stack.redo(&mut score).unwrap();
    assert_eq!(hint.scope, ChangeScope::Global);
    assert!(hint.playback_dirty);
}

// ── Feature A: ToggleSlur ─────────────────────────────────────────────

#[test]
fn toggle_slur_sets_start_and_end() {
    let mut score = default_engine_score();
    let cmd = Command::AddNote(AddNoteCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        position: 0,
        pitch: Some(Pitch::new(Step::C, 4)),
        duration: Duration::Quarter,
        dot_count: 0,
        is_rest: false,
        tuplet: None,
    });
    apply_command(&cmd, &mut score).unwrap();
    apply_command(
        &Command::AddNote(AddNoteCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            position: 1,
            pitch: Some(Pitch::new(Step::D, 4)),
            duration: Duration::Quarter,
            dot_count: 0,
            is_rest: false,
            tuplet: None,
        }),
        &mut score,
    )
    .unwrap();
    let start = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let end = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 1,
    };
    apply_command(
        &Command::ToggleSlur(ToggleSlurCmd {
            start: start.clone(),
            end: end.clone(),
        }),
        &mut score,
    )
    .unwrap();
    assert!(score.parts[0].staves[0].measures[0].voices[0][0].slur_start);
    assert!(score.parts[0].staves[0].measures[0].voices[0][1].slur_end);
    // toggle off
    apply_command(
        &Command::ToggleSlur(ToggleSlurCmd { start, end }),
        &mut score,
    )
    .unwrap();
    assert!(!score.parts[0].staves[0].measures[0].voices[0][0].slur_start);
    assert!(!score.parts[0].staves[0].measures[0].voices[0][1].slur_end);
}

// ── Feature B: AddStaff / DeleteStaff ────────────────────────────────

#[test]
fn add_staff_appends_staff_with_correct_measure_count() {
    let mut score = default_engine_score();
    let before = score.parts[0].staves.len();
    let measure_count = score.parts[0].staves[0].measures.len();
    apply_command(
        &Command::AddStaff(AddStaffCmd {
            part_index: 0,
            clef: Clef::Bass,
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].staves.len(), before + 1);
    let new_staff = score.parts[0].staves.last().unwrap();
    assert_eq!(new_staff.measures.len(), measure_count);
}

#[test]
fn add_staff_out_of_range_returns_err() {
    let mut score = default_engine_score();
    let result = apply_command(
        &Command::AddStaff(AddStaffCmd {
            part_index: 99,
            clef: Clef::Treble,
        }),
        &mut score,
    );
    assert!(result.is_err());
}

#[test]
fn delete_staff_removes_extra_staff() {
    let mut score = default_engine_score();
    apply_command(
        &Command::AddStaff(AddStaffCmd {
            part_index: 0,
            clef: Clef::Bass,
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].staves.len(), 2);
    apply_command(
        &Command::DeleteStaff(DeleteStaffCmd {
            part_index: 0,
            staff_index: 1,
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts[0].staves.len(), 1);
}

#[test]
fn delete_last_staff_returns_err() {
    let mut score = default_engine_score();
    assert_eq!(score.parts[0].staves.len(), 1);
    let result = apply_command(
        &Command::DeleteStaff(DeleteStaffCmd {
            part_index: 0,
            staff_index: 0,
        }),
        &mut score,
    );
    assert!(result.is_err());
}

// ── Feature D: SetTuplet ──────────────────────────────────────────────

#[test]
fn set_tuplet_assigns_and_clears() {
    use crate::model::notation::TupletInfo;
    let mut score = default_engine_score();
    apply_command(
        &Command::AddNote(AddNoteCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            position: 0,
            pitch: Some(Pitch::new(Step::C, 4)),
            duration: Duration::Quarter,
            dot_count: 0,
            is_rest: false,
            tuplet: None,
        }),
        &mut score,
    )
    .unwrap();
    let ti = TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    };
    apply_command(
        &Command::SetTuplet(SetTupletCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice_index: 0,
            note_index: 0,
            tuplet: Some(ti.clone()),
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].tuplet,
        Some(ti)
    );
    apply_command(
        &Command::SetTuplet(SetTupletCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice_index: 0,
            note_index: 0,
            tuplet: None,
        }),
        &mut score,
    )
    .unwrap();
    assert!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .tuplet
            .is_none()
    );
}

// ── Feature E: RespellScore ───────────────────────────────────────────

#[test]
fn respell_score_cmd_changes_all_pitches() {
    use crate::model::pitch::Step;
    let mut score = default_engine_score();
    apply_command(
        &Command::AddNote(AddNoteCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            position: 0,
            pitch: Some(Pitch::with_alter(Step::C, 4, 1)), // C#4
            duration: Duration::Quarter,
            dot_count: 0,
            is_rest: false,
            tuplet: None,
        }),
        &mut score,
    )
    .unwrap();
    apply_command(
        &Command::RespellScore(RespellScoreCmd { prefer_flat: true }),
        &mut score,
    )
    .unwrap();
    let pitch = &score.parts[0].staves[0].measures[0].voices[0][0].pitches[0];
    assert_eq!(pitch.step, Step::D);
    assert_eq!(pitch.alter, -1); // Db4
}

fn respell_fixture(measures: u32) -> Score {
    use crate::model::pitch::Step;
    let mut score = Score::new("Respell", 120, 4, 4, 0, measures);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::with_alter(Step::C, 4, 1), Duration::Whole)];
    }
    score
}

fn spelled(score: &Score, measure: usize) -> (crate::model::pitch::Step, i8) {
    let pitch = &score.parts[0].staves[0].measures[measure].voices[0][0].pitches[0];
    (pitch.step.clone(), pitch.alter)
}

#[test]
fn respell_staff_region_changes_only_the_selection_and_is_undoable() {
    use crate::model::pitch::Step;
    let mut score = respell_fixture(4);
    let mut stack = CommandStack::new(50);
    let command = Command::RespellStaffRegion(RespellStaffRegionCmd {
        part_index: 0,
        staff_index: 0,
        start_measure: 1,
        end_measure: 3,
        policy: RespellPolicy::Flat,
    });
    let json = serde_json::to_string(&command).expect("command serializes");
    assert!(json.contains("\"policy\":\"flat\""));
    let decoded: Command = serde_json::from_str(&json).expect("command deserializes");
    assert_eq!(command_key(&decoded), "RespellStaffRegion");
    assert_eq!(command_label(&decoded), "Respell Pitches (flat)");
    stack.execute(decoded, &mut score).expect("region respells");
    assert_eq!(spelled(&score, 0), (Step::C, 1));
    assert_eq!(spelled(&score, 1), (Step::D, -1));
    assert_eq!(spelled(&score, 2), (Step::D, -1));
    assert_eq!(spelled(&score, 3), (Step::C, 1));
    stack.undo(&mut score).expect("region respell undoes");
    assert!((0..4).all(|measure| spelled(&score, measure) == (Step::C, 1)));
    stack.redo(&mut score).expect("region respell redoes");
    assert_eq!(spelled(&score, 2), (Step::D, -1));
}

#[test]
fn respell_staff_region_keeps_ties_across_the_boundary_in_one_spelling() {
    use crate::model::pitch::Step;
    let mut score = respell_fixture(4);
    {
        let measures = &mut score.parts[0].staves[0].measures;
        measures[0].voices[0][0].tie_start = true;
        measures[1].voices[0][0].tie_end = true;
        measures[1].voices[0][0].tie_start = true;
        measures[2].voices[0][0].tie_end = true;
    }
    let changed = respell_staff_region(&mut score, 0, 0, 1, 2, RespellPolicy::Flat)
        .expect("tied region respells");
    assert_eq!(changed, (0, 2));
    assert_eq!(spelled(&score, 0), (Step::D, -1));
    assert_eq!(spelled(&score, 1), (Step::D, -1));
    assert_eq!(spelled(&score, 2), (Step::D, -1));
    assert_eq!(spelled(&score, 3), (Step::C, 1));
}

#[test]
fn respell_staff_region_follows_local_keys_and_skips_unpitched_notes() {
    use crate::model::notation::KeySignature;
    use crate::model::pitch::Step;
    let mut score = respell_fixture(4);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0][0].pitches[0] = Pitch::with_alter(Step::D, 4, -1);
    }
    score.parts[0].staves[0].measures[2].key_sig = Some(KeySignature {
        fifths: -3,
        mode: "major".into(),
    });
    score.parts[0].staves[0].measures[1].voices[0][0].is_unpitched = true;
    respell_staff_region(&mut score, 0, 0, 0, 4, RespellPolicy::Key).expect("key respell");
    assert_eq!(spelled(&score, 0), (Step::C, 1));
    assert_eq!(
        spelled(&score, 1),
        (Step::D, -1),
        "unpitched staff position is kept"
    );
    assert_eq!(spelled(&score, 2), (Step::D, -1));
    assert_eq!(spelled(&score, 3), (Step::D, -1));

    assert!(matches!(
        respell_staff_region(&mut score, 0, 0, 2, 2, RespellPolicy::Sharp),
        Err(Error::InvalidCommand(_))
    ));
    assert!(matches!(
        respell_staff_region(&mut score, 0, 5, 0, 1, RespellPolicy::Sharp),
        Err(Error::StaffNotFound(5))
    ));
    assert!(matches!(
        respell_staff_region(&mut score, 0, 0, 0, 5, RespellPolicy::Sharp),
        Err(Error::InvalidCommand(_))
    ));
}

#[test]
fn pickup_measure_length_limits_editing_and_survives_time_signature_changes() {
    use crate::model::score::MeasureLength;
    let mut score = Score::new("Pickup", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].actual_length = Some(MeasureLength {
        numerator: 1,
        denominator: 4,
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![Note::rest(Duration::Quarter)];
    assert!(validate(&score).is_valid());
    assert_eq!(
        crate::measure_beats_remaining(&score, 0, 0, 0, 0).expect("capacity"),
        0.0
    );
    let mut stack = CommandStack::new(50);
    stack
        .execute(
            Command::AddNote(AddNoteCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
                position: 0,
                pitch: Some(Pitch::new(Step::G, 4)),
                duration: Duration::Quarter,
                dot_count: 0,
                is_rest: false,
                tuplet: None,
            }),
            &mut score,
        )
        .expect("note fits the pickup after trimming");
    let pickup = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(pickup.len(), 1);
    assert!(!pickup[0].is_rest);

    stack
        .execute(
            Command::SetTimeSignature(SetTimeSignatureCmd {
                numerator: 3,
                denominator: 4,
            }),
            &mut score,
        )
        .expect("time signature changes");
    let beats: f64 = score.parts[0].staves[0].measures[0].voices[0]
        .iter()
        .map(|note| note.beats())
        .sum();
    assert!((beats - 1.0).abs() < 1e-9, "the pickup keeps one beat");

    score.parts[0].staves[0].measures[1].actual_length = Some(MeasureLength {
        numerator: 0,
        denominator: 4,
    });
    assert!(validate(&score).errors.iter().any(|error| matches!(
        error,
        crate::ValidationError::InvalidMeasureLength { measure: 1, .. }
    )));
}

#[test]
fn set_lyric_addresses_verses_without_touching_verse_one() {
    use crate::model::notation::VerseLyric;
    let mut score = Score::new("Verses", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    let lyric = |text: &str| Lyric {
        placement_above: None,
        text: text.into(),
        syllabic: "single".into(),
        extend: false,
    };
    let set = |verse: Option<u8>, text: Option<&str>| {
        Command::SetLyric(SetLyricCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index: 0,
            lyric: text.map(lyric),
            verse,
        })
    };
    let mut stack = CommandStack::new(50);
    stack
        .execute(set(None, Some("one")), &mut score)
        .expect("verse 1");
    stack
        .execute(set(Some(3), Some("three")), &mut score)
        .expect("verse 3");
    stack
        .execute(set(Some(2), Some("two")), &mut score)
        .expect("verse 2");
    stack
        .execute(set(Some(2), Some("TWO")), &mut score)
        .expect("replace verse 2");
    let note = |score: &Score| score.parts[0].staves[0].measures[0].voices[0][0].clone();
    assert_eq!(note(&score).lyric, Some(lyric("one")));
    assert_eq!(
        note(&score).additional_lyrics,
        vec![
            VerseLyric {
                verse: 2,
                lyric: lyric("TWO")
            },
            VerseLyric {
                verse: 3,
                lyric: lyric("three")
            }
        ]
    );
    stack
        .execute(set(Some(3), None), &mut score)
        .expect("clear verse 3");
    assert_eq!(note(&score).additional_lyrics.len(), 1);
    stack.undo(&mut score).expect("clear undoes");
    assert_eq!(note(&score).additional_lyrics.len(), 2);

    // Legacy JSON without `verse` still targets verse 1.
    let current = serde_json::to_string(&set(None, None)).expect("SetLyric serializes");
    assert!(current.contains("\"verse\":null"));
    let legacy: Command = serde_json::from_str(&current.replace(",\"verse\":null", ""))
        .expect("legacy SetLyric JSON");
    stack
        .execute(legacy, &mut score)
        .expect("legacy clears verse 1");
    assert_eq!(note(&score).lyric, None);
    assert_eq!(note(&score).additional_lyrics.len(), 2);

    assert!(matches!(
        apply_command(&set(Some(0), Some("zero")), &mut score),
        Err(Error::InvalidCommand(_))
    ));
    assert!(matches!(
        apply_command(&set(Some(33), Some("too far")), &mut score),
        Err(Error::InvalidCommand(_))
    ));
    score.parts[0].staves[0].measures[0].voices[0][0]
        .additional_lyrics
        .push(VerseLyric {
            verse: 2,
            lyric: lyric("duplicate"),
        });
    assert!(validate(&score).errors.iter().any(|error| matches!(
        error,
        crate::ValidationError::InvalidLyricVerse { verse: 2, .. }
    )));
}

#[test]
fn lyric_side_is_preserved_through_edit_undo_and_redo() {
    let mut score = Score::new("Lyrics", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    let lyric = Lyric {
        placement_above: Some(true),
        text: "above".into(),
        syllabic: "single".into(),
        extend: false,
    };
    let command = Command::SetLyric(SetLyricCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        note_index: 0,
        lyric: Some(lyric.clone()),
        verse: Some(2),
    });
    let mut stack = CommandStack::new(10);
    stack.execute(command, &mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].additional_lyrics[0].lyric,
        lyric
    );
    stack.undo(&mut score).unwrap();
    assert!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .additional_lyrics
            .is_empty()
    );
    stack.redo(&mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].additional_lyrics[0].lyric,
        lyric
    );
}

#[test]
fn cycle_enharmonic_spelling_targets_one_chord_member_and_undoes() {
    let mut score = Score::new("Enharmonic", 120, 4, 4, 0, 1);
    let mut chord = Note::new(Pitch::with_alter(Step::C, 4, 1), Duration::Whole);
    chord.pitches.push(Pitch::with_alter(Step::G, 4, 1));
    score.parts[0].staves[0].measures[0].voices[0] = vec![chord];
    let mut stack = CommandStack::new(50);
    let command = Command::CycleEnharmonicSpelling(CycleEnharmonicSpellingCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        note_index: 0,
        pitch_index: Some(1),
    });
    let json = serde_json::to_string(&command).expect("command serializes");
    let decoded: Command = serde_json::from_str(&json).expect("command deserializes");
    assert_eq!(command_key(&decoded), "CycleEnharmonicSpelling");
    stack.execute(decoded, &mut score).expect("spelling cycles");
    let pitches = |score: &Score| {
        score.parts[0].staves[0].measures[0].voices[0][0]
            .pitches
            .clone()
    };
    assert_eq!(
        pitches(&score),
        vec![
            Pitch::with_alter(Step::C, 4, 1),
            Pitch::with_alter(Step::A, 4, -1)
        ]
    );
    stack.undo(&mut score).expect("spelling undoes");
    assert_eq!(pitches(&score)[1], Pitch::with_alter(Step::G, 4, 1));

    let mut rest_score = Score::new("Rest", 120, 4, 4, 0, 1);
    rest_score.parts[0].staves[0].measures[0].voices[0] = vec![Note::rest(Duration::Whole)];
    assert!(matches!(
        apply_command(&command, &mut rest_score),
        Err(Error::InvalidCommand(_))
    ));
}

#[test]
fn resequence_rehearsal_marks_continues_the_first_sequence() {
    let mut score = Score::new("Marks", 120, 4, 4, 0, 30);
    let mut stack = CommandStack::new(50);
    for (index, text) in [(0, "A"), (4, "C"), (9, "C"), (12, "Q")] {
        for_each_measure_at(&mut score, index, |measure| {
            measure.rehearsal = Some(text.into())
        });
    }
    let command = Command::ResequenceRehearsalMarks(ResequenceRehearsalMarksCmd::default());
    let json = serde_json::to_string(&command).expect("command serializes");
    let decoded: Command = serde_json::from_str(&json).expect("command deserializes");
    assert_eq!(command_key(&decoded), "ResequenceRehearsalMarks");
    stack
        .execute(decoded, &mut score)
        .expect("marks resequence");
    let marks = |score: &Score| -> Vec<Option<String>> {
        [0, 4, 9, 12]
            .iter()
            .map(|&index| score.parts[0].staves[0].measures[index].rehearsal.clone())
            .collect()
    };
    assert_eq!(
        marks(&score),
        ["A", "B", "C", "D"].map(|text| Some(text.to_string()))
    );
    stack.undo(&mut score).expect("resequence undoes");
    assert_eq!(marks(&score)[1].as_deref(), Some("C"));

    let sequence = RehearsalSequence::detect("Z", 1).expect("letters");
    assert_eq!(sequence.nth(1, 1), "AA");
    assert_eq!(sequence.nth(2, 1), "AB");
    let lower = RehearsalSequence::detect("y", 1).expect("lower letters");
    assert_eq!(lower.nth(2, 1), "aa");
    assert_eq!(
        RehearsalSequence::detect("7", 3)
            .expect("numbers")
            .nth(2, 9),
        "9"
    );
    assert_eq!(
        RehearsalSequence::detect("5", 5)
            .expect("measure numbers")
            .nth(3, 17),
        "17"
    );
    assert!(RehearsalSequence::detect("Intro", 1).is_none());

    for_each_measure_at(&mut score, 0, |measure| {
        measure.rehearsal = Some("Intro".into())
    });
    assert!(matches!(
        apply_command(&command, &mut score),
        Err(Error::InvalidCommand(_))
    ));
}

#[test]
fn system_break_interval_replaces_line_breaks_only() {
    let mut score = Score::new("Breaks", 120, 4, 4, 0, 10);
    score.parts[0].staves[0].measures[1].system_break = true;
    score.parts[0].staves[0].measures[2].page_break = true;
    apply_command(
        &Command::SetSystemBreakInterval(SetSystemBreakIntervalCmd {
            interval: 4,
            start_measure: None,
            end_measure: None,
        }),
        &mut score,
    )
    .expect("breaks every four measures");
    let breaks: Vec<usize> = score.parts[0].staves[0]
        .measures
        .iter()
        .enumerate()
        .filter(|(_, measure)| measure.system_break)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(breaks, vec![3, 7]);
    assert!(score.parts[0].staves[0].measures[2].page_break);

    let mut exact = Score::new("Exact", 120, 4, 4, 0, 8);
    apply_command(
        &Command::SetSystemBreakInterval(SetSystemBreakIntervalCmd {
            interval: 4,
            start_measure: None,
            end_measure: None,
        }),
        &mut exact,
    )
    .expect("no break after the final measure");
    assert!(!exact.parts[0].staves[0].measures[7].system_break);
    assert!(exact.parts[0].staves[0].measures[3].system_break);

    apply_command(
        &Command::SetSystemBreakInterval(SetSystemBreakIntervalCmd {
            interval: 0,
            start_measure: Some(0),
            end_measure: Some(6),
        }),
        &mut score,
    )
    .expect("breaks removed in range");
    assert!(!score.parts[0].staves[0].measures[3].system_break);
    assert!(score.parts[0].staves[0].measures[7].system_break);
    assert!(matches!(
        apply_command(
            &Command::SetSystemBreakInterval(SetSystemBreakIntervalCmd {
                interval: 2,
                start_measure: Some(4),
                end_measure: Some(11),
            }),
            &mut score,
        ),
        Err(Error::InvalidCommand(_))
    ));
}

#[test]
fn remove_trailing_empty_measures_keeps_content_and_final_barline() {
    let mut score = Score::new("Trailing", 120, 4, 4, 0, 6);
    let mut stack = CommandStack::new(50);
    score.parts[0].staves[0].measures[1].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    score.parts[0].staves[0].measures[5].barline_right = Barline::Final;
    let mut fermata_rest = Note::rest(Duration::Whole);
    fermata_rest.articulations = vec![Articulation::Fermata];
    score.parts[0].staves[0].measures[3].voices[0] = vec![fermata_rest];
    stack
        .execute(
            Command::RemoveTrailingEmptyMeasures(RemoveTrailingEmptyMeasuresCmd {}),
            &mut score,
        )
        .expect("trailing measures removed");
    let staff = &score.parts[0].staves[0];
    assert_eq!(staff.measures.len(), 4, "a rest with a fermata is content");
    assert!(matches!(staff.measures[3].barline_right, Barline::Final));
    assert_eq!(staff.measures[3].number, 4);
    stack.undo(&mut score).expect("removal undoes");
    assert_eq!(score.parts[0].staves[0].measures.len(), 6);

    let mut empty = Score::new("Empty", 120, 4, 4, 0, 3);
    apply_command(
        &Command::RemoveTrailingEmptyMeasures(RemoveTrailingEmptyMeasuresCmd {}),
        &mut empty,
    )
    .expect("empty score keeps one measure");
    assert_eq!(empty.parts[0].staves[0].measures.len(), 1);
}

#[test]
fn typed_spanner_commands_are_atomic_and_undoable() {
    use crate::model::score::{NotationSpanner, NotationSpannerKind};

    let mut score = default_engine_score();
    let address = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let spanner = NotationSpanner {
        id: "slur-1".to_string(),
        kind: NotationSpannerKind::Slur,
        start: address.clone(),
        end: address,
        number: Some(1),
        line_type: Some("dashed".to_string()),
        text: None,
        placement: Some("above".to_string()),
        ottava_size: None,
        ottava_type: None,
        end_offset: None,
        start_offset: None,
        start_type: None,
        end_type: None,
    };
    let mut stack = CommandStack::new(8);
    stack
        .execute(Command::AddSpanner(AddSpannerCmd { spanner }), &mut score)
        .unwrap();
    assert_eq!(score.spanners.len(), 1);
    assert_eq!(stack.undo_key().as_deref(), Some("AddSpanner"));

    let before_duplicate = score.clone();
    let duplicate = score.spanners[0].clone();
    assert!(
        stack
            .execute(
                Command::AddSpanner(AddSpannerCmd { spanner: duplicate }),
                &mut score,
            )
            .is_err()
    );
    assert_eq!(score.spanners, before_duplicate.spanners);

    let mut updated = score.spanners[0].clone();
    updated.number = Some(2);
    stack
        .execute(
            Command::UpdateSpanner(UpdateSpannerCmd { spanner: updated }),
            &mut score,
        )
        .unwrap();
    assert_eq!(score.spanners[0].number, Some(2));
    stack.undo(&mut score).unwrap();
    assert_eq!(score.spanners[0].number, Some(1));
    stack.redo(&mut score).unwrap();
    assert_eq!(score.spanners[0].number, Some(2));

    stack
        .execute(
            Command::RemoveSpanner(RemoveSpannerCmd {
                id: "slur-1".to_string(),
            }),
            &mut score,
        )
        .unwrap();
    assert!(score.spanners.is_empty());
    stack.undo(&mut score).unwrap();
    assert_eq!(score.spanners.len(), 1);
}

#[test]
fn string_quartet_linked_views_roundtrip_and_undo_redo_as_one_contract() {
    let mut score = Score::template(ScoreTemplate::StringQuartet);
    let mut stack = CommandStack::new(16);
    for (part, id, name) in [
        (0, "violin-1", "Violin I"),
        (1, "violin-2", "Violin II"),
        (2, "viola", "Viola"),
        (3, "cello", "Cello"),
    ] {
        stack
            .execute(
                Command::UpsertScoreView(UpsertScoreViewCmd {
                    view: ScoreView::linked_part(id, name, part),
                }),
                &mut score,
            )
            .expect("linked part view applies");
    }
    assert_eq!(score.parts.len(), 4);
    assert_eq!(score.views.len(), 4);
    for (part, view) in score.views.iter().enumerate() {
        assert_eq!(view.parts, vec![part]);
        assert_eq!(score.resolve_view(&view.id).unwrap().parts.len(), 1);
    }

    let restored: Score =
        serde_json::from_str(&serde_json::to_string(&score).expect("quartet score serializes"))
            .expect("quartet score deserializes");
    assert_eq!(restored.views, score.views);

    for _ in 0..4 {
        stack.undo(&mut score).expect("view undo applies");
    }
    assert!(score.views.is_empty());
    for _ in 0..4 {
        stack.redo(&mut score).expect("view redo applies");
    }
    assert_eq!(score.views, restored.views);
}

#[test]
fn staff_presentation_and_meter_commands_refuse_values_the_score_cannot_hold() {
    let presentation = |edit: &dyn Fn(&mut StaffPresentation)| {
        let mut presentation = StaffPresentation::default();
        edit(&mut presentation);
        let mut score = Score::new("Staff", 120, 4, 4, 0, 1);
        let before = serde_json::to_value(&score).unwrap();
        let cmd = SetStaffPresentationCmd {
            part_index: 0,
            staff_index: 0,
            presentation,
        };
        let error = apply_set_staff_presentation(&cmd, &mut score).unwrap_err();
        assert_eq!(serde_json::to_value(&score).unwrap(), before);
        error.to_string()
    };
    assert!(presentation(&|p| p.lines = 0).contains("line count 0 is outside 1..=64"));
    assert!(presentation(&|p| p.lines = 65).contains("line count 65"));
    for distance in [f32::NAN, 0.05, 17.0] {
        assert!(
            presentation(&|p| p.line_distance = distance).contains("line distance"),
            "{distance}"
        );
    }
    assert!(
        presentation(&|p| p.kind = StaffKind::Tablature)
            .contains("requires a tablature configuration")
    );

    let mut score = Score::new("Meter", 120, 4, 4, 0, 1);
    for (numerator, denominator, message) in [
        (0, 4, "must be > 0"),
        (3, 0, "must be > 0"),
        (3, 3, "invalid time signature denominator: 3"),
        (3, 64, "invalid time signature denominator: 64"),
    ] {
        let cmd = SetTimeSignatureCmd {
            numerator,
            denominator,
        };
        let error = apply_set_time_signature(&cmd, &mut score).unwrap_err();
        assert!(
            error.to_string().contains(message),
            "{numerator}/{denominator}"
        );
    }
    assert_eq!(score.settings.time_signature.numerator, 4);
}

/// Tablature, kit and instrument declarations are checked before any staff changes, and
/// each refusal names the value that is out of range.
#[test]
fn instrument_declarations_refuse_out_of_range_values() {
    let tab = |lines: u8, tuning: Vec<i16>| TablatureConfig {
        lines,
        tuning_midi: tuning,
        capo: 0,
    };
    let message = |result: Result<(), Error>| result.unwrap_err().to_string();
    assert!(validate_tablature_config(&tab(6, vec![40, 45, 50, 55, 59, 64])).is_ok());
    assert!(message(validate_tablature_config(&tab(0, vec![]))).contains("line count 0"));
    assert!(
        message(validate_tablature_config(&tab(2, vec![40, 45, 50])))
            .contains("3 tunings for 2 lines")
    );
    assert!(message(validate_tablature_config(&tab(1, vec![128]))).contains("MIDI 128 is outside"));

    let kit = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut value = serde_json::json!([{"id": "snare"}, {"id": "kick"}]);
        edit(&mut value);
        let kit: Vec<PercussionInstrument> = serde_json::from_value(value).unwrap();
        validate_percussion_kit(&kit)
    };
    assert!(kit(&|_| {}).is_ok());
    type KitEdit<'a> = &'a dyn Fn(&mut serde_json::Value);
    let cases: [(&str, KitEdit); 5] = [
        ("must not be empty", &|v| v[0]["id"] = " ".into()),
        ("'kick' is duplicated", &|v| v[0]["id"] = "kick".into()),
        ("position 40 is outside", &|v| {
            v[1]["staff_position"] = 40.into()
        }),
        ("voice 5 is outside", &|v| {
            v[1]["preferred_voice"] = 5.into()
        }),
        ("techniques must be non-empty", &|v| {
            v[1]["techniques"] = serde_json::json!(["rim", ""])
        }),
    ];
    for (expected, edit) in cases {
        assert!(message(kit(edit)).contains(expected), "{expected}");
    }

    let instrument = |edit: &dyn Fn(&mut InstrumentDefinition)| {
        let mut definition = InstrumentDefinition::new("violin", "Violin");
        edit(&mut definition);
        validate_instrument_definition(&definition)
    };
    assert!(instrument(&|_| {}).is_ok());
    type InstrumentEdit<'a> = &'a dyn Fn(&mut InstrumentDefinition);
    let cases: [(&str, InstrumentEdit); 4] = [
        ("id must not be empty", &|d| d.id.clear()),
        ("staff count 0", &|d| d.staff_count = 0),
        ("MIDI channel 16", &|d| d.midi_channel = 16),
        (
            "sounding range has lowest MIDI note 80 above highest 60",
            &|d| {
                d.sounding_range = Some(InstrumentRange {
                    lowest: 80,
                    highest: 60,
                })
            },
        ),
    ];
    for (expected, edit) in cases {
        assert!(message(instrument(edit)).contains(expected), "{expected}");
    }
}

#[test]
fn score_view_refusals_name_the_defect() {
    use crate::model::score::{ViewStaffKindOverride, ViewStaffRef};

    let mut score = Score::template(ScoreTemplate::StringQuartet);
    let measures = score.measure_count();
    let base = ScoreView::linked_part("viola", "Viola", 2);
    type Edit = Box<dyn Fn(&mut ScoreView)>;
    let viola = ViewStaffRef { part: 2, staff: 0 };
    let cases: Vec<(&str, Edit)> = vec![
        ("must not be empty", Box::new(|v| v.name = " ".into())),
        ("at least one part", Box::new(|v| v.parts.clear())),
        ("more than once", Box::new(|v| v.parts.push(2))),
        (
            "measures per row",
            Box::new(|v| v.layout.measures_per_row = Some(0)),
        ),
        (
            "Staff",
            Box::new(|v| {
                v.layout
                    .hidden_staves
                    .push(ViewStaffRef { part: 2, staff: 9 })
            }),
        ),
        (
            "Part",
            Box::new(|v| {
                v.layout
                    .hidden_staves
                    .push(ViewStaffRef { part: 9, staff: 0 })
            }),
        ),
        (
            "at most once",
            Box::new(move |v| {
                for kind in [StaffKind::Standard, StaffKind::Standard] {
                    v.staff_kind_overrides
                        .push(ViewStaffKindOverride { staff: viola, kind });
                }
            }),
        ),
        (
            "outside its selected parts",
            Box::new(|v| {
                v.staff_kind_overrides.push(ViewStaffKindOverride {
                    staff: ViewStaffRef { part: 0, staff: 0 },
                    kind: StaffKind::Standard,
                })
            }),
        ),
        (
            "is out of range",
            Box::new(move |v| v.layout.page_breaks.push(measures)),
        ),
        (
            "non-empty key",
            Box::new(|v| v.layout.style_overrides.push((" ".into(), "1".into()))),
        ),
        (
            "at most 4096 bytes",
            Box::new(|v| {
                v.layout
                    .style_overrides
                    .push(("staff-space".into(), "x".repeat(4097)))
            }),
        ),
    ];
    let original = score.clone();
    for (defect, edit) in cases {
        let mut view = base.clone();
        edit(&mut view);
        let error = apply_command(
            &Command::UpsertScoreView(UpsertScoreViewCmd { view }),
            &mut score,
        )
        .unwrap_err();
        assert!(
            format!("{error:?} {error}").contains(defect),
            "{defect}: {error}"
        );
        assert_eq!(score.views, original.views, "{defect}");
    }
}

#[test]
fn linked_view_rejects_invalid_projection_and_keeps_the_source_intact() {
    use crate::model::score::{ViewStaffKindOverride, ViewStaffRef, ViewStyleProperty};

    let mut score = Score::template(ScoreTemplate::StringQuartet);
    let original = score.clone();
    let original_parts = serde_json::to_value(&score.parts).unwrap();
    let base = ScoreView::linked_part("viola", "Viola", 2);
    let mut invalid = base.clone();
    invalid.parts.push(2);
    assert!(
        apply_command(
            &Command::UpsertScoreView(UpsertScoreViewCmd { view: invalid }),
            &mut score
        )
        .is_err()
    );
    let mut invalid = base.clone();
    invalid
        .layout
        .hidden_staves
        .push(ViewStaffRef { part: 1, staff: 0 });
    assert!(
        apply_command(
            &Command::UpsertScoreView(UpsertScoreViewCmd { view: invalid }),
            &mut score
        )
        .is_err()
    );
    let mut invalid = base.clone();
    invalid.staff_kind_overrides.push(ViewStaffKindOverride {
        staff: ViewStaffRef { part: 2, staff: 0 },
        kind: StaffKind::Tablature,
    });
    assert!(
        apply_command(
            &Command::UpsertScoreView(UpsertScoreViewCmd { view: invalid }),
            &mut score
        )
        .is_err()
    );
    let mut invalid = base.clone();
    invalid
        .layout
        .typed_style_overrides
        .push(ViewStyleOverride {
            property: ViewStyleProperty::StaffSpace,
            value: f32::NAN,
        });
    assert!(
        apply_command(
            &Command::UpsertScoreView(UpsertScoreViewCmd { view: invalid }),
            &mut score
        )
        .is_err()
    );
    assert_eq!(score.views, original.views);
    assert_eq!(serde_json::to_value(&score.parts).unwrap(), original_parts);

    let mut view = base;
    view.parts = vec![2, 0];
    view.layout
        .hidden_staves
        .push(ViewStaffRef { part: 0, staff: 0 });
    view.layout.typed_style_overrides.push(ViewStyleOverride {
        property: ViewStyleProperty::StaffSpace,
        value: 1.25,
    });
    view.staff_kind_overrides.push(ViewStaffKindOverride {
        staff: ViewStaffRef { part: 2, staff: 0 },
        kind: StaffKind::Percussion,
    });
    let mut stack = CommandStack::new(4);
    stack
        .execute(
            Command::UpsertScoreView(UpsertScoreViewCmd { view }),
            &mut score,
        )
        .expect("valid linked projection applies");
    let projected = score.resolve_view("viola").expect("view resolves");
    assert_eq!(projected.parts.len(), 2);
    assert_eq!(projected.parts[0].name, original.parts[2].name);
    assert_eq!(projected.parts[1].name, original.parts[0].name);
    assert_eq!(
        projected.parts[0].staves[0].presentation.kind,
        StaffKind::Percussion
    );
    assert_eq!(projected.views[0].layout.hidden_staves[0].part, 1);
    assert_eq!(projected.views[0].layout.resolved_style().staff_space, 1.25);
    assert_eq!(serde_json::to_value(&score.parts).unwrap(), original_parts);
    stack.undo(&mut score).expect("view creation is undoable");
    assert!(score.views.is_empty());
}

#[test]
fn template_score_edit_session_keeps_global_and_measure_marks_in_sync() {
    let mut score = Score::default();
    apply_command(
        &Command::NewScore(NewScoreCmd {
            title: "Quartet rehearsal".into(),
            composer: "Composer".into(),
            tempo_bpm: 96,
            time_numerator: 3,
            time_denominator: 4,
            key_fifths: 2,
            measure_count: 2,
            template: Some(ScoreTemplate::StringQuartet),
        }),
        &mut score,
    )
    .unwrap();
    assert_eq!(score.parts.len(), 4);
    assert_eq!(score.parts[3].staves[0].measures.len(), 2);
    assert_eq!(score.metadata.composer, "Composer");
    for command in [
        Command::SetKeySignature(SetKeySignatureCmd { fifths: -1 }),
        Command::SetRehearsalMark(SetRehearsalMarkCmd {
            measure_index: 0,
            text: Some("A".into()),
        }),
        Command::SetNavigationMark(SetNavigationMarkCmd {
            measure_index: 1,
            mark: Some("Fine".into()),
        }),
        Command::SetSystemBreak(SetSystemBreakCmd {
            measure_index: 1,
            value: true,
        }),
        Command::SetPageBreak(SetPageBreakCmd {
            measure_index: 1,
            value: true,
        }),
    ] {
        apply_command(&command, &mut score).unwrap();
    }
    assert_eq!(score.settings.key_signature.fifths, -1);
    for part in &score.parts {
        let measures = &part.staves[0].measures;
        assert_eq!(measures[0].rehearsal.as_deref(), Some("A"));
        assert_eq!(measures[1].navigation.as_deref(), Some("Fine"));
        assert!(measures[1].system_break);
        assert!(measures[1].page_break);
    }
}

#[test]
fn section_break_is_atomic_undoable_and_synced_across_staves() {
    let mut score = Score::template(ScoreTemplate::Piano);
    let original = score.clone();
    let mut stack = CommandStack::new(4);
    stack
        .execute(
            Command::SetSectionBreak(SetSectionBreakCmd {
                measure_index: 2,
                value: true,
            }),
            &mut score,
        )
        .expect("section break applies");
    assert!(
        score
            .parts
            .iter()
            .flat_map(|part| part.staves.iter())
            .all(|staff| staff.measures[2].section_break)
    );
    stack.undo(&mut score).expect("section break undoes");
    assert_eq!(
        serde_json::to_value(&score).unwrap(),
        serde_json::to_value(&original).unwrap()
    );

    assert!(
        stack
            .execute(
                Command::SetSectionBreak(SetSectionBreakCmd {
                    measure_index: 99,
                    value: true,
                }),
                &mut score,
            )
            .is_err()
    );
    assert_eq!(
        serde_json::to_value(&score).unwrap(),
        serde_json::to_value(&original).unwrap()
    );
}

#[test]
fn hidden_articulations_are_undoable_and_remap_when_toggled() {
    let mut score = Score::new("Visibility", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    let old = serde_json::to_value(&note).unwrap();
    assert!(old.get("hidden_articulations").is_none());
    assert!(
        serde_json::from_value::<Note>(old)
            .unwrap()
            .hidden_articulations
            .is_empty()
    );
    assert!(Note::rest(Duration::Whole).hidden_articulations.is_empty());
    note.articulations = vec![Articulation::Tenuto, Articulation::Staccato];
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let mut stack = CommandStack::new(4);
    let command = SetHiddenArticulationsCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        voice: 0,
        note_index: 0,
        hidden: vec![1],
    };
    stack
        .execute(Command::SetHiddenArticulations(command.clone()), &mut score)
        .unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].hidden_articulations,
        vec![1]
    );
    stack.undo(&mut score).unwrap();
    assert!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .hidden_articulations
            .is_empty()
    );
    stack.redo(&mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].hidden_articulations,
        vec![1]
    );
    apply_command(
        &Command::ToggleArticulation(ToggleArticulationCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index: 0,
            articulation: Articulation::Tenuto,
        }),
        &mut score,
    )
    .unwrap();
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.hidden_articulations, vec![0]);
    assert!(note.visible_articulations().next().is_none());
    let invalid = SetHiddenArticulationsCmd {
        hidden: vec![2],
        ..command
    };
    assert!(apply_command(&Command::SetHiddenArticulations(invalid), &mut score).is_err());
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].hidden_articulations,
        vec![0]
    );
}

#[test]
fn dynamic_placement_is_backward_compatible_and_undoable() {
    let mut score = Score::new("Dynamic", 120, 4, 4, 0, 1);
    let note = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    let old = serde_json::to_value(&note).unwrap();
    assert!(old.get("dynamic_above").is_none());
    assert!(
        serde_json::from_value::<Note>(old)
            .unwrap()
            .dynamic_above
            .is_none()
    );
    assert!(Note::rest(Duration::Whole).dynamic_above.is_none());
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let mut stack = CommandStack::new(4);
    stack
        .execute(
            Command::SetDynamicPlacement(SetDynamicPlacementCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
                note_index: 0,
                above: Some(true),
            }),
            &mut score,
        )
        .unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].dynamic_above,
        Some(true)
    );
    stack.undo(&mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].dynamic_above,
        None
    );
    stack.redo(&mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].dynamic_above,
        Some(true)
    );
}

#[test]
fn tuplet_display_is_backward_compatible_and_undoable() {
    let mut score = Score::new("Tuplet", 120, 4, 4, 0, 1);
    let note = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    let old = serde_json::to_value(&note).unwrap();
    assert!(old.get("tuplet_display").is_none());
    assert!(
        serde_json::from_value::<Note>(old)
            .unwrap()
            .tuplet_display
            .is_none()
    );
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let display = super::super::notation::TupletDisplay {
        bracket: Some(false),
        number: super::super::notation::TupletNumberDisplay::None,
        above: Some(true),
    };
    let mut stack = CommandStack::new(4);
    stack
        .execute(
            Command::SetTupletDisplay(SetTupletDisplayCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice_index: 0,
                note_index: 0,
                display: Some(display.clone()),
            }),
            &mut score,
        )
        .unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].tuplet_display,
        Some(display.clone())
    );
    stack.undo(&mut score).unwrap();
    assert!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .tuplet_display
            .is_none()
    );
    stack.redo(&mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].tuplet_display,
        Some(display)
    );
}

#[test]
fn arpeggio_group_is_backward_compatible_and_undoable() {
    let mut score = Score::new("Roll", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    note.arpeggiate = Some(true);
    let old_json = serde_json::to_value(&note).unwrap();
    assert!(old_json.get("arpeggio_number").is_none());
    assert_eq!(
        serde_json::from_value::<Note>(old_json)
            .unwrap()
            .arpeggio_number,
        None
    );
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let mut stack = CommandStack::new(4);
    stack
        .execute(
            Command::SetArpeggioNumber(SetArpeggioNumberCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice_index: 0,
                note_index: 0,
                number: Some(2),
            }),
            &mut score,
        )
        .unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].arpeggio_number,
        Some(2)
    );
    stack.undo(&mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].arpeggio_number,
        None
    );
    stack.redo(&mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].arpeggio_number,
        Some(2)
    );
    stack
        .execute(
            Command::SetArpeggio(SetArpeggioCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice_index: 0,
                note_index: 0,
                direction: None,
            }),
            &mut score,
        )
        .unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].arpeggio_number,
        None
    );
}

#[test]
fn notation_editing_session_keeps_score_valid_and_undoes_atomically() {
    let mut score = Score::new("Notation session", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = (0..4)
        .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
        .collect();
    let original = serde_json::to_value(&score).unwrap();
    let mut stack = CommandStack::new(16);
    let edits = [
        (
            Command::AddPitch(AddPitchCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
                note_index: 0,
                pitch: Pitch::new(Step::E, 4),
            }),
            "Add Pitch",
            "AddPitch",
        ),
        (
            Command::SetArpeggio(SetArpeggioCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice_index: 0,
                note_index: 0,
                direction: Some(true),
            }),
            "Set Arpeggio",
            "SetArpeggio",
        ),
        (
            Command::SetStem(SetStemCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice_index: 0,
                note_index: 0,
                stem_up: Some(true),
            }),
            "Set Stem",
            "SetStem",
        ),
        (
            Command::SetDynamic(SetDynamicCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
                note_index: 0,
                dynamic: Some(Dynamic::Mf),
            }),
            "Set Dynamic",
            "SetDynamic",
        ),
        (
            Command::ToggleArticulation(ToggleArticulationCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
                note_index: 1,
                articulation: Articulation::Staccato,
            }),
            "Toggle Articulation",
            "ToggleArticulation",
        ),
        (
            Command::ToggleTie(ToggleTieCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
                note_index: 1,
            }),
            "Toggle Tie",
            "ToggleTie",
        ),
        (
            Command::AddHairpin(AddHairpinCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
                start_note_idx: 0,
                end_note_idx: 3,
                kind: HairpinKind::Crescendo,
            }),
            "Add Hairpin",
            "AddHairpin",
        ),
        (
            Command::AddPedal(AddPedalCmd {
                part_index: 0,
                staff_index: 0,
                measure_index: 0,
                voice: 0,
                start_note_idx: 0,
                end_note_idx: 3,
            }),
            "Add Pedal",
            "AddPedal",
        ),
        (
            Command::SetBarline(SetBarlineCmd {
                measure_index: 0,
                side: "right".into(),
                barline: Barline::Double,
            }),
            "Set Barline",
            "SetBarline",
        ),
    ];
    for (command, label, key) in edits {
        stack.execute(command, &mut score).unwrap();
        assert_eq!(stack.undo_label().as_deref(), Some(label));
        assert_eq!(stack.undo_key().as_deref(), Some(key));
    }
    assert!(validate(&score).is_valid());
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice[0].pitches.len(), 2);
    assert_eq!(voice[0].arpeggiate, Some(true));
    assert_eq!(voice[0].hairpin_start, Some(HairpinKind::Crescendo));
    assert!(voice[0].pedal_start);
    assert!(voice[1].tie_start && voice[2].tie_end);
    assert!(voice[3].pedal_end && voice[3].hairpin_end);
    assert_eq!(
        score.parts[0].staves[0].measures[0].barline_right,
        Barline::Double
    );
    let edited = serde_json::to_value(&score).unwrap();
    for _ in 0..9 {
        stack.undo(&mut score).unwrap();
    }
    assert_eq!(serde_json::to_value(&score).unwrap(), original);
    for _ in 0..9 {
        stack.redo(&mut score).unwrap();
    }
    assert_eq!(serde_json::to_value(&score).unwrap(), edited);
}

#[test]
fn guitar_annotation_commands_keep_json_and_score_semantics() {
    let mut score = Score::new("Guitar annotations", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = (0..4)
        .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
        .collect();
    let edits = [
        (
            serde_json::json!({"type":"set_tablature_config", "part_index":0,
                    "staff_index":0, "config":{"lines":6,"tuning_midi":[40,45,50,55,59,64],"capo":0}}),
            "SetTablatureConfig",
        ),
        (
            serde_json::json!({"type":"set_fingering", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"fingering":2}),
            "SetFingering",
        ),
        (
            serde_json::json!({"type":"set_fingerings", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"fingerings":[1,3]}),
            "SetFingerings",
        ),
        (
            serde_json::json!({"type":"set_string_number", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"string_number":2}),
            "SetStringNumber",
        ),
        (
            serde_json::json!({"type":"set_tab_position", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"position":{"string":2,"fret":1}}),
            "SetTabPosition",
        ),
        (
            serde_json::json!({"type":"set_guitar_technique", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"technique":"slide"}),
            "SetGuitarTechnique",
        ),
        (
            serde_json::json!({"type":"set_technique_text", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"text":"let ring"}),
            "SetTechniqueText",
        ),
        (
            serde_json::json!({"type":"set_note_head", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"note_head":"Diamond"}),
            "SetNoteHead",
        ),
        (
            serde_json::json!({"type":"set_hidden", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"hidden":true}),
            "SetHidden",
        ),
        (
            serde_json::json!({"type":"set_instrument_id", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"instrument_id":"guitar"}),
            "SetInstrumentId",
        ),
        (
            serde_json::json!({"type":"set_note_placement", "part_index":0,"staff_index":0,
                    "measure_index":0,"voice":0,"note_index":0,"offset_x":1.5,"offset_y":-2.0}),
            "SetNotePlacement",
        ),
        (
            serde_json::json!({"type":"set_expression_text", "measure_index":0,
                    "text":"dolce"}),
            "SetExpressionText",
        ),
    ];
    for (value, key) in edits {
        let command: Command = serde_json::from_value(value).unwrap();
        assert_eq!(command_key(&command), key);
        assert!(!command_label(&command).is_empty());
        let hint = command_hint(&command);
        match key {
            "SetTablatureConfig" => assert_eq!(hint.scope, ChangeScope::Part(0)),
            "SetExpressionText" => assert_eq!(hint.scope, ChangeScope::Global),
            _ => assert_eq!(
                hint.scope,
                ChangeScope::Measures {
                    part: 0,
                    staff: 0,
                    start: 0,
                    end: 1
                }
            ),
        }
        apply_command(&command, &mut score).unwrap();
    }
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.fingerings, vec![1, 3]);
    assert_eq!(
        note.tab_position,
        Some(crate::TabPosition { string: 2, fret: 1 })
    );
    assert_eq!(note.guitar_technique, Some(GuitarTechnique::Slide));
    assert_eq!(note.technique_text.as_deref(), Some("let ring"));
    assert_eq!(note.note_head, NoteHead::Diamond);
    assert!(note.hidden);
    assert_eq!(note.instrument_id.as_deref(), Some("guitar"));
    assert_eq!(note.offset_x, Some(1.5));
    assert_eq!(
        score.parts[0].staves[0].measures[0]
            .expression_text
            .as_deref(),
        Some("dolce")
    );
    assert!(validate(&score).is_valid());
}

#[test]
fn note_edits_reject_invalid_values_without_changing_the_score() {
    let mut score = Score::new("Note edits", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::rest(Duration::Quarter),
    ];
    let grace = |note_index| {
        Command::SetGrace(SetGraceCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index,
            is_grace: true,
            slash: true,
        })
    };
    let before = serde_json::to_value(&score).unwrap();
    assert!(apply_command(&grace(1), &mut score).is_err());
    assert_eq!(serde_json::to_value(&score).unwrap(), before);
    apply_command(&grace(0), &mut score).unwrap();
    assert!(score.parts[0].staves[0].measures[0].voices[0][0].is_grace);

    let placement = |offset_x| {
        Command::SetNotePlacement(SetNotePlacementCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index: 0,
            offset_x,
            offset_y: None,
            relative_x: None,
            relative_y: None,
        })
    };
    let before = serde_json::to_value(&score).unwrap();
    assert!(apply_command(&placement(Some(f64::NAN)), &mut score).is_err());
    assert_eq!(serde_json::to_value(&score).unwrap(), before);
    apply_command(&placement(Some(1.5)), &mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].offset_x,
        Some(1.5)
    );
    apply_command(&placement(None), &mut score).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].offset_x,
        None
    );

    let cross_staff = |target_staff| {
        Command::SetCrossStaff(SetCrossStaffCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index: 0,
            placement: Some(CrossStaff {
                target_staff,
                target_voice: None,
            }),
        })
    };
    let before = serde_json::to_value(&score).unwrap();
    assert!(apply_command(&cross_staff(0), &mut score).is_err());
    assert!(apply_command(&cross_staff(2), &mut score).is_err());
    assert_eq!(serde_json::to_value(&score).unwrap(), before);
}

#[test]
fn editor_command_metadata_survives_json_roundtrip() {
    let commands = [
        (
            serde_json::json!({"type":"set_tempo", "bpm":96}),
            "SetTempo",
        ),
        (
            serde_json::json!({"type":"add_measure", "after_index":0}),
            "AddMeasure",
        ),
        (
            serde_json::json!({"type":"delete_measure", "measure_index":0}),
            "DeleteMeasure",
        ),
        (
            serde_json::json!({"type":"set_key_signature", "fifths":2}),
            "SetKeySignature",
        ),
        (
            serde_json::json!({"type":"set_time_signature", "numerator":3,"denominator":4}),
            "SetTimeSignature",
        ),
        (
            serde_json::json!({"type":"set_rehearsal_mark", "measure_index":0,"text":"A"}),
            "SetRehearsalMark",
        ),
        (
            serde_json::json!({"type":"set_navigation_mark", "measure_index":0,"mark":"Coda"}),
            "SetNavigationMark",
        ),
        (
            serde_json::json!({"type":"set_figured_bass", "measure_index":0,"figures":[]}),
            "SetFiguredBass",
        ),
        (
            serde_json::json!({"type":"set_multi_rest", "measure_index":0,"count":2}),
            "SetMultiRest",
        ),
        (
            serde_json::json!({"type":"set_volta", "measure_index":0,"volta":null}),
            "SetVolta",
        ),
        (
            serde_json::json!({"type":"set_clef", "part_index":0,"staff_index":0,"clef":"Treble"}),
            "SetClef",
        ),
        (
            serde_json::json!({"type":"set_part_name", "part_index":0,"name":"Piano","short_name":"Pno."}),
            "SetPartName",
        ),
        (
            serde_json::json!({"type":"set_midi_instrument", "part_index":0,"midi_channel":0,"midi_program":1}),
            "SetMidiInstrument",
        ),
        (
            serde_json::json!({"type":"set_percussion_kit", "part_index":0,"instruments":[]}),
            "SetPercussionKit",
        ),
        (
            serde_json::json!({"type":"set_instrument_definition", "part_index":0,"definition":null}),
            "SetInstrumentDefinition",
        ),
        (
            serde_json::json!({"type":"set_measure_instrument_change", "part_index":0,"staff_index":0,"measure_index":0,"definition":null}),
            "SetMeasureInstrumentChange",
        ),
        (
            serde_json::json!({"type":"set_measure_tablature_change", "part_index":0,"staff_index":0,"measure_index":0,"config":null}),
            "SetMeasureTablatureChange",
        ),
        (
            serde_json::json!({"type":"set_mid_measure_clefs", "part_index":0,"staff_index":0,"measure_index":0,"clefs":[]}),
            "SetMidMeasureClefs",
        ),
        (
            serde_json::json!({"type":"remove_score_view", "id":"part"}),
            "RemoveScoreView",
        ),
        (
            serde_json::json!({"type":"set_transpose", "part_index":0,"staff_index":0,"semitones":-2}),
            "SetTranspose",
        ),
        (
            serde_json::json!({"type":"set_tempo_at_measure", "measure_index":0,"bpm":100}),
            "SetTempoAtMeasure",
        ),
        (
            serde_json::json!({"type":"set_tempo_ramp_at_measure", "measure_index":0,"target_bpm":120}),
            "SetTempoRampAtMeasure",
        ),
        (
            serde_json::json!({"type":"set_system_break", "measure_index":0,"value":true}),
            "SetSystemBreak",
        ),
        (
            serde_json::json!({"type":"set_page_break", "measure_index":0,"value":true}),
            "SetPageBreak",
        ),
        (
            serde_json::json!({"type":"set_section_break", "measure_index":0,"value":true}),
            "SetSectionBreak",
        ),
        (
            serde_json::json!({"type":"set_part_group", "group":null}),
            "SetPartGroup",
        ),
        (
            serde_json::json!({"type":"remove_spanner", "id":"s1"}),
            "RemoveSpanner",
        ),
        (
            serde_json::json!({"type":"set_grace", "part_index":0,"staff_index":0,"measure_index":0,"voice":0,"note_index":0,"is_grace":true,"slash":true}),
            "SetGrace",
        ),
        (
            serde_json::json!({"type":"set_ottava", "part_index":0,"staff_index":0,"measure_index":0,"voice":0,"note_index":0,"ottava_start":null,"ottava_end":true}),
            "SetOttava",
        ),
        (
            serde_json::json!({"type":"set_lyric", "part_index":0,"staff_index":0,"measure_index":0,"voice":0,"note_index":0,"lyric":null}),
            "SetLyric",
        ),
        (
            serde_json::json!({"type":"set_chord_symbol", "part_index":0,"staff_index":0,"measure_index":0,"voice":0,"note_index":0,"chord":null}),
            "SetChordSymbol",
        ),
        (
            serde_json::json!({"type":"set_harmony_range", "part_index":0,"staff_index":0,"measure_index":0,"voice":0,"note_index":0,"end":null}),
            "SetHarmonyRange",
        ),
        (
            serde_json::json!({"type":"set_harp_pedal_diagrams", "part_index":0,"staff_index":0,"measure_index":0,"diagrams":[]}),
            "SetHarpPedalDiagrams",
        ),
        (
            serde_json::json!({"type":"paste_voice", "part_index":0,"staff_index":0,"measure_index":0,"voice_index":0,"notes":[]}),
            "PasteVoice",
        ),
        (
            serde_json::json!({"type":"paste_range", "part_index":0,"staff_index":0,"voice_index":0,"target_measure":0,"measures":[]}),
            "PasteRange",
        ),
        (
            serde_json::json!({"type":"exchange_voices", "part_index":0,"staff_index":0,"start_measure":0,"end_measure":0,"first_voice":0,"second_voice":1}),
            "ExchangeVoices",
        ),
        (
            serde_json::json!({"type":"split_measure", "measure_index":0,"split_at_beats":2.0}),
            "SplitMeasure",
        ),
        (
            serde_json::json!({"type":"join_measures", "measure_index":0}),
            "JoinMeasures",
        ),
        (
            serde_json::json!({"type":"implode_staves", "part_index":0,"source_staves":[0,1],"target_staff":0,"start_measure":0,"end_measure":0}),
            "ImplodeStaves",
        ),
        (
            serde_json::json!({"type":"explode_voices", "part_index":0,"source_staff":0,"target_staves":[0,1],"start_measure":0,"end_measure":0}),
            "ExplodeVoices",
        ),
        (
            serde_json::json!({"type":"explode_chord_pitches", "part_index":0,"source_staff":0,"target_staves":[0,1],"start_measure":0,"end_measure":0}),
            "ExplodeChordPitches",
        ),
        (
            serde_json::json!({"type":"scale_voice_range", "part_index":0,"staff_index":0,"voice":0,"start_measure":0,"end_measure":0,"scale":"half"}),
            "ScaleVoiceRange",
        ),
        (
            serde_json::json!({"type":"add_staff", "part_index":0,"clef":"Bass"}),
            "AddStaff",
        ),
        (
            serde_json::json!({"type":"delete_staff", "part_index":0,"staff_index":1}),
            "DeleteStaff",
        ),
        (
            serde_json::json!({"type":"set_tuplet", "part_index":0,"staff_index":0,"measure_index":0,"voice_index":0,"note_index":0,"tuplet":null}),
            "SetTuplet",
        ),
        (
            serde_json::json!({"type":"set_stem", "part_index":0,"staff_index":0,"measure_index":0,"voice_index":0,"note_index":0,"stem_up":true}),
            "SetStem",
        ),
    ];
    for (value, expected_key) in commands {
        let command: Command = serde_json::from_value(value).unwrap();
        let restored: Command =
            serde_json::from_slice(&serde_json::to_vec(&command).unwrap()).unwrap();
        assert_eq!(command_key(&restored), expected_key);
        assert!(!command_label(&restored).is_empty(), "{expected_key}");
        let before = command_hint(&command);
        let after = command_hint(&restored);
        assert_eq!(after.scope, before.scope);
        assert_eq!(after.layout_dirty, before.layout_dirty);
        assert_eq!(after.playback_dirty, before.playback_dirty);
    }
}
