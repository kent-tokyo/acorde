use super::*;
use crate::model::commands::{NewScoreCmd, SetTempoCmd, SetTempoRampAtMeasureCmd};

#[test]
fn new_engine_has_default_score() {
    let engine = ScoreEngine::new();
    assert_eq!(engine.version, 0);
    assert_eq!(engine.score.parts.len(), 1);
}

#[test]
fn apply_increments_version() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    assert_eq!(engine.version, 1);
}

#[test]
fn tempo_ramp_command_undo_redo_restores_measure_target() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempoRampAtMeasure(SetTempoRampAtMeasureCmd {
            measure_index: 0,
            target_bpm: Some(84),
        }))
        .expect("tempo ramp applies");
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].tempo_ramp_to,
        Some(84)
    );
    engine.undo().expect("tempo ramp undoes");
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].tempo_ramp_to,
        None
    );
    engine.redo().expect("tempo ramp redoes");
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].tempo_ramp_to,
        Some(84)
    );
}

#[test]
fn part_groups_set_and_clear_through_the_undo_stack() {
    let mut engine = ScoreEngine::default();
    let group = PartGroup {
        first_part: 0,
        last_part: 0,
        symbol: crate::PartGroupSymbol::Brace,
        barlines_connect: true,
    };
    engine.set_part_group(Some(group)).expect("groups");
    let stored = &engine.score.part_groups;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].symbol, crate::PartGroupSymbol::Brace);
    assert!(stored[0].barlines_connect);
    engine.set_part_group(None).expect("clears");
    assert!(engine.score.part_groups.is_empty());
    engine.undo().expect("undoes the clear");
    assert_eq!(engine.score.part_groups.len(), 1);
}

#[test]
fn range_copies_outside_the_four_voices_and_empty_history_extensions_change_nothing() {
    let mut engine = ScoreEngine::new();
    let addr = |voice| NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice,
        note: 0,
    };
    assert!(matches!(
        engine.copy_range(addr(4), addr(4)),
        Err(Error::VoiceOutOfRange(4))
    ));
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 90 }))
        .unwrap();
    let same = engine.export_history();
    // Receiving the history this engine already holds is a no-op, not a conflict.
    assert_eq!(engine.append_history_extension(&same).unwrap(), 0);
    assert_eq!(engine.version, 1);
    assert_eq!(engine.score.settings.tempo_bpm, 90);
    // A shorter history is behind this one; it is refused rather than rewinding.
    let mut behind = same.clone();
    behind.commands.clear();
    assert!(matches!(
        same.compare(&behind),
        HistoryRelation::RightExtends {
            common_prefix_len: 0
        }
    ));
    assert!(matches!(
        engine.append_history_extension(&behind),
        Err(Error::HistoryNotAppendable)
    ));
    assert_eq!(engine.score.settings.tempo_bpm, 90);
}

#[test]
fn set_hidden_hides_a_rest_and_undoes() {
    let mut engine = ScoreEngine::new();
    let voice = &mut engine.score.parts[0].staves[0].measures[0].voices[0];
    if voice.is_empty() {
        voice.push(crate::Note::rest(Duration::Whole));
    }
    let addr = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    engine.set_hidden(addr, true).expect("hides");
    assert!(engine.score.parts[0].staves[0].measures[0].voices[0][0].hidden);
    assert_eq!(engine.undo_label().as_deref(), Some("Hide Note"));
    engine.undo().expect("undoes");
    assert!(!engine.score.parts[0].staves[0].measures[0].voices[0][0].hidden);
}

#[test]
fn undo_redo_cycle() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    let after_apply = engine.version;
    engine.undo().unwrap();
    assert_eq!(engine.score.settings.tempo_bpm, 120);
    engine.redo().unwrap();
    assert_eq!(engine.score.settings.tempo_bpm, 140);
    assert!(engine.version > after_apply);
}

#[test]
fn replace_score_clears_history() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    let new_score = Score::new("New", 90, 3, 4, 2, 8);
    engine.replace_score(new_score);
    assert!(engine.undo().is_err());
    assert_eq!(engine.score.settings.tempo_bpm, 90);
}

#[test]
fn try_replace_score_rejects_invalid_input_without_mutation() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    let original = engine.score.settings.tempo_bpm;
    let original_version = engine.version;
    let mut invalid = Score::default();
    invalid.parts[0].staves[0].tablature = Some(crate::TablatureConfig {
        lines: 0,
        tuning_midi: Vec::new(),
        capo: 0,
    });

    assert!(matches!(
        engine.try_replace_score(invalid),
        Err(Error::InvalidScore)
    ));
    assert_eq!(engine.score.settings.tempo_bpm, original);
    assert_eq!(engine.version, original_version);
    assert!(engine.commands.can_undo());
}

#[test]
fn copy_paste_voice_copies_notes() {
    use crate::model::duration::Duration;
    use crate::model::pitch::{Pitch, Step};
    use crate::model::score::Note;
    let mut engine = ScoreEngine::new();
    engine.score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    engine.copy_voice(0, 0, 0, 0).unwrap();
    engine.paste_voice(0, 0, 0, 1).unwrap();
    let pasted = &engine.score.parts[0].staves[0].measures[0].voices[1];
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].pitches[0].step, Step::C);
}

#[test]
fn paste_voice_undo_restores_original() {
    use crate::model::duration::Duration;
    use crate::model::pitch::{Pitch, Step};
    use crate::model::score::Note;
    let mut engine = ScoreEngine::new();
    engine.score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    engine.copy_voice(0, 0, 0, 0).unwrap();
    engine.paste_voice(0, 0, 0, 1).unwrap();
    engine.undo().unwrap();
    assert!(engine.score.parts[0].staves[0].measures[0].voices[1].is_empty());
}

#[test]
fn unpitched_flag_is_undoable_and_redoable() {
    let mut engine = ScoreEngine::new();
    let addr = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    engine.set_unpitched(addr.clone(), true).unwrap();
    assert!(engine.score.parts[0].staves[0].measures[0].voices[0][0].is_unpitched);
    engine.undo().unwrap();
    assert!(!engine.score.parts[0].staves[0].measures[0].voices[0][0].is_unpitched);
    engine.redo().unwrap();
    assert!(engine.score.parts[0].staves[0].measures[0].voices[0][0].is_unpitched);
    engine
        .set_instrument_id(addr, Some("P1-I2".to_string()))
        .unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0]
            .instrument_id
            .as_deref(),
        Some("P1-I2")
    );
    for command in [
        Command::SetUnpitched(super::super::commands::SetUnpitchedCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index: 0,
            is_unpitched: false,
        }),
        Command::SetInstrumentId(super::super::commands::SetInstrumentIdCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            note_index: 0,
            instrument_id: Some("P1-I2".to_string()),
        }),
    ] {
        let json = serde_json::to_string(&command).unwrap();
        let restored: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(
            super::super::commands::command_key(&restored),
            super::super::commands::command_key(&command)
        );
    }
}

#[test]
fn paste_voice_without_copy_returns_error() {
    let mut engine = ScoreEngine::new();
    assert!(engine.paste_voice(0, 0, 0, 0).is_err());
}

#[test]
fn change_hint_set_tempo_is_global() {
    use crate::model::change_hint::ChangeScope;
    let mut engine = ScoreEngine::new();
    let hint = engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 100 }))
        .unwrap();
    assert_eq!(hint.scope, ChangeScope::Global);
    assert!(!hint.layout_dirty);
    assert!(hint.playback_dirty);
}

#[test]
fn change_hint_add_note_is_measure_scope() {
    use crate::model::change_hint::ChangeScope;
    use crate::model::commands::AddNoteCmd;
    use crate::model::duration::Duration;
    use crate::model::pitch::Pitch;
    use crate::model::pitch::Step;
    let mut engine = ScoreEngine::new();
    let hint = engine
        .apply(Command::AddNote(AddNoteCmd {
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
        }))
        .unwrap();
    assert_eq!(
        hint.scope,
        ChangeScope::Measures {
            part: 0,
            staff: 0,
            start: 0,
            end: 1
        }
    );
    assert!(!hint.layout_dirty);
    assert!(hint.playback_dirty);
}

#[test]
fn change_hint_set_part_name_no_dirty() {
    use crate::model::change_hint::ChangeScope;
    use crate::model::commands::SetPartNameCmd;
    let mut engine = ScoreEngine::new();
    let hint = engine
        .apply(Command::SetPartName(SetPartNameCmd {
            part_index: 0,
            name: "Violin".into(),
            short_name: "Vln.".into(),
        }))
        .unwrap();
    assert_eq!(hint.scope, ChangeScope::Part(0));
    assert!(!hint.layout_dirty);
    assert!(!hint.playback_dirty);
}

#[test]
fn undo_returns_change_hint() {
    use crate::model::change_hint::ChangeScope;
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    let hint = engine.undo().unwrap();
    assert_eq!(hint.scope, ChangeScope::Global);
    assert!(hint.playback_dirty);
}

#[test]
fn redo_returns_change_hint() {
    use crate::model::change_hint::ChangeScope;
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    engine.undo().unwrap();
    let hint = engine.redo().unwrap();
    assert_eq!(hint.scope, ChangeScope::Global);
    assert!(hint.playback_dirty);
}

#[test]
fn batch_apply_two_commands_single_undo() {
    let mut engine = ScoreEngine::new();
    let original = engine.score.settings.tempo_bpm;
    engine
        .batch_apply(vec![
            Command::SetTempo(SetTempoCmd { bpm: 160 }),
            Command::SetTempo(SetTempoCmd { bpm: 180 }),
        ])
        .unwrap();
    assert_eq!(engine.score.settings.tempo_bpm, 180);
    engine.undo().unwrap();
    assert_eq!(engine.score.settings.tempo_bpm, original);
    assert!(engine.undo().is_err());
}

#[test]
fn batch_apply_empty_returns_no_dirty() {
    let mut engine = ScoreEngine::new();
    let v0 = engine.version;
    let hint = engine.batch_apply(vec![]).unwrap();
    assert!(!hint.layout_dirty);
    assert!(!hint.playback_dirty);
    assert_eq!(engine.version, v0);
}

#[test]
fn batch_apply_hint_merges_scopes() {
    use crate::model::change_hint::ChangeScope;
    use crate::model::commands::{AddNoteCmd, SetTempoCmd};
    use crate::model::duration::Duration;
    use crate::model::pitch::{Pitch, Step};
    let mut engine = ScoreEngine::new();
    let hint = engine
        .batch_apply(vec![
            Command::SetTempo(SetTempoCmd { bpm: 140 }),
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
        ])
        .unwrap();
    // SetTempo = Global; merged with Measures = Global
    assert_eq!(hint.scope, ChangeScope::Global);
    assert!(hint.playback_dirty);
}

#[test]
fn undo_label_none_when_empty() {
    let engine = ScoreEngine::new();
    assert!(engine.undo_label().is_none());
    assert!(engine.redo_label().is_none());
}

#[test]
fn undo_label_after_command() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    assert_eq!(engine.undo_label(), Some("Set Tempo".to_string()));
    assert!(engine.redo_label().is_none());
}

#[test]
fn redo_label_after_undo() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    engine.undo().unwrap();
    assert!(engine.undo_label().is_none());
    assert_eq!(engine.redo_label(), Some("Set Tempo".to_string()));
}

#[test]
fn score_fragment_paste_is_undoable_and_assigns_fresh_spanner_ids() {
    use crate::model::fragment::{ScoreFragmentSelection, extract_score_fragment};
    use crate::model::score::{NotationSpanner, NotationSpannerKind};
    use crate::{CrossStaff, Duration, Note, Pitch, Score, ScoreTemplate, Step};

    let mut engine = ScoreEngine::new();
    engine.score = Score::template(ScoreTemplate::Piano);
    let mut source_note = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    source_note.cross_staff = Some(CrossStaff {
        target_staff: 1,
        target_voice: Some(0),
    });
    engine.score.parts[0].staves[0].measures[0].voices[0] = vec![source_note];
    engine.score.spanners.push(NotationSpanner {
        id: "source-slur".into(),
        kind: NotationSpannerKind::Slur,
        start: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
        end: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
        number: None,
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
    let selection = ScoreFragmentSelection {
        start: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
        end: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
    };
    let fragment = extract_score_fragment(&engine.score, &[selection]).unwrap();
    let source_id = engine.score.parts[0].staves[0].measures[0].voices[0][0]
        .id
        .clone();
    let target = NoteAddr {
        part: 0,
        staff: 0,
        measure: 1,
        voice: 0,
        note: 0,
    };
    engine
        .paste_score_fragment(fragment.clone(), target.clone())
        .unwrap();
    let pasted_id = engine.score.parts[0].staves[0].measures[1].voices[0][0]
        .id
        .clone();
    assert_ne!(pasted_id, source_id);
    assert_eq!(
        engine.score.parts[0].staves[0].measures[1].voices[0][0]
            .cross_staff
            .as_ref()
            .map(|cross_staff| cross_staff.target_staff),
        Some(1)
    );
    assert!(
        engine
            .score
            .spanners
            .iter()
            .any(|span| span.id == "source-slur-copy")
    );

    engine
        .paste_score_fragment(
            fragment,
            NoteAddr {
                measure: 2,
                ..target.clone()
            },
        )
        .unwrap();
    assert!(
        engine
            .score
            .spanners
            .iter()
            .any(|span| span.id == "source-slur-copy-2")
    );

    engine.undo().unwrap();
    assert!(
        engine.score.parts[0].staves[0].measures[2].voices[0]
            .iter()
            .all(|note| note.is_rest)
    );
    engine.redo().unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[2].voices[0][0].pitches[0].step,
        Step::C
    );

    let before = engine.score.clone();
    let history_before = engine.commands.history_commands();
    assert!(
        engine
            .paste_score_fragment(
                extract_score_fragment(
                    &engine.score,
                    &[ScoreFragmentSelection {
                        start: target.clone(),
                        end: target,
                    }]
                )
                .unwrap(),
                NoteAddr {
                    part: 99,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 0,
                },
            )
            .is_err()
    );
    assert_eq!(
        serde_json::to_value(&engine.score).unwrap(),
        serde_json::to_value(before).unwrap()
    );
    assert_eq!(
        engine.commands.history_commands().len(),
        history_before.len()
    );
}

#[test]
fn score_fragment_merge_preserves_sounding_destination_lanes() {
    use crate::model::fragment::{ScoreFragmentSelection, extract_score_fragment};
    use crate::{Duration, Note, Pitch, ScoreFragmentPastePolicy, Step};

    let mut engine = ScoreEngine::new();
    engine.score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    let source = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let fragment = extract_score_fragment(
        &engine.score,
        &[ScoreFragmentSelection {
            start: source.clone(),
            end: source.clone(),
        }],
    )
    .unwrap();
    let rest_target = NoteAddr {
        measure: 1,
        ..source.clone()
    };
    engine
        .paste_score_fragment_with_policy(
            fragment.clone(),
            rest_target,
            ScoreFragmentPastePolicy::Merge,
        )
        .unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[1].voices[0][0].pitches[0].step,
        Step::C
    );

    engine.score.parts[0].staves[0].measures[2].voices[0] =
        vec![Note::new(Pitch::new(Step::D, 4), Duration::Whole)];
    let before = serde_json::to_value(&engine.score).unwrap();
    assert!(
        engine
            .paste_score_fragment_with_policy(
                fragment,
                NoteAddr {
                    measure: 2,
                    ..source
                },
                ScoreFragmentPastePolicy::Merge,
            )
            .is_err()
    );
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
}

#[test]
fn score_fragment_replace_preserves_measure_attributes_and_accepts_v2() {
    use crate::model::fragment::{
        ScoreFragmentMeasureAttributes, ScoreFragmentSelection, extract_score_fragment,
    };
    use crate::{Duration, KeySignature, Note, Pitch, Step};

    let mut engine = ScoreEngine::new();
    let source_measure = &mut engine.score.parts[0].staves[0].measures[0];
    source_measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    source_measure.key_sig = Some(KeySignature {
        fifths: 2,
        mode: "major".into(),
    });
    source_measure.tempo = Some(96);
    source_measure.navigation = Some("Segno".into());
    source_measure.section_break = true;
    let source = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let fragment = extract_score_fragment(
        &engine.score,
        &[ScoreFragmentSelection {
            start: source.clone(),
            end: source.clone(),
        }],
    )
    .unwrap();
    assert!(fragment.voices[0].measures[0].attributes.present);
    engine
        .paste_score_fragment(
            fragment.clone(),
            NoteAddr {
                measure: 1,
                ..source.clone()
            },
        )
        .unwrap();
    let pasted = &engine.score.parts[0].staves[0].measures[1];
    assert_eq!(pasted.key_sig.as_ref().map(|key| key.fifths), Some(2));
    assert_eq!(pasted.tempo, Some(96));
    assert_eq!(pasted.navigation.as_deref(), Some("Segno"));
    assert!(pasted.section_break);

    let mut legacy = fragment;
    legacy.contract_version = 2;
    for measure in &mut legacy.voices[0].measures {
        measure.attributes = ScoreFragmentMeasureAttributes::default();
    }
    engine
        .paste_score_fragment(
            legacy,
            NoteAddr {
                measure: 2,
                ..source
            },
        )
        .unwrap();
    let legacy_paste = &engine.score.parts[0].staves[0].measures[2];
    assert_eq!(legacy_paste.key_sig, None);
    assert_eq!(legacy_paste.tempo, None);
    assert_eq!(legacy_paste.navigation, None);
    assert!(!legacy_paste.section_break);
}

#[test]
fn exchange_voices_preserves_source_numbers_spans_and_undo() {
    use crate::model::score::{NotationSpanner, NotationSpannerKind};
    use crate::{Duration, Note, Pitch, Step};

    let mut engine = ScoreEngine::new();
    let measure = &mut engine.score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    measure.voices[1] = vec![Note::new(Pitch::new(Step::D, 4), Duration::Whole)];
    measure.source_voice_numbers = [Some(1), Some(5), None, None];
    engine.score.spanners.push(NotationSpanner {
        id: "between-voices".into(),
        kind: NotationSpannerKind::Slur,
        start: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
        end: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 1,
            note: 0,
        },
        number: None,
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

    engine.exchange_voices(0, 0, 0, 0, 0, 1).unwrap();
    let measure = &engine.score.parts[0].staves[0].measures[0];
    assert_eq!(measure.voices[0][0].pitches[0].step, Step::D);
    assert_eq!(measure.voices[1][0].pitches[0].step, Step::C);
    assert_eq!(measure.source_voice_numbers, [Some(5), Some(1), None, None]);
    assert_eq!(engine.score.spanners[0].start.voice, 1);
    assert_eq!(engine.score.spanners[0].end.voice, 0);

    engine.undo().unwrap();
    let measure = &engine.score.parts[0].staves[0].measures[0];
    assert_eq!(measure.voices[0][0].pitches[0].step, Step::C);
    assert_eq!(measure.source_voice_numbers, [Some(1), Some(5), None, None]);
}

#[test]
fn move_or_copy_voice_range_is_atomic_and_undoable() {
    use crate::MoveOrCopyVoiceRangeCmd;
    use crate::{Duration, Note, Pitch, Step};

    let mut engine = ScoreEngine::new();
    engine.score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    let source = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let target = NoteAddr {
        measure: 1,
        ..source.clone()
    };
    engine
        .apply(Command::MoveOrCopyVoiceRange(MoveOrCopyVoiceRangeCmd {
            source_start: source.clone(),
            source_end: source.clone(),
            target: target.clone(),
            move_source: false,
        }))
        .unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[1].voices[0][0].pitches[0].step,
        Step::C
    );
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].pitches[0].step,
        Step::C
    );

    engine
        .apply(Command::MoveOrCopyVoiceRange(MoveOrCopyVoiceRangeCmd {
            source_start: source.clone(),
            source_end: source.clone(),
            target: NoteAddr {
                measure: 2,
                ..source.clone()
            },
            move_source: true,
        }))
        .unwrap();
    assert!(
        engine.score.parts[0].staves[0].measures[0].voices[0]
            .iter()
            .all(|note| note.is_rest)
    );
    assert_eq!(
        engine.score.parts[0].staves[0].measures[2].voices[0][0].pitches[0].step,
        Step::C
    );
    engine.undo().unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].pitches[0].step,
        Step::C
    );

    let before = serde_json::to_value(&engine.score).unwrap();
    assert!(
        engine
            .apply(Command::MoveOrCopyVoiceRange(MoveOrCopyVoiceRangeCmd {
                source_start: source.clone(),
                source_end: source.clone(),
                target: source,
                move_source: true,
            }))
            .is_err()
    );
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
}

#[test]
fn split_measure_remaps_spanners_and_is_undoable() {
    use crate::model::score::{NotationSpanner, NotationSpannerKind};
    use crate::{Duration, JoinMeasuresCmd, Note, Pitch, SplitMeasureCmd, Step};

    let mut engine = ScoreEngine::new();
    engine.score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Half),
        Note::new(Pitch::new(Step::D, 4), Duration::Half),
    ];
    engine.score.spanners.push(NotationSpanner {
        id: "across-split".into(),
        kind: NotationSpannerKind::Slur,
        start: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
        end: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 1,
        },
        number: None,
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
    engine
        .apply(Command::SplitMeasure(SplitMeasureCmd {
            measure_index: 0,
            split_at_beats: 2.0,
        }))
        .unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0].len(),
        1
    );
    assert_eq!(
        engine.score.parts[0].staves[0].measures[1].voices[0][0].pitches[0].step,
        Step::D
    );
    assert_eq!(engine.score.spanners[0].end.measure, 1);
    assert_eq!(engine.score.spanners[0].end.note, 0);
    engine.undo().unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0].len(),
        2
    );
    engine
        .apply(Command::SplitMeasure(SplitMeasureCmd {
            measure_index: 0,
            split_at_beats: 2.0,
        }))
        .unwrap();
    engine
        .apply(Command::JoinMeasures(JoinMeasuresCmd { measure_index: 0 }))
        .unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0].len(),
        2
    );
    assert_eq!(engine.score.spanners[0].end.measure, 0);
    assert_eq!(engine.score.spanners[0].end.note, 1);
}

#[test]
fn split_and_join_preserve_tuplet_tie_lyric_span_and_source_voice() {
    use crate::model::score::{NotationSpanner, NotationSpannerKind};
    use crate::{Duration, JoinMeasuresCmd, Lyric, Note, Pitch, SplitMeasureCmd, Step, TupletInfo};

    let mut engine = ScoreEngine::new();
    let ratio = TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    };
    let mut third = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
    third.tuplet = Some(ratio.clone());
    third.tie_start = true;
    third.lyric = Some(Lyric {
        placement_above: None,
        text: "tri".into(),
        syllabic: "begin".into(),
        extend: false,
    });
    let mut fourth = Note::new(Pitch::new(Step::F, 4), Duration::Half);
    fourth.tie_end = true;
    fourth.lyric = Some(Lyric {
        placement_above: None,
        text: "plet".into(),
        syllabic: "end".into(),
        extend: false,
    });
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    first.tuplet = Some(ratio.clone());
    let mut second = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    second.tuplet = Some(ratio.clone());
    engine.score.parts[0].staves[0].measures[0].voices[0] = vec![first, second, third, fourth];
    engine.score.parts[0].staves[0].measures[0].source_voice_numbers[0] = Some(7);
    engine.score.spanners.push(NotationSpanner {
        id: "tuplet-split-span".into(),
        kind: NotationSpannerKind::Slur,
        start: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
        end: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 3,
        },
        number: None,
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

    engine
        .apply(Command::SplitMeasure(SplitMeasureCmd {
            measure_index: 0,
            split_at_beats: 2.0,
        }))
        .unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0].len(),
        3
    );
    assert_eq!(
        engine.score.parts[0].staves[0].measures[1].voices[0].len(),
        1
    );
    assert_eq!(
        engine.score.parts[0].staves[0].measures[1].source_voice_numbers[0],
        Some(7)
    );
    assert_eq!(engine.score.spanners[0].end.measure, 1);
    assert_eq!(engine.score.spanners[0].end.note, 0);

    engine
        .apply(Command::JoinMeasures(JoinMeasuresCmd { measure_index: 0 }))
        .unwrap();
    let voice = &engine.score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice.len(), 4);
    assert_eq!(voice[2].tuplet, Some(ratio));
    assert!(voice[2].tie_start);
    assert!(voice[3].tie_end);
    assert_eq!(
        voice[2].lyric.as_ref().map(|lyric| lyric.text.as_str()),
        Some("tri")
    );
    assert_eq!(
        voice[3].lyric.as_ref().map(|lyric| lyric.text.as_str()),
        Some("plet")
    );
    assert_eq!(engine.score.spanners[0].end.measure, 0);
    assert_eq!(engine.score.spanners[0].end.note, 3);
}

#[test]
fn implode_then_explode_preserves_voices_spans_and_source_numbers() {
    use crate::model::score::{NotationSpanner, NotationSpannerKind, ScoreTemplate};
    use crate::{Duration, Note, Pitch, Step};

    let mut engine = ScoreEngine::new();
    engine.score = Score::template(ScoreTemplate::Piano);
    let upper = &mut engine.score.parts[0].staves[0].measures[0];
    upper.voices[0] = vec![Note::new(Pitch::new(Step::C, 5), Duration::Whole)];
    upper.source_voice_numbers = [Some(1), None, None, None];
    let lower = &mut engine.score.parts[0].staves[1].measures[0];
    lower.voices[0] = vec![Note::new(Pitch::new(Step::E, 3), Duration::Whole)];
    lower.source_voice_numbers = [Some(5), None, None, None];
    engine.score.spanners.push(NotationSpanner {
        id: "implode-span".into(),
        kind: NotationSpannerKind::Slur,
        start: NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
        end: NoteAddr {
            part: 0,
            staff: 1,
            measure: 0,
            voice: 0,
            note: 0,
        },
        number: None,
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
    let before = serde_json::to_value(&engine.score).unwrap();

    engine.implode_staves(0, vec![0, 1], 0, 0, 0).unwrap();
    let upper = &engine.score.parts[0].staves[0].measures[0];
    assert_eq!(upper.voices[0][0].pitches[0].step, Step::C);
    assert_eq!(upper.voices[1][0].pitches[0].step, Step::E);
    assert_eq!(upper.source_voice_numbers, [Some(1), Some(5), None, None]);
    assert!(
        engine.score.parts[0].staves[1].measures[0].voices[0]
            .iter()
            .all(|note| note.is_rest)
    );
    assert_eq!(engine.score.spanners[0].end.staff, 0);
    assert_eq!(engine.score.spanners[0].end.voice, 1);

    engine.explode_voices(0, 0, vec![0, 1], 0, 0).unwrap();
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
    engine.undo().unwrap();
    assert_eq!(engine.score.spanners[0].end.staff, 0);
    assert_eq!(engine.score.spanners[0].end.voice, 1);
    engine.redo().unwrap();
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
}

#[test]
fn explode_rejects_an_occupied_destination_without_mutation() {
    use crate::model::score::ScoreTemplate;
    use crate::{Duration, ExplodeVoicesCmd, Note, Pitch, Step};

    let mut engine = ScoreEngine::new();
    engine.score = Score::template(ScoreTemplate::Piano);
    let source = &mut engine.score.parts[0].staves[0].measures[0];
    source.voices[0] = vec![Note::new(Pitch::new(Step::C, 5), Duration::Whole)];
    source.voices[1] = vec![Note::new(Pitch::new(Step::E, 4), Duration::Whole)];
    engine.score.parts[0].staves[1].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::G, 3), Duration::Whole)];
    let before = serde_json::to_value(&engine.score).unwrap();

    assert!(
        engine
            .apply(Command::ExplodeVoices(ExplodeVoicesCmd {
                part_index: 0,
                source_staff: 0,
                target_staves: vec![0, 1],
                start_measure: 0,
                end_measure: 0,
            }))
            .is_err()
    );
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
}

#[test]
fn explode_chord_pitches_distributes_pitches_and_is_undoable() {
    use crate::model::score::ScoreTemplate;
    use crate::{Duration, Note, Pitch, Step};

    let mut engine = ScoreEngine::new();
    engine.score = Score::template(ScoreTemplate::Piano);
    let mut chord = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    chord.pitches.push(Pitch::new(Step::E, 4));
    let source_id = chord.id.clone();
    engine.score.parts[0].staves[0].measures[0].voices[0] = vec![chord];
    let before = serde_json::to_value(&engine.score).unwrap();

    engine
        .explode_chord_pitches(0, 0, vec![0, 1], 0, 0)
        .unwrap();
    let upper = &engine.score.parts[0].staves[0].measures[0].voices[0][0];
    let lower = &engine.score.parts[0].staves[1].measures[0].voices[0][0];
    assert_eq!(upper.id, source_id);
    assert_eq!(upper.pitches, vec![Pitch::new(Step::C, 5)]);
    assert_eq!(lower.pitches, vec![Pitch::new(Step::E, 4)]);
    assert_ne!(lower.id, source_id);

    engine.undo().unwrap();
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
    engine.redo().unwrap();
    assert_eq!(
        engine.score.parts[0].staves[1].measures[0].voices[0][0].pitches,
        vec![Pitch::new(Step::E, 4)]
    );
}

#[test]
fn explode_chord_pitches_rejects_occupied_destination_without_mutation() {
    use crate::model::score::ScoreTemplate;
    use crate::{Duration, Note, Pitch, Step};

    let mut engine = ScoreEngine::new();
    engine.score = Score::template(ScoreTemplate::Piano);
    let mut chord = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    chord.pitches.push(Pitch::new(Step::E, 4));
    engine.score.parts[0].staves[0].measures[0].voices[0] = vec![chord];
    engine.score.parts[0].staves[1].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::G, 3), Duration::Whole)];
    let before = serde_json::to_value(&engine.score).unwrap();

    assert!(
        engine
            .explode_chord_pitches(0, 0, vec![0, 1], 0, 0)
            .is_err()
    );
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
}

/// Each chord the explode cannot distribute exactly is refused, and the score is unchanged.
#[test]
fn explode_chord_pitches_refuses_each_unsupported_source_with_a_reason() {
    use crate::model::score::ScoreTemplate;
    use crate::{Duration, Note, Pitch, Step, TupletInfo};

    type Edit = fn(&mut Note);
    let cases: [(Vec<usize>, Edit, &str); 9] = [
        (vec![0], |_| {}, "two to four target staves"),
        (vec![1, 0], |_| {}, "must begin with the source staff"),
        (vec![0, 0], |_| {}, "must be distinct"),
        (
            vec![0, 1],
            |note| {
                note.tuplet = Some(TupletInfo {
                    actual_notes: 3,
                    normal_notes: 2,
                });
            },
            "tuplets",
        ),
        (
            vec![0, 1],
            |note| {
                note.cross_staff = Some(crate::CrossStaff {
                    target_staff: 1,
                    target_voice: None,
                });
            },
            "cross-staff",
        ),
        (
            vec![0, 1],
            |note| note.is_grace = true,
            "unpitched, grace, or cue",
        ),
        (
            vec![0, 1],
            |note| note.is_cue = true,
            "unpitched, grace, or cue",
        ),
        (
            vec![0, 1],
            |note| note.pitches.push(Pitch::new(Step::G, 4)),
            "pitch count",
        ),
        (
            vec![0, 1],
            |note| note.dot_count = 1,
            "exceeds its measure duration",
        ),
    ];
    for (targets, edit, reason) in cases {
        let mut engine = ScoreEngine::new();
        engine.score = Score::template(ScoreTemplate::Piano);
        let mut chord = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
        chord.pitches.push(Pitch::new(Step::E, 4));
        edit(&mut chord);
        engine.score.parts[0].staves[0].measures[0].voices[0] = vec![chord];
        let before = serde_json::to_value(&engine.score).unwrap();
        let error = engine
            .explode_chord_pitches(0, 0, targets, 0, 0)
            .expect_err(reason);
        assert!(error.to_string().contains(reason), "{reason}: {error}");
        assert_eq!(
            serde_json::to_value(&engine.score).unwrap(),
            before,
            "{reason}"
        );
    }
}

#[test]
fn scale_voice_range_is_undoable_and_rejects_measure_overflow() {
    use crate::{Duration, DurationScale, Note, Pitch, Step};

    let mut engine = ScoreEngine::new();
    engine.score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Half),
        Note::new(Pitch::new(Step::D, 4), Duration::Half),
    ];
    let before = serde_json::to_value(&engine.score).unwrap();

    engine
        .scale_voice_range(0, 0, 0, 0, 0, DurationScale::Half)
        .unwrap();
    let voice = &engine.score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice.len(), 3);
    assert_eq!(voice[0].duration, Duration::Quarter);
    assert_eq!(voice[1].duration, Duration::Quarter);
    assert!(voice[2].is_rest);
    assert_eq!(voice[2].duration, Duration::Half);
    engine.undo().unwrap();
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);

    assert!(
        engine
            .scale_voice_range(0, 0, 0, 0, 0, DurationScale::Double)
            .is_err()
    );
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
}

#[test]
fn scale_voice_range_preserves_tuplet_ratio_and_undoes() {
    use crate::{Duration, DurationScale, Note, Pitch, Step, TupletInfo};

    let mut engine = ScoreEngine::new();
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.tuplet = Some(TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    });
    engine.score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let before = serde_json::to_value(&engine.score).unwrap();
    engine
        .scale_voice_range(0, 0, 0, 0, 0, DurationScale::Half)
        .unwrap();
    let voice = &engine.score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice[0].duration, Duration::Eighth);
    assert_eq!(
        voice[0].tuplet,
        Some(TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        })
    );
    assert!(voice.iter().skip(1).all(|note| note.is_rest));
    engine.undo().unwrap();
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
}

#[test]
fn scale_voice_range_rejects_mixed_tuplet_ratios_without_mutation() {
    use crate::{Duration, DurationScale, Note, Pitch, Step, TupletInfo};

    let mut engine = ScoreEngine::new();
    let mut triplet = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    triplet.tuplet = Some(TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    });
    let mut quintuplet = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    quintuplet.tuplet = Some(TupletInfo {
        actual_notes: 5,
        normal_notes: 4,
    });
    engine.score.parts[0].staves[0].measures[0].voices[0] = vec![triplet, quintuplet];
    let before = serde_json::to_value(&engine.score).unwrap();

    let error = engine
        .scale_voice_range(0, 0, 0, 0, 0, DurationScale::Half)
        .expect_err("mixed tuplet ratios must be rejected");
    assert!(
        error
            .to_string()
            .contains("one shared tuplet ratio per voice")
    );
    assert_eq!(serde_json::to_value(&engine.score).unwrap(), before);
}

#[test]
fn copy_range_paste_range_roundtrip() {
    use crate::model::duration::Duration;
    use crate::model::pitch::{Pitch, Step};
    use crate::model::score::{Note, NoteAddr};
    let mut engine = ScoreEngine::new();
    // Put a note in measure 0
    engine.score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    // Need measure 1: add one
    use crate::model::commands::AddMeasureCmd;
    engine
        .apply(Command::AddMeasure(AddMeasureCmd { after_index: 0 }))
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
        note: 0,
    };
    engine.copy_range(start, end).unwrap();

    let target = NoteAddr {
        part: 0,
        staff: 0,
        measure: 1,
        voice: 0,
        note: 0,
    };
    engine.paste_range(target).unwrap();

    let pasted = &engine.score.parts[0].staves[0].measures[1].voices[0];
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].pitches[0].step, Step::C);
}

#[test]
fn paste_range_is_undoable() {
    use crate::model::commands::AddMeasureCmd;
    use crate::model::duration::Duration;
    use crate::model::pitch::{Pitch, Step};
    use crate::model::score::{Note, NoteAddr};
    let mut engine = ScoreEngine::new();
    engine.score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    engine
        .apply(Command::AddMeasure(AddMeasureCmd { after_index: 0 }))
        .unwrap();

    let start = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let end = start.clone();
    engine.copy_range(start, end).unwrap();
    let target = NoteAddr {
        part: 0,
        staff: 0,
        measure: 1,
        voice: 0,
        note: 0,
    };
    engine.paste_range(target).unwrap();

    // Undo should restore measure 1 to its pre-paste state
    engine.undo().unwrap();
    let restored = &engine.score.parts[0].staves[0].measures[1].voices[0];
    assert!(restored.iter().all(|n| n.is_rest));
}

#[test]
fn copy_range_mismatched_part_returns_error() {
    let engine = ScoreEngine::new();
    // Can't call copy_range mutably here since we need &mut, so test via a new engine
    let mut e = ScoreEngine::new();
    use crate::model::score::NoteAddr;
    let start = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let end = NoteAddr {
        part: 1,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    assert!(e.copy_range(start, end).is_err());
    let _ = engine; // suppress unused warning
}

#[test]
fn export_history_roundtrip() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 180 }))
        .unwrap();
    let history = engine.export_history();
    assert_eq!(history.commands.len(), 2);
    let restored = ScoreEngine::from_history(history).unwrap();
    assert_eq!(restored.score.settings.tempo_bpm, 180);
}

#[test]
fn history_base_check_rejects_stale_collaboration_snapshot() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    let history = engine.export_history();
    let mut unrelated = history.initial_score.clone();
    unrelated.metadata.title = "unrelated".to_owned();

    assert!(!history.base_matches(&unrelated));
    assert!(matches!(
        ScoreEngine::from_history_on_base(history, unrelated),
        Err(Error::HistoryBaseMismatch)
    ));
}

#[test]
fn history_base_check_allows_replay_on_matching_snapshot() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    let history = engine.export_history();
    let base = history.initial_score.clone();

    assert!(history.base_matches(&base));
    let restored = ScoreEngine::from_history_on_base(history, base).unwrap();
    assert_eq!(restored.score.settings.tempo_bpm, 160);
}

#[test]
fn history_compare_reports_prefix_and_divergence() {
    let base_score = ScoreEngine::new().score.clone();
    let mut base = ScoreEngine::new();
    base.replace_score(base_score.clone());
    let mut left = ScoreEngine::new();
    left.replace_score(base_score.clone());
    left.apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    let mut right = ScoreEngine::new();
    right.replace_score(base_score.clone());
    right
        .apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    right
        .apply(Command::SetTempo(SetTempoCmd { bpm: 180 }))
        .unwrap();

    assert_eq!(
        base.export_history().compare(&left.export_history()),
        HistoryRelation::LeftExtends {
            common_prefix_len: 0
        }
    );
    assert_eq!(
        left.export_history().compare(&right.export_history()),
        HistoryRelation::LeftExtends {
            common_prefix_len: 1
        }
    );

    let mut diverged = ScoreEngine::new();
    diverged.replace_score(base_score);
    diverged
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    assert_eq!(
        left.export_history().compare(&diverged.export_history()),
        HistoryRelation::Diverged {
            common_prefix_len: 0
        }
    );
}

#[test]
fn history_compare_reports_base_mismatch() {
    let left = ScoreEngine::new().export_history();
    let mut other = ScoreEngine::new();
    other.replace_score(Score::new("Other", 120, 4, 4, 1, 4));
    assert_eq!(
        left.compare(&other.export_history()),
        HistoryRelation::BaseMismatch
    );
}

#[test]
fn history_conflict_reports_branch_commands_and_remaining_lengths() {
    let base_score = ScoreEngine::new().score.clone();
    let mut left = ScoreEngine::new();
    left.replace_score(base_score.clone());
    left.apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    let mut right = ScoreEngine::new();
    right.replace_score(base_score);
    right
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    right
        .apply(Command::SetTempo(SetTempoCmd { bpm: 180 }))
        .unwrap();

    assert_eq!(
        left.export_history().conflict(&right.export_history()),
        Some(HistoryConflict {
            common_prefix_len: 0,
            left_command_index: 0,
            right_command_index: 0,
            left_command_key: "SetTempo".to_owned(),
            right_command_key: "SetTempo".to_owned(),
            left_remaining_commands: 1,
            right_remaining_commands: 2,
        })
    );
}

#[test]
fn history_conflict_is_empty_for_safe_relationships() {
    let history = ScoreEngine::new().export_history();
    assert!(history.conflict(&history).is_none());
}

#[test]
fn append_history_extension_applies_only_remote_suffix() {
    let base_score = ScoreEngine::new().score.clone();
    let mut local = ScoreEngine::new();
    local.replace_score(base_score.clone());
    local
        .apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();

    let mut remote = ScoreEngine::new();
    remote.replace_score(base_score);
    remote
        .apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    remote
        .apply(Command::SetTempo(SetTempoCmd { bpm: 180 }))
        .unwrap();

    let count = local
        .append_history_extension(&remote.export_history())
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(local.score.settings.tempo_bpm, 180);
    assert_eq!(
        local.export_history().compare(&remote.export_history()),
        HistoryRelation::Equivalent
    );
}

#[test]
fn append_history_extension_rejects_divergence_without_mutation() {
    let base_score = ScoreEngine::new().score.clone();
    let mut local = ScoreEngine::new();
    local.replace_score(base_score.clone());
    local
        .apply(Command::SetTempo(SetTempoCmd { bpm: 160 }))
        .unwrap();
    let before = local.score.settings.tempo_bpm;

    let mut remote = ScoreEngine::new();
    remote.replace_score(base_score);
    remote
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();

    assert!(matches!(
        local.append_history_extension(&remote.export_history()),
        Err(Error::HistoryNotAppendable)
    ));
    assert_eq!(local.score.settings.tempo_bpm, before);
}

#[test]
fn export_history_empty_gives_initial_state() {
    let engine = ScoreEngine::new();
    let history = engine.export_history();
    assert!(history.commands.is_empty());
    let restored = ScoreEngine::from_history(history).unwrap();
    assert_eq!(restored.score.settings.tempo_bpm, 120);
}

#[test]
fn replace_score_then_export_history() {
    let mut engine = ScoreEngine::new();
    let s = Score::new("Custom", 90, 3, 4, 2, 4);
    engine.replace_score(s);
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 60 }))
        .unwrap();
    let history = engine.export_history();
    assert_eq!(history.initial_score.settings.tempo_bpm, 90);
    assert_eq!(history.commands.len(), 1);
    let restored = ScoreEngine::from_history(history).unwrap();
    assert_eq!(restored.score.settings.tempo_bpm, 60);
}

#[test]
fn new_score_command_replaces_score() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::NewScore(NewScoreCmd {
            title: "Sonata".into(),
            composer: "Bach".into(),
            tempo_bpm: 80,
            time_numerator: 3,
            time_denominator: 4,
            key_fifths: -1,
            measure_count: 12,
            template: None,
        }))
        .unwrap();
    assert_eq!(engine.score.metadata.title, "Sonata");
    assert_eq!(engine.score.measure_count(), 12);
}

#[test]
fn respell_score_to_key_uses_key_signature() {
    use crate::model::commands::{AddNoteCmd, RespellScoreToKeyCmd};
    use crate::model::notation::KeySignature;
    use crate::model::pitch::Step;
    let mut engine = ScoreEngine::new();
    // Set Bb major (2 flats, fifths = -2) → prefer_flat = true
    engine.score.settings.key_signature = KeySignature {
        fifths: -2,
        mode: "major".to_string(),
    };
    engine
        .apply(Command::AddNote(AddNoteCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            voice: 0,
            position: 0,
            pitch: Some(crate::model::pitch::Pitch::with_alter(Step::C, 4, 1)), // C#4
            duration: crate::model::duration::Duration::Quarter,
            dot_count: 0,
            is_rest: false,
            tuplet: None,
        }))
        .unwrap();
    engine
        .apply(Command::RespellScoreToKey(RespellScoreToKeyCmd {}))
        .unwrap();
    let pitch = &engine.score.parts[0].staves[0].measures[0].voices[0][0].pitches[0];
    assert_eq!(pitch.step, Step::D);
    assert_eq!(pitch.alter, -1); // Db4
}

#[test]
fn begin_end_slur_creates_slur() {
    use crate::model::commands::AddNoteCmd;
    use crate::model::duration::Duration;
    use crate::model::pitch::{Pitch, Step};
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::AddNote(AddNoteCmd {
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
        }))
        .unwrap();
    engine
        .apply(Command::AddNote(AddNoteCmd {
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
        }))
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
    engine.begin_slur(start).unwrap();
    engine.end_slur(end).unwrap();
    assert!(engine.score.parts[0].staves[0].measures[0].voices[0][0].slur_start);
    assert!(engine.score.parts[0].staves[0].measures[0].voices[0][1].slur_end);
}

#[test]
fn end_slur_without_begin_returns_error() {
    let mut engine = ScoreEngine::new();
    let end = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let result = engine.end_slur(end);
    assert!(result.is_err());
}

// ── SetStem ───────────────────────────────────────────────────────────────

#[test]
fn set_stem_sets_and_clears() {
    use crate::model::commands::AddNoteCmd;
    use crate::model::duration::Duration;
    use crate::model::pitch::{Pitch, Step};
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::AddNote(AddNoteCmd {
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
        }))
        .unwrap();
    let addr = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    engine.set_stem(addr.clone(), Some(true)).unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].stem_up,
        Some(true)
    );
    engine.set_stem(addr.clone(), Some(false)).unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].stem_up,
        Some(false)
    );
    engine.set_stem(addr, None).unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].stem_up,
        None
    );
}

#[test]
fn set_stem_is_undoable() {
    use crate::model::commands::AddNoteCmd;
    use crate::model::duration::Duration;
    use crate::model::pitch::{Pitch, Step};
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::AddNote(AddNoteCmd {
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
        }))
        .unwrap();
    let addr = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    engine.set_stem(addr, Some(true)).unwrap();
    engine.undo().unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].stem_up,
        None
    );
}

#[test]
fn set_arpeggio_is_undoable() {
    use crate::model::commands::AddNoteCmd;
    use crate::model::duration::Duration;
    use crate::model::pitch::{Pitch, Step};
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::AddNote(AddNoteCmd {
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
        }))
        .unwrap();
    let addr = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    engine.set_arpeggio(addr.clone(), Some(true)).unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].arpeggiate,
        Some(true)
    );
    engine.undo().unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].arpeggiate,
        None
    );
    engine.redo().unwrap();
    assert_eq!(
        engine.score.parts[0].staves[0].measures[0].voices[0][0].arpeggiate,
        Some(true)
    );
}

// ── command_key ───────────────────────────────────────────────────────────

#[test]
fn undo_key_returns_key_string() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    assert_eq!(engine.undo_key(), Some("SetTempo".to_string()));
    assert!(engine.redo_key().is_none());
}

#[test]
fn redo_key_after_undo() {
    let mut engine = ScoreEngine::new();
    engine
        .apply(Command::SetTempo(SetTempoCmd { bpm: 140 }))
        .unwrap();
    engine.undo().unwrap();
    assert!(engine.undo_key().is_none());
    assert_eq!(engine.redo_key(), Some("SetTempo".to_string()));
}

// ── batch_apply_labeled ───────────────────────────────────────────────────

#[test]
fn batch_apply_labeled_sets_undo_key() {
    let mut engine = ScoreEngine::new();
    engine
        .batch_apply_labeled(vec![Command::SetTempo(SetTempoCmd { bpm: 140 })], "ApplyAI")
        .unwrap();
    assert_eq!(engine.undo_key(), Some("ApplyAI".to_string()));
}

#[test]
fn batch_apply_labeled_empty_is_noop() {
    let mut engine = ScoreEngine::new();
    engine.batch_apply_labeled(vec![], "ApplyAI").unwrap();
    assert!(engine.undo_key().is_none());
}
