use super::*;

#[test]
#[cfg(feature = "musicxml")]
fn native_web_voice_leading_quartets_match_analysis_and_cli_shape() {
    let score_json = parse_musicxml(include_str!(
        "../../../../tests/fixtures/voice_leading_crossbar.musicxml"
    ))
    .unwrap();
    let score: Score = serde_json::from_str(&score_json).unwrap();
    let output: serde_json::Value =
        serde_json::from_str(&analyze_voice_leading_quartets(&score_json).unwrap()).unwrap();
    assert_eq!(
        output["score_fingerprint"],
        acorde_analysis::score_fingerprint(&score)
    );
    assert_eq!(
        output["quartets"],
        serde_json::to_value(acorde_analysis::analyze_voice_leading_quartets(&score)).unwrap()
    );
    assert_eq!(output["quartets"].as_array().unwrap().len(), 3);
}

#[test]
#[cfg(all(feature = "musicxml", feature = "learned-models"))]
fn selection_chordify_and_learned_cadences_match_native() {
    let score_json = parse_musicxml(include_str!(
        "../../../../tests/fixtures/voice_leading_crossbar.musicxml"
    ))
    .unwrap();
    let score: Score = serde_json::from_str(&score_json).unwrap();
    let selection = r#"{"voices":[0],"measures":[0,0]}"#;
    let selected: Score =
        serde_json::from_str(&select_score(&score_json, selection).unwrap()).unwrap();
    let native = acorde_analysis::select_score(
        &score,
        &acorde_analysis::ScoreSelection::new()
            .with_voices([0])
            .with_measures(0, 0),
    )
    .unwrap();
    assert_eq!(
        acorde_analysis::chordify(&selected),
        acorde_analysis::chordify(&native)
    );
    let chords: Score = serde_json::from_str(&chordify_score(&score_json).unwrap()).unwrap();
    assert_eq!(chords.parts[0].staves.len(), 2);
    let cadences: serde_json::Value =
        serde_json::from_str(&analyze_learned_cadences(&score_json).unwrap()).unwrap();
    assert_eq!(
        cadences["learned_cadences"],
        serde_json::to_value(acorde_analysis::analyze_learned_cadences(&score)).unwrap()
    );
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn chord_plan_and_proposal_json_match_native_contracts() {
    let mut score = Score::new("chord plan JSON", 120, 4, 4, 0, 1);
    let mut note = acorde_core::Note::new(
        acorde_core::Pitch::from_midi(60, false),
        acorde_core::Duration::Whole,
    );
    note.chord_symbol = acorde_core::detect_chord(&[
        acorde_core::Pitch::from_midi(60, false),
        acorde_core::Pitch::from_midi(64, false),
        acorde_core::Pitch::from_midi(67, false),
    ]);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let input = score_to_json(&score).unwrap();
    let wasm_extracted: serde_json::Value =
        serde_json::from_str(&extract_chord_plan(&input, "{}").unwrap()).unwrap();
    let native_extracted =
        serde_json::to_value(acorde_core::extract_chord_plan(&score, &Default::default())).unwrap();
    assert_eq!(wasm_extracted, native_extracted);
    let source_plan = native_extracted["plan"].clone();
    let request = serde_json::json!({"source_plan":source_plan});
    let wasm_proposals: serde_json::Value =
        serde_json::from_str(&suggest_chord_plans(&input, &request.to_string()).unwrap()).unwrap();
    let native_request: acorde_core::ChordProposalRequest =
        serde_json::from_value(request).unwrap();
    let native_proposals =
        serde_json::to_value(acorde_core::suggest_chord_plans(&score, &native_request)).unwrap();
    assert_eq!(wasm_proposals, native_proposals);
    assert_eq!(wasm_proposals["candidates"][0]["id"], "provided-v1");
    let wasm_assessment: serde_json::Value = serde_json::from_str(
        &assess_chord_presets(&input, &serde_json::to_string(&native_request).unwrap()).unwrap(),
    )
    .unwrap();
    let native_assessment =
        serde_json::to_value(acorde_core::assess_chord_presets(&score, &native_request)).unwrap();
    assert_eq!(wasm_assessment, native_assessment);
    let resolved = wasm_proposals["candidates"][0]["resolved"].to_string();
    let replay: serde_json::Value = serde_json::from_str(
        &arrange_from_chord_proposal(&input, &resolved, "held-chord").unwrap(),
    )
    .unwrap();
    assert!(replay["diagnostics"].as_array().unwrap().is_empty());
    assert!(replay["arrangement"]["score"].is_object());
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn long_abc_melody_chord_proposals_replay_through_json_api() {
    for count in [129, 261] {
        let abc = format!("X:1\nM:4/4\nL:1/4\nK:C\n{}", "C D E F|".repeat(count));
        let score = parse_abc(&abc).unwrap();
        let proposals: serde_json::Value =
            serde_json::from_str(&suggest_chord_plans(&score, "{}").unwrap()).unwrap();
        assert!(
            proposals["diagnostics"].as_array().unwrap().is_empty(),
            "{proposals}"
        );
        let resolved = proposals["candidates"][0]["resolved"].to_string();
        let replay: serde_json::Value = serde_json::from_str(
            &arrange_from_chord_proposal(&score, &resolved, "held-chord").unwrap(),
        )
        .unwrap();
        assert!(
            replay["diagnostics"].as_array().unwrap().is_empty(),
            "{replay}"
        );
        assert!(replay["arrangement"]["score"].is_object());
    }
}

#[test]
fn viewer_auto_beam_json_is_opt_in_and_preserves_playback() {
    let mut score = Score::new("viewer beams", 120, 4, 4, 1, 1);
    score.parts[0].staves[0].measures[0].voices[0] = (0..4)
        .map(|_| {
            acorde_core::Note::new(
                acorde_core::Pitch::from_midi(60, false),
                acorde_core::Duration::Eighth,
            )
        })
        .collect();
    let before = serde_json::to_value(&score).unwrap();
    let playback_before = acorde_core::to_playback_events(&score, &Default::default());
    let standard = render_svg_from_json(&score, "{}").unwrap();
    let auto = render_svg_from_json(&score, r#"{"auto_beam_unmarked":true}"#).unwrap();
    assert!(!standard.contains("acorde-beam"));
    assert_eq!(auto.matches("class=\"acorde-beam\"").count(), 2);
    assert_eq!(serde_json::to_value(&score).unwrap(), before);
    assert_eq!(
        serde_json::to_value(acorde_core::to_playback_events(&score, &Default::default())).unwrap(),
        serde_json::to_value(playback_before).unwrap()
    );
}

#[cfg(feature = "musicxml")]
#[test]
fn applied_auto_beams_agree_between_svg_and_musicxml() {
    let mut score = Score::new("composed", 120, 3, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = (0..6)
        .map(|_| {
            acorde_core::Note::new(
                acorde_core::Pitch::from_midi(67, false),
                acorde_core::Duration::Eighth,
            )
        })
        .collect();
    let beamed = apply_auto_beams(&serde_json::to_string(&score).unwrap()).unwrap();
    let svg = render_score_svg(&beamed, "{}").unwrap();
    assert_eq!(svg.matches("class=\"acorde-beam\"").count(), 3);
    let xml = serialize_musicxml(&beamed).unwrap();
    assert_eq!(xml.matches("<beam number=\"1\">begin</beam>").count(), 3);
    assert_eq!(xml.matches("<beam number=\"1\">end</beam>").count(), 3);
    // Applying again changes nothing: the voice is now authored.
    assert_eq!(apply_auto_beams(&beamed).unwrap(), beamed);
}

#[cfg(feature = "omr")]
fn synthetic_omr_png() -> Vec<u8> {
    use png::{BitDepth, ColorType, Encoder};

    let (width, height) = (160_u32, 70_u32);
    let mut pixels = vec![255_u8; (width * height) as usize];
    let mut darken = |x: u32, y: u32| pixels[(y * width + x) as usize] = 0;
    for y in [20, 25, 30, 35, 40] {
        for x in 8..152 {
            darken(x, y);
        }
    }
    for x in [8, 80, 151] {
        for y in 20..41 {
            darken(x, y);
        }
    }
    for center_x in [35, 115] {
        for y in 27..34 {
            for x in center_x - 4..=center_x + 4 {
                let dx = x as i32 - center_x as i32;
                let dy = y as i32 - 30;
                if dx * dx + dy * dy <= 16 {
                    darken(x, y);
                }
            }
        }
    }
    let mut encoded = Vec::new();
    let mut encoder = Encoder::new(&mut encoded, width, height);
    encoder.set_color(ColorType::Grayscale);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels).unwrap();
    drop(writer);
    encoded
}

#[test]
#[cfg(feature = "omr")]
fn omr_png_report_is_available_without_a_wasm_runtime() {
    let config = serde_json::to_string(&acorde_omr::RecognitionConfig::default()).unwrap();
    let report: serde_json::Value =
        serde_json::from_str(&recognize_omr_png_json(&synthetic_omr_png(), &config).unwrap())
            .unwrap();
    assert_eq!(report["proposal"]["contract_version"], 1);
    assert_eq!(
        report["proposal"]["measures"].as_array().map(Vec::len),
        Some(2)
    );
}

#[test]
fn score_roundtrip_via_json() {
    let score = Score::default();
    let json = score_to_json(&score).unwrap();
    let back: Score = serde_json::from_str(&json).unwrap();
    assert_eq!(score.id, back.id);
}

#[test]
fn engine_default_score_has_parts() {
    let engine = ScoreEngine::new();
    // score_to_json calls serde but not JsValue, safe on native
    let json = serde_json::to_string(&engine.inner.score).unwrap();
    assert!(json.contains("parts"));
}

#[test]
fn engine_respells_one_staff_region_with_typed_policy() {
    let mut score = Score::new("Respell", 120, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::with_alter(acorde_core::Step::C, 4, 1),
            acorde_core::Duration::Whole,
        )];
    }
    let mut engine = ScoreEngine::new();
    engine.inner.try_replace_score(score).unwrap();
    let hint = engine.respell_staff_region(0, 0, 1, 2, "flat").unwrap();
    assert!(hint.contains("\"playback_dirty\":true"));
    let spelling = |engine: &ScoreEngine, measure: usize| {
        let pitch =
            &engine.inner.score.parts[0].staves[0].measures[measure].voices[0][0].pitches[0];
        (pitch.step.clone(), pitch.alter)
    };
    assert_eq!(spelling(&engine, 0), (acorde_core::Step::C, 1));
    assert_eq!(spelling(&engine, 1), (acorde_core::Step::D, -1));
}

#[test]
fn engine_version_increments_on_apply() {
    use acorde_core::Command;
    let mut engine = ScoreEngine::new();
    let v0 = engine.get_version();
    let cmd = Command::SetTempo(acorde_core::SetTempoCmd { bpm: 120 });
    let cmd_json = serde_json::to_string(&cmd).unwrap();
    engine.apply(&cmd_json).unwrap();
    assert_eq!(engine.get_version(), v0 + 1);
}

#[test]
fn playback_json_exposes_typed_source_address() {
    let mut score = Score::new("Playback", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 4),
        acorde_core::Duration::Quarter,
    )];
    score.parts[0]
        .midi_control_changes
        .push(acorde_core::MidiControlChange {
            tick: 480,
            channel: 2,
            controller: 64,
            value: 127,
        });
    score.parts[0]
        .midi_pitch_bends
        .push(acorde_core::MidiPitchBend {
            tick: 480,
            channel: 2,
            value: -512,
        });
    score.parts[0]
        .midi_program_changes
        .push(acorde_core::MidiProgramChange {
            tick: 480,
            channel: 2,
            program: 41,
        });
    score.parts[0]
        .midi_aftertouch
        .push(acorde_core::MidiAftertouch {
            tick: 480,
            channel: 2,
            key: Some(64),
            value: 88,
        });
    score.parts[0]
        .midi_pitch_bends
        .push(acorde_core::MidiPitchBend {
            tick: 480,
            channel: 2,
            value: -512,
        });
    score.parts[0]
        .midi_program_changes
        .push(acorde_core::MidiProgramChange {
            tick: 480,
            channel: 2,
            program: 41,
        });
    score.parts[0]
        .midi_aftertouch
        .push(acorde_core::MidiAftertouch {
            tick: 480,
            channel: 2,
            key: Some(64),
            value: 88,
        });
    let score_json = serde_json::to_string(&score).unwrap();
    let options_json = "{}";
    let events: Vec<acorde_core::PlaybackEvent> =
        serde_json::from_str(&to_playback_events_ex(&score_json, options_json).unwrap()).unwrap();
    assert_eq!(events[0].address.as_deref(), Some("0:0:0:0:0"));
    assert_eq!(events[0].source.as_ref().map(|source| source.note), Some(0));
}

#[test]
fn wasm_json_preserves_dense_editing_semantics_and_sparse_voice_playback() {
    use acorde_core::{
        CrossStaff, Duration, NotationSpanner, NotationSpannerKind, Note, NoteAddr, Pitch, Step,
    };
    let mut score = Score::new("WASM semantics", 120, 4, 4, 0, 1);
    let mut chord = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    chord.pitches.push(Pitch::new(Step::E, 4));
    chord.cross_staff = Some(CrossStaff {
        target_staff: 1,
        target_voice: Some(0),
    });
    let mut grace = Note::new(Pitch::new(Step::D, 4), Duration::Eighth);
    grace.is_grace = true;
    score.parts[0].staves[0].measures[0].voices[2] = vec![grace, chord];
    score.parts[0].staves[0].measures[0].source_voice_numbers[2] = Some(7);
    score.spanners.push(NotationSpanner::new(
        "cross-staff-slur",
        NotationSpannerKind::Slur,
        NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 2,
            note: 1,
        },
        NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 2,
            note: 1,
        },
    ));

    let json = score_to_json(&score).expect("score serializes");
    let restored: Score = serde_json::from_str(&json).expect("score deserializes");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].source_voice_numbers[2],
        Some(7)
    );
    assert_eq!(restored.spanners, score.spanners);
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[2][1].cross_staff,
        score.parts[0].staves[0].measures[0].voices[2][1].cross_staff
    );

    let events =
        acorde_core::to_playback_events(&restored, &acorde_core::PlaybackOptions::default());
    assert_eq!(events.len(), 3, "written grace sounds and chord expands");
    assert_eq!(events[0].source.as_ref().map(|source| source.note), Some(0));
    assert_eq!(events[0].time_beats, 0.0);
    assert_eq!(events[1].time_beats, 0.125);
    assert_eq!(events[2].time_beats, 0.125);
    assert!(
        events
            .iter()
            .all(|event| event.source_voice_number == Some(7))
    );
}

#[test]
fn expressive_edit_commands_roundtrip_through_wasm_json_and_history() {
    use acorde_core::{
        ChordSymbol, CrossStaff, ScoreTemplate, SetChordSymbolCmd, SetCrossStaffCmd, SetGraceCmd,
    };

    let mut engine = ScoreEngine::new();
    let mut score = Score::template(ScoreTemplate::Piano);
    for staff in &mut score.parts[0].staves {
        staff.measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 4),
            acorde_core::Duration::Quarter,
        )];
    }
    engine
        .replace_score(&serde_json::to_string(&score).unwrap())
        .unwrap();
    let chord = Command::SetChordSymbol({
        let mut value = SetChordSymbolCmd::default();
        value.part_index = 0;
        value.staff_index = 0;
        value.measure_index = 0;
        value.voice = 0;
        value.note_index = 0;
        value.chord = Some({
            let mut value = ChordSymbol::default();
            value.root = "C".into();
            value.kind = "major".into();
            value.placement = Some("above".into());
            value
        });
        value
    });
    let grace = Command::SetGrace({
        let mut value = SetGraceCmd::default();
        value.part_index = 0;
        value.staff_index = 0;
        value.measure_index = 0;
        value.voice = 0;
        value.note_index = 0;
        value.is_grace = true;
        value.slash = true;
        value
    });
    let cross_staff = Command::SetCrossStaff({
        let mut value = SetCrossStaffCmd::default();
        value.part_index = 0;
        value.staff_index = 0;
        value.measure_index = 0;
        value.voice = 0;
        value.note_index = 0;
        value.placement = Some(CrossStaff {
            target_staff: 1,
            target_voice: Some(1),
        });
        value
    });

    for command in [chord, grace, cross_staff] {
        engine
            .apply(&serde_json::to_string(&command).unwrap())
            .unwrap();
    }
    let changed: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    let note = &changed.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(
        note.chord_symbol
            .as_ref()
            .map(|symbol| symbol.root.as_str()),
        Some("C")
    );
    assert!(note.is_grace && note.grace_slash);
    assert_eq!(
        note.cross_staff
            .as_ref()
            .map(|placement| placement.target_staff),
        Some(1)
    );

    engine.undo().unwrap();
    engine.undo().unwrap();
    engine.undo().unwrap();
    let restored: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    let note = &restored.parts[0].staves[0].measures[0].voices[0][0];
    assert!(note.chord_symbol.is_none());
    assert!(!note.is_grace && note.cross_staff.is_none());
}

#[test]
fn wasm_json_remaps_cross_staff_spanner_through_sparse_voice_insertion() {
    use acorde_core::{
        AddNoteCmd, AddSpannerCmd, Duration, NotationSpanner, NotationSpannerKind, Note, NoteAddr,
        Pitch, ScoreTemplate, Step,
    };

    let mut score = Score::template(ScoreTemplate::Piano);
    for staff in &mut score.parts[0].staves {
        staff.measures[0].voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    }
    score.parts[0].staves[0].measures[0].source_voice_numbers[0] = Some(7);

    let spanner = {
        let mut value = NotationSpanner::new(
            "wasm-cross-staff",
            NotationSpannerKind::Slur,
            NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 0,
            },
            NoteAddr {
                part: 0,
                staff: 1,
                measure: 0,
                voice: 0,
                note: 0,
            },
        );
        value.number = Some(1);
        value
    };
    let insertion = Command::AddNote({
        let mut value = AddNoteCmd::default();
        value.part_index = 0;
        value.staff_index = 0;
        value.measure_index = 0;
        value.voice = 0;
        value.position = 0;
        value.pitch = Some(Pitch::new(Step::D, 4));
        value.duration = Duration::Quarter;
        value.dot_count = 0;
        value.is_rest = false;
        value.tuplet = None;
        value
    });

    let mut engine = ScoreEngine::new();
    engine
        .replace_score(&serde_json::to_string(&score).unwrap())
        .unwrap();
    for command in [Command::AddSpanner(AddSpannerCmd { spanner }), insertion] {
        engine
            .apply(&serde_json::to_string(&command).unwrap())
            .unwrap();
    }

    let changed: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(
        changed.parts[0].staves[0].measures[0].source_voice_numbers[0],
        Some(7)
    );
    let span = &changed.spanners[0];
    assert_eq!(span.start.note, 1);
    assert_eq!((span.end.staff, span.end.voice, span.end.note), (1, 0, 0));

    engine.undo().unwrap();
    let undone: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(undone.spanners[0].start.note, 0);
    engine.redo().unwrap();
    let redone: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(redone.spanners[0].start.note, 1);
}

#[test]
fn tab_position_command_roundtrips_through_json() {
    let command = acorde_core::Command::SetTabPosition({
        let mut value = acorde_core::SetTabPositionCmd::default();
        value.part_index = 0;
        value.staff_index = 0;
        value.measure_index = 0;
        value.voice = 0;
        value.note_index = 0;
        value.position = Some(acorde_core::TabPosition { string: 2, fret: 3 });
        value
    });
    let json = serde_json::to_string(&command).unwrap();
    let decoded: acorde_core::Command = serde_json::from_str(&json).unwrap();
    assert_eq!(acorde_core::command_key(&decoded), "SetTabPosition");
}

#[test]
fn part_reorder_command_is_available_through_json_engine_api() {
    let mut engine = ScoreEngine::new();
    let add = acorde_core::Command::AddPart({
        let mut value = acorde_core::AddPartCmd::default();
        value.name = "Flute".into();
        value.short_name = "Fl.".into();
        value.clefs = vec!["Treble".into()];
        value.midi_channel = 1;
        value.midi_program = 73;
        value
    });
    engine.apply(&serde_json::to_string(&add).unwrap()).unwrap();
    let reorder =
        acorde_core::Command::ReorderParts(acorde_core::ReorderPartsCmd { order: vec![1, 0] });
    engine
        .apply(&serde_json::to_string(&reorder).unwrap())
        .unwrap();
    let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(score.parts[0].name, "Flute");
}

#[test]
fn object_style_override_command_is_available_through_json_engine_api() {
    let mut engine = ScoreEngine::new();
    let score_text = acorde_core::Command::SetScoreText(acorde_core::SetScoreTextCmd {
        text_index: 0,
        text: Some(acorde_core::StyledText::new(
            acorde_core::TextStyle::Expression,
            "dolce",
        )),
    });
    engine
        .apply(&serde_json::to_string(&score_text).unwrap())
        .unwrap();

    let styles =
        acorde_core::Command::SetObjectStyleOverrides(acorde_core::SetObjectStyleOverridesCmd {
            overrides: vec![acorde_core::ObjectStyleOverride {
                target: acorde_core::ObjectStyleTarget::ScoreText { text_index: 0 },
                property: acorde_core::ViewStyleProperty::TextScale,
                value: 1.25,
                provenance: None,
            }],
        });
    engine
        .apply(&serde_json::to_string(&styles).unwrap())
        .unwrap();
    let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(score.object_style_overrides.len(), 1);
    engine.undo().unwrap();
    let restored: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert!(restored.object_style_overrides.is_empty());
}

#[test]
fn tablature_config_command_is_available_through_json_engine_api() {
    let command = acorde_core::Command::SetTablatureConfig(acorde_core::SetTablatureConfigCmd {
        part_index: 0,
        staff_index: 0,
        config: Some(acorde_core::TablatureConfig {
            lines: 6,
            tuning_midi: vec![40, 45, 50, 55, 59, 64],
            capo: 2,
        }),
    });
    let command_json = serde_json::to_string(&command).unwrap();
    let mut engine = ScoreEngine::new();
    engine.apply(&command_json).unwrap();
    let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(
        score.parts[0].staves[0]
            .tablature
            .as_ref()
            .map(|tab| tab.capo),
        Some(2)
    );
}

#[test]
fn section_break_command_is_available_through_json_boundary() {
    let score = Score::new("sections", 120, 4, 4, 0, 3);
    let command = acorde_core::Command::SetSectionBreak(acorde_core::SetSectionBreakCmd {
        measure_index: 1,
        value: true,
    });
    let result = apply_score_command(
        &serde_json::to_string(&score).unwrap(),
        &serde_json::to_string(&command).unwrap(),
    )
    .unwrap();
    let result: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert_eq!(
        result["score"]["parts"][0]["staves"][0]["measures"][1]["section_break"],
        true
    );
    assert_eq!(result["hint"]["scope"], "Global");
}

#[test]
fn typed_tablature_config_engine_api_supports_clear_and_undo() {
    let mut engine = ScoreEngine::new();
    engine
        .set_tablature_config(
            0,
            0,
            r#"{"lines":6,"tuning_midi":[40,45,50,55,59,64],"capo":2}"#,
        )
        .unwrap();
    let configured: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(
        configured.parts[0].staves[0]
            .tablature
            .as_ref()
            .map(|tab| tab.lines),
        Some(6)
    );

    engine.set_tablature_config(0, 0, "null").unwrap();
    let cleared: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert!(cleared.parts[0].staves[0].tablature.is_none());
    engine.undo().unwrap();
    let restored: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(
        restored.parts[0].staves[0]
            .tablature
            .as_ref()
            .map(|tab| tab.capo),
        Some(2)
    );
}

#[test]
fn measure_text_command_is_available_through_json_engine_api() {
    let command = acorde_core::Command::SetMeasureText({
        let mut value = acorde_core::SetMeasureTextCmd::default();
        value.part_index = 0;
        value.staff_index = 0;
        value.measure_index = 0;
        value.text_index = 0;
        value.text = Some(acorde_core::StyledText::new(
            acorde_core::TextStyle::RehearsalMark,
            "A".to_owned(),
        ));
        value
    });
    let command_json = serde_json::to_string(&command).unwrap();
    let mut engine = ScoreEngine::new();
    engine.apply(&command_json).unwrap();
    let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(score.parts[0].staves[0].measures[0].texts[0].text, "A");
    engine.undo().unwrap();
    let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert!(score.parts[0].staves[0].measures[0].texts.is_empty());
    engine.redo().unwrap();
    let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0].texts[0].style,
        acorde_core::TextStyle::RehearsalMark
    );
}

#[test]
fn score_text_command_is_available_through_json_engine_api() {
    let command = acorde_core::Command::SetScoreText(acorde_core::SetScoreTextCmd {
        text_index: 0,
        text: Some({
            let mut value = acorde_core::StyledText::new(
                acorde_core::TextStyle::Expression,
                "Prelude".to_owned(),
            );
            value.offset_x = Some(12.0);
            value.offset_y = Some(-8.0);
            value
        }),
    });
    let command_json = serde_json::to_string(&command).unwrap();
    let mut engine = ScoreEngine::new();
    engine.apply(&command_json).unwrap();
    let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(score.texts[0].text, "Prelude");
    assert_eq!(score.texts[0].offset_x, Some(12.0));
    engine.undo().unwrap();
    let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert!(score.texts.is_empty());
    engine.redo().unwrap();
    let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(score.texts[0].style, acorde_core::TextStyle::Expression);
}

#[test]
fn typed_harmony_range_api_sets_and_clears_endpoint() {
    let mut score = Score::new("Harmony", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 4),
        acorde_core::Duration::Whole,
    )];
    score.parts[0].staves[0].measures[1].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::G, 4),
        acorde_core::Duration::Whole,
    )];
    score.parts[0].staves[0].measures[0].voices[0][0].chord_symbol = Some({
        let mut value = acorde_core::ChordSymbol::default();
        value.root = "C".to_owned();
        value.kind = "major".to_owned();
        value.extender = true;
        value
    });

    let mut engine = ScoreEngine::new();
    let score_json = serde_json::to_string(&score).unwrap();
    engine.replace_score(&score_json).unwrap();
    engine
        .set_harmony_range(
            r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#,
            r#"{"part":0,"staff":0,"measure":1,"voice":0,"note":0}"#,
        )
        .unwrap();
    let changed: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(
        changed.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .as_ref()
            .and_then(|chord| chord.range_end.as_ref())
            .map(|end| end.measure),
        Some(1)
    );
    engine
        .set_harmony_range(
            r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#,
            "null",
        )
        .unwrap();
    let cleared: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert!(
        cleared.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .as_ref()
            .is_some_and(|chord| chord.range_end.is_none())
    );
}

#[test]
fn score_patch_json_roundtrip_applies_changes() {
    let mut before = Score::new("Before", 120, 4, 4, 0, 1);
    let mut after = before.clone();
    after.metadata.title = "After".to_string();
    after.settings.tempo_bpm = 96;
    after.texts.push(acorde_core::StyledText::new(
        acorde_core::TextStyle::Expression,
        "Prelude".to_owned(),
    ));
    let patches = acorde_core::score_patch(&before, &after);
    let json = serde_json::to_string(&patches).unwrap();
    let decoded: Vec<acorde_core::ScorePatch> = serde_json::from_str(&json).unwrap();
    before = acorde_core::apply_patch(&before, &decoded).unwrap();
    assert_eq!(before.metadata.title, "After");
    assert_eq!(before.settings.tempo_bpm, 96);
    assert_eq!(before.texts[0].text, "Prelude");
}

#[test]
fn stateless_command_boundary_returns_changed_score_and_hint() {
    let score = Score::default();
    let command = acorde_core::Command::SetNotePlacement({
        let mut value = acorde_core::SetNotePlacementCmd::default();
        value.part_index = 0;
        value.staff_index = 0;
        value.measure_index = 0;
        value.voice = 0;
        value.note_index = 0;
        value.offset_x = Some(8.0);
        value.offset_y = Some(-2.0);
        value.relative_x = None;
        value.relative_y = None;
        value
    });
    let result = apply_score_command(
        &serde_json::to_string(&score).unwrap(),
        &serde_json::to_string(&command).unwrap(),
    )
    .unwrap();
    let value: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert_eq!(
        value["score"]["parts"][0]["staves"][0]["measures"][0]["voices"][0][0]["offset_x"],
        8.0
    );
    assert_eq!(value["hint"]["layout_dirty"], true);
}

#[test]
fn structural_change_plan_is_available_to_wasm_hosts() {
    use acorde_core::{Duration, ImplodeStavesCmd, Note, Pitch, ScoreTemplate, Step};

    let mut score = Score::template(ScoreTemplate::Piano);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 5), Duration::Whole)];
    score.parts[0].staves[1].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::E, 3), Duration::Whole)];
    let command = Command::ImplodeStaves({
        let mut value = ImplodeStavesCmd::default();
        value.part_index = 0;
        value.source_staves = vec![0, 1];
        value.target_staff = 0;
        value.start_measure = 0;
        value.end_measure = 0;
        value
    });
    let result = plan_structural_change(
        &serde_json::to_string(&score).unwrap(),
        &serde_json::to_string(&command).unwrap(),
    )
    .unwrap();
    let plan: acorde_core::StructuralChangePlan = serde_json::from_str(&result).unwrap();
    assert!(plan.can_apply);
    assert_eq!(plan.command_key, "ImplodeStaves");
}

#[test]
#[cfg(all(feature = "musicxml", feature = "mei", feature = "midi"))]
fn native_web_format_boundaries_preserve_a_reparsable_score() {
    let abc = include_str!("../../../../tests/fixtures/sample.abc");
    let original = parse_abc(abc).expect("ABC imports through the public boundary");
    let baseline = score_statistics(&original).unwrap();
    assert!(baseline.contains("note_count"));
    assert!(parse_abc_report(abc).unwrap().contains("diagnostics"));

    let xml = serialize_musicxml(&original).unwrap();
    let from_xml = parse_musicxml(&xml).unwrap();
    assert!(parse_musicxml_report(&xml).unwrap().contains("diagnostics"));
    assert!(
        parse_musicxml_render_svg(&xml, "{}")
            .unwrap()
            .contains("<svg")
    );
    assert!(
        serialize_musicxml_report(&original)
            .unwrap()
            .contains("output")
    );

    let mei = serialize_mei(&from_xml).unwrap();
    assert!(parse_mei(&mei).unwrap().contains("parts"));
    assert!(parse_mei_report(&mei).unwrap().contains("diagnostics"));
    assert!(parse_mei_render_svg(&mei, "{}").unwrap().contains("<svg"));
    assert!(serialize_mei_report(&from_xml).unwrap().contains("output"));

    let mscx = serialize_mscx(&original).unwrap();
    assert!(parse_mscx(&mscx).unwrap().contains("parts"));
    assert!(parse_mscx_report(&mscx).unwrap().contains("diagnostics"));
    assert!(parse_mscx_render_svg(&mscx, "{}").unwrap().contains("<svg"));
    assert!(serialize_mscx_report(&original).unwrap().contains("output"));

    let mscz = serialize_mscz(&original).unwrap();
    assert!(parse_mscz(&mscz).unwrap().contains("parts"));
    assert!(parse_mscz_report(&mscz).unwrap().contains("diagnostics"));
    assert!(parse_mscz_render_svg(&mscz, "{}").unwrap().contains("<svg"));
    assert!(serialize_mscz_report(&original).unwrap().contains("output"));

    let performance = serialize_performance_midi(&original, "").unwrap();
    assert_eq!(&performance[..4], b"MThd");
    let authored =
        serialize_performance_midi(&original, r#"{"realization_profile":"authored"}"#).unwrap();
    assert_eq!(&authored[..4], b"MThd");

    let midi = serialize_midi(&original).unwrap();
    assert!(parse_midi(&midi).unwrap().contains("parts"));
    assert!(parse_midi_report(&midi).unwrap().contains("diagnostics"));
    assert!(parse_midi_render_svg(&midi, "{}").unwrap().contains("<svg"));
    assert!(serialize_midi_report(&original).unwrap().contains("output"));
    assert!(
        serialize_midi_region(&original, 0, 0)
            .unwrap()
            .starts_with(b"MThd")
    );

    let exported_abc = serialize_abc(&original).unwrap();
    assert!(parse_abc(&exported_abc).unwrap().contains("parts"));
    assert!(serialize_abc_report(&original).unwrap().contains("output"));
}

#[test]
#[cfg(feature = "musicxml")]
fn shared_unison_playback_binding_retains_sources() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>A</step><octave>3</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note><backup><duration>4</duration></backup><note><pitch><step>A</step><octave>3</octave></pitch><duration>4</duration><voice>2</voice><type>whole</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    let ordinary: Vec<acorde_core::PlaybackEvent> =
        serde_json::from_str(&to_playback_events_ex(&score, "{}").unwrap()).unwrap();
    let shared: Vec<acorde_core::SharedUnisonPlaybackEvent> =
        serde_json::from_str(&to_playback_events_shared_unisons(&score, "{}").unwrap()).unwrap();
    assert_eq!(ordinary.len(), 2);
    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0].sources.len(), 2);
}

#[test]
fn native_web_playback_and_layout_boundaries_agree_on_one_score() {
    let score = parse_abc("X:1\nT:Timing\nM:4/4\nL:1/4\nK:C\nCDEF|GABc|\n").unwrap();
    let events = to_playback_events_ex(&score, "{}").unwrap();
    assert_eq!(
        serde_json::from_str::<Vec<acorde_core::PlaybackEvent>>(&events)
            .unwrap()
            .len(),
        8
    );
    #[allow(deprecated)]
    let legacy = to_playback_events(&score, 0, "[]").unwrap();
    assert_eq!(events, legacy);
    let tolerance =
        serde_json::to_string(&acorde_core::PlaybackTimingTolerance::default()).unwrap();
    let comparison = compare_playback_timing(&events, &events, &tolerance).unwrap();
    assert!(comparison.contains("within_tolerance"));
    assert_ne!(
        compute_playback_position(&score, "{}", 0.1).unwrap(),
        "null"
    );
    assert!(score_duration_secs(&score).unwrap() > 0.0);
    assert!(score_duration_secs_region(&score, 0, 0).unwrap() > 0.0);

    let layout = compute_layout_ex(&score, r#"{"measures_per_row":2}"#).unwrap();
    #[allow(deprecated)]
    let legacy_layout = compute_layout(&score, 2, false).unwrap();
    assert_eq!(layout, legacy_layout);
    assert!(render_preflight(&score).unwrap().contains("["));
    assert!(render_score_svg(&score, "{}").unwrap().contains("<svg"));
    assert!(
        render_score_svg_with_layout(&score, &layout, "{}")
            .unwrap()
            .contains("<svg")
    );
    assert!(
        render_score_svg_row(&score, &layout, 0, "{}")
            .unwrap()
            .contains("<svg")
    );
    assert!(
        render_score_metadata(&score, &layout, "{}")
            .unwrap()
            .contains("width")
    );

    let print = serde_json::to_string(&acorde_layout::PrintPreset::A4Score.config()).unwrap();
    let physical = compute_print_layout(&score, &print).unwrap();
    assert!(physical.contains("pages"));
    let trees = export_page_render_trees(&score, &print).unwrap();
    validate_page_render_trees(&score, &trees).unwrap();
    assert!(
        !serde_json::from_str::<Vec<acorde_layout::PageRenderTree>>(&trees)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn native_web_aarden_essen_key_option_returns_all_candidates() {
    let score = parse_abc("X:1\nT:Analysis\nM:4/4\nL:1/8\nK:C\nCDEFGABc|\n").unwrap();
    let result = estimate_keys_with_aarden_essen_profile(&score).unwrap();
    let parsed: Vec<acorde_analysis::KeyEstimate> = serde_json::from_str(&result).unwrap();
    assert_eq!(parsed.len(), 30);
    assert!(
        parsed.iter().all(|estimate| {
            estimate.rule_id == "duration-weighted-aarden-essen-profile-ranking"
        })
    );
}

#[test]
fn native_web_analysis_cache_and_score_diffs_keep_the_same_evidence() {
    let score = parse_abc("X:1\nT:Analysis\nM:4/4\nL:1/4\nK:C\nCEGc|\n").unwrap();
    let result = analyze_score(&score).unwrap();
    let address = r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#;
    assert!(
        diff_analysis(&result, &result)
            .unwrap()
            .contains("changed_categories")
    );
    assert!(
        analysis_provenance(&result, address)
            .unwrap()
            .starts_with('[')
    );
    assert!(
        explain_analysis_change(&result, &result, address)
            .unwrap()
            .contains("changed_categories")
    );
    assert!(!analysis_cache_key(&score).unwrap().is_empty());
    assert!(
        compatibility_report(&score, &score)
            .unwrap()
            .contains("\"semantic_equivalent\":true")
    );
    assert_eq!(diff_scores(&score, &score).unwrap(), "[]");
    let patch = score_patch(&score, &score).unwrap();
    assert_eq!(patch, "[]");
    assert_eq!(apply_score_patch(&score, &patch).unwrap(), score);

    let mut cache = AnalysisCache::new(2).unwrap();
    assert!(cache.is_empty());
    assert_eq!(cache.capacity(), 2);
    assert_eq!(cache.analyze(&score).unwrap(), result);
    assert_eq!(cache.len(), 1);
    let scores = serde_json::to_string(&vec![
        serde_json::from_str::<Score>(&score).unwrap(),
        serde_json::from_str::<Score>(&score).unwrap(),
    ])
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Vec<serde_json::Value>>(&cache.analyze_batch(&scores).unwrap())
            .unwrap()
            .len(),
        2
    );
    assert_eq!(cache.analyze_after_edit(&score, &score).unwrap(), result);
    assert!(
        cache
            .analyze_after_edit_with_diff(&score, &result, &score)
            .unwrap()
            .contains("\"analysis\"")
    );
    assert_eq!(
        cache
            .analyze_selected_after_edit(&score, &result, &score, "[]")
            .unwrap(),
        result
    );
    let tempo = Command::SetTempo(acorde_core::SetTempoCmd { bpm: 96 });
    let edited = apply_score_command(&score, &serde_json::to_string(&tempo).unwrap()).unwrap();
    let hint = serde_json::from_str::<serde_json::Value>(&edited).unwrap()["hint"].to_string();
    assert!(
        affected_analysis_categories(&hint)
            .unwrap()
            .starts_with('[')
    );
    assert!(analysis_refresh_plan(&hint).unwrap().contains("categories"));
    assert!(
        cache
            .analyze_after_edit_with_hint(&score, &result, &score, &hint)
            .unwrap()
            .contains("\"analysis\"")
    );
    assert!(cache.stats().unwrap().contains("hits"));
    assert!(cache.invalidate(&score).unwrap());
    cache.reset_stats();
    cache.clear();
    assert!(cache.is_empty());
}

#[test]
fn native_web_engine_history_replays_edits_and_clips_voice() {
    let score = parse_abc("X:1\nT:Edit\nM:4/4\nL:1/4\nK:C\nCDEF|GABc|\n").unwrap();
    let command = Command::SetTempo(acorde_core::SetTempoCmd { bpm: 96 });
    let command_json = serde_json::to_string(&command).unwrap();
    let mut engine = ScoreEngine::new();
    engine.replace_score(&score).unwrap();
    let version = engine.get_version();
    let hint = engine.apply(&command_json).unwrap();
    assert_eq!(engine.get_version(), version + 1);
    assert!(hint.contains("playback_dirty"));
    assert_eq!(engine.get_undo_key().as_deref(), Some("SetTempo"));
    assert!(engine.get_undo_label().is_some());
    assert_eq!(command_key_from_json(&command_json).unwrap(), "SetTempo");
    engine.undo().unwrap();
    assert!(engine.get_redo_label().is_some());
    assert_eq!(engine.get_redo_key().as_deref(), Some("SetTempo"));
    engine.redo().unwrap();
    let snapshot = engine.get_score().unwrap();
    assert!(snapshot.contains("\"tempo_bpm\":96"));

    engine.copy_voice(0, 0, 0, 0).unwrap();
    engine.paste_voice(0, 0, 1, 0).unwrap();
    let copied: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_eq!(copied.parts[0].staves[0].measures[1].voices[0].len(), 4);
    let history = engine.export_history().unwrap();
    assert_eq!(
        ScoreEngine::compare_histories(&history, &history).unwrap(),
        "\"Equivalent\""
    );
    assert_eq!(
        ScoreEngine::history_conflict(&history, &history).unwrap(),
        "null"
    );
    let mut restored = ScoreEngine::new();
    restored.restore_history(&history).unwrap();
    assert_eq!(restored.get_score().unwrap(), engine.get_score().unwrap());
}

#[test]
fn native_web_clipboards_preserve_music_and_refresh_fragment_ids() {
    let score = parse_abc("X:1\nM:4/4\nL:1/4\nK:C\nCDEF|GABc|z4|z4|\n").unwrap();
    let mut engine = ScoreEngine::new();
    engine.replace_score(&score).unwrap();
    let source = acorde_core::NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let target = acorde_core::NoteAddr {
        measure: 2,
        ..source.clone()
    };
    let source_json = serde_json::to_string(&source).unwrap();
    let target_json = serde_json::to_string(&target).unwrap();

    engine.copy_range(&source_json, &source_json).unwrap();
    engine.paste_range(&target_json).unwrap();
    let pasted: acorde_core::Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    let first = &pasted.parts[0].staves[0].measures[0].voices[0];
    let copied = &pasted.parts[0].staves[0].measures[2].voices[0];
    assert_eq!(copied.len(), first.len());
    assert_eq!(
        copied.iter().map(acorde_core::Note::beats).sum::<f64>(),
        first.iter().map(acorde_core::Note::beats).sum::<f64>()
    );
    engine.undo().unwrap();

    let selection = acorde_core::ScoreFragmentSelection {
        start: source,
        end: acorde_core::NoteAddr {
            measure: 1,
            ..target.clone()
        },
    };
    let fragment =
        extract_score_fragment(&score, &serde_json::to_string(&[selection]).unwrap()).unwrap();
    engine
        .paste_score_fragment(&fragment, &target_json)
        .unwrap();
    let pasted: acorde_core::Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    let original = &pasted.parts[0].staves[0].measures[0].voices[0][0];
    let copied = &pasted.parts[0].staves[0].measures[2].voices[0][0];
    assert_eq!(copied.pitches, original.pitches);
    assert_ne!(copied.id, original.id);
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn native_web_theory_and_score_helpers_use_the_same_json_contract() {
    let score = parse_abc("X:1\nT:Theory\nM:4/4\nL:1/4\nK:C\nCEGc|\n").unwrap();
    assert!(validate_score(&score).unwrap().contains("errors"));
    let transposed = transpose_score(&score, 2).unwrap();
    assert_ne!(transposed, score);
    assert_eq!(assign_tablature_positions(&score).unwrap(), score);
    assert_eq!(
        select_fingering(&score, 0, 0, 0, 0, 0, "lowest").unwrap(),
        "null"
    );
    let part = extract_part(&score, 0).unwrap();
    assert_eq!(serde_json::from_str::<Score>(&part).unwrap().parts.len(), 1);
    assert_eq!(
        serde_json::from_str::<Score>(&merge_scores(&score, &score).unwrap())
            .unwrap()
            .parts
            .len(),
        2
    );
    assert!(
        tablature_round_trip_report(&score)
            .unwrap()
            .contains("diagnostics")
    );
    assert!(
        project_tablature_performance(&score, "{}")
            .unwrap()
            .contains("events")
    );

    let c = pitch_from_str("C4").unwrap();
    let e = pitch_from_midi(64, false).unwrap();
    assert!(interval_between(&c, &e).unwrap().contains("semitones"));
    let key = serde_json::to_string(&acorde_core::KeySignature::default()).unwrap();
    assert_eq!(key_alter_for_step(&key, "C").unwrap(), 0);
    assert!(key_contains_pitch(&key, &c).unwrap());
    assert_eq!(key_display_name(&key).unwrap(), "C major");
    let pitches = format!("[{c},{e},{}]", pitch_from_str("G4").unwrap());
    let chord = detect_chord(&pitches).unwrap();
    assert_ne!(chord, "null");
    assert_ne!(roman_numeral(&chord, &key).unwrap(), "null");
    assert_ne!(best_fit_scale(&pitches).unwrap(), "null");
    assert_eq!(clef_middle_line_midi("\"Treble\"").unwrap(), 71);
    assert!(suggested_stem_up(&pitches, "\"Treble\"").unwrap());

    let parsed: Score = serde_json::from_str(&score).unwrap();
    let measure = &parsed.parts[0].staves[0].measures[0];
    let notes = serde_json::to_string(&measure.voices[0]).unwrap();
    let time = serde_json::to_string(&measure.time_sig).unwrap();
    assert_eq!(
        serde_json::from_str::<Vec<serde_json::Value>>(&compute_beams(&notes, &time).unwrap())
            .unwrap()
            .len(),
        4
    );
    assert_eq!(measure_beats_remaining(&score, 0, 0, 0, 0).unwrap(), 0.0);
    assert_eq!(respell_score(&score, false).unwrap(), score);
    assert_eq!(respell_score_to_key(&score).unwrap(), score);
    assert!(
        analyze_for_accordion(&score)
            .unwrap()
            .contains("candidates")
    );
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn guided_accordion_json_matches_native_event_timing() {
    let mut score = acorde_core::Score::new("guided", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::from_midi(72, false),
        acorde_core::Duration::Whole,
    )];
    let options: acorde_core::GuidedAccordionOptions = serde_json::from_value(serde_json::json!({
        "pattern": "alternating-bass-chord",
        "chords": [{
            "measure_index": 0,
            "offset_beats": 0.0,
            "chord": {"root": "C", "kind": "major", "bass": null}
        }]
    }))
    .unwrap();
    let native = acorde_core::arrange_with_explicit_chords(&score, options.clone());
    let web: acorde_core::GuidedAccordionResult = serde_json::from_str(
        &arrange_with_explicit_chords(
            &serde_json::to_string(&score).unwrap(),
            &serde_json::to_string(&options).unwrap(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(web.contract_version, native.contract_version);
    assert_eq!(web.diagnostics, native.diagnostics);
    let events = |score: &acorde_core::Score| {
        acorde_core::to_playback_events(score, &Default::default())
            .into_iter()
            .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        events(web.score.as_ref().unwrap()),
        events(native.score.as_ref().unwrap())
    );
    assert_eq!(web.generated_notes, native.generated_notes);
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn viewer_json_replays_reparsed_abc_and_keeps_repeated_chord_phase() {
    let abc = "X:1\nM:4/4\nL:1/4\nQ:1/4=60\nK:C\nC E G c|";
    let first = parse_abc(abc).unwrap();
    let second = parse_abc(abc).unwrap();
    let first_score: acorde_core::Score = serde_json::from_str(&first).unwrap();
    let second_score: acorde_core::Score = serde_json::from_str(&second).unwrap();
    assert_ne!(first_score.id, second_score.id);
    let chord = serde_json::json!({
        "measure_index":0,"offset_beats":0.0,
        "chord":{"root":"C","kind":"major","bass":null,"degrees":[]}
    });
    let mut redundant = chord.clone();
    redundant["offset_beats"] = serde_json::json!(2.0);
    let arrange = |chords: Vec<serde_json::Value>| -> acorde_core::GuidedAccordionResult {
        serde_json::from_str(
            &arrange_with_explicit_chords(
                &first,
                &serde_json::json!({"pattern":"alternating-bass-chord","chords":chords})
                    .to_string(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let single = arrange(vec![chord.clone()]);
    let repeated = arrange(vec![chord.clone(), redundant.clone()]);
    let pitches = |result: &acorde_core::GuidedAccordionResult| {
        result.score.as_ref().unwrap().parts[0].staves[1].measures[0].voices[0]
            .iter()
            .map(|note| {
                note.pitches
                    .iter()
                    .map(acorde_core::Pitch::to_midi)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(pitches(&single), pitches(&repeated));
    assert_eq!(pitches(&repeated)[2], vec![43]);
    let selection = serde_json::json!({
        "chords":[chord, redundant], "alternative_chords":null,
        "inversion":null,"bass_mode":"free-bass"
    });
    let selected: acorde_core::AccordionPresetResult = serde_json::from_str(
        &arrange_accordion_preset(&first, &selection.to_string(), "alternating-bass").unwrap(),
    )
    .unwrap();
    let config = selected.resolved_config.unwrap();
    assert!(config.input_fingerprint.starts_with("v2:"));
    let replay: acorde_core::AccordionPresetResult = serde_json::from_str(
        &arrange_from_resolved_preset(&second, &serde_json::to_string(&config).unwrap()).unwrap(),
    )
    .unwrap();
    assert!(replay.diagnostics.is_empty(), "{:?}", replay.diagnostics);
    let native = acorde_core::arrange_from_resolved_preset(&second_score, config);
    assert_eq!(replay.source_notes, native.source_notes);
    assert_eq!(replay.generated_notes, native.generated_notes);
    let replay_score = replay.score.unwrap();
    assert_eq!(
        replay_score.parts[0].staves[0].measures[0].voices[0][0].id,
        second_score.parts[0].staves[0].measures[0].voices[0][0].id
    );
    let events = |score: &acorde_core::Score| {
        acorde_core::to_playback_events(score, &Default::default())
            .into_iter()
            .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        events(&replay_score),
        events(native.score.as_ref().unwrap())
    );
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn layered_accordion_json_matches_native_events_and_provenance() {
    let mut score = acorde_core::Score::new("layered", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::from_midi(67, false),
        acorde_core::Duration::Whole,
    )];
    let options: acorde_core::LayeredAccordionOptions = serde_json::from_value(serde_json::json!({
        "chords": [{
            "measure_index": 0,
            "offset_beats": 0.0,
            "chord": {"root": "C", "kind": "major-seventh", "bass": null}
        }],
        "alternative_chords": null,
        "inversion": "first",
        "accompaniment": "bass-chord-pulse",
        "melodic_voice": "third-below",
        "swing": "notated-accompaniment-two-to-one",
        "bass_mode": "free-bass"
    }))
    .unwrap();
    let native = acorde_core::arrange_with_layers(&score, options.clone());
    let web: acorde_core::LayeredAccordionResult = serde_json::from_str(
        &arrange_with_layers(
            &serde_json::to_string(&score).unwrap(),
            &serde_json::to_string(&options).unwrap(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(web.diagnostics.is_empty(), "{:?}", web.diagnostics);
    assert_eq!(web.contract_version, native.contract_version);
    assert_eq!(web.resolved_chords, native.resolved_chords);
    assert_eq!(web.source_notes, native.source_notes);
    assert_eq!(web.generated_notes, native.generated_notes);
    assert_eq!(web.notated_swing, native.notated_swing);
    let events = |score: &acorde_core::Score| {
        acorde_core::to_playback_events(score, &Default::default())
            .into_iter()
            .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        events(web.score.as_ref().unwrap()),
        events(native.score.as_ref().unwrap())
    );
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn preset_json_matches_native_seeded_selection_and_replay() {
    let mut score = acorde_core::Score::new("preset", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::from_midi(67, false),
        acorde_core::Duration::Whole,
    )];
    let score_json = serde_json::to_string(&score).unwrap();
    let request: acorde_core::AccordionShuffleOptions = serde_json::from_value(serde_json::json!({
            "selection": {
                "chords": [{"measure_index":0,"offset_beats":0.0,"chord":{"root":"C","kind":"major-seventh","bass":null}}],
                "alternative_chords": null,
                "inversion": null,
                "bass_mode": "free-bass"
            },
            "allowed_preset_ids": ["swing-third", "walking-third"],
            "seed": "18446744073709551615",
            "previous_config": null
        })).unwrap();
    let native = acorde_core::shuffle_accordion_preset(&score, request.clone());
    let web: acorde_core::AccordionPresetResult = serde_json::from_str(
        &shuffle_accordion_preset(&score_json, &serde_json::to_string(&request).unwrap()).unwrap(),
    )
    .unwrap();
    assert!(web.diagnostics.is_empty(), "{:?}", web.diagnostics);
    assert_eq!(web.resolved_config, native.resolved_config);
    assert_eq!(web.source_notes, native.source_notes);
    assert_eq!(web.generated_notes, native.generated_notes);
    let config_json = serde_json::to_string(web.resolved_config.as_ref().unwrap()).unwrap();
    let replay: acorde_core::AccordionPresetResult =
        serde_json::from_str(&arrange_from_resolved_preset(&score_json, &config_json).unwrap())
            .unwrap();
    let signature = |score: &acorde_core::Score| {
        acorde_core::to_playback_events(score, &Default::default())
            .into_iter()
            .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        signature(web.score.as_ref().unwrap()),
        signature(native.score.as_ref().unwrap())
    );
    assert_eq!(
        signature(web.score.as_ref().unwrap()),
        signature(replay.score.as_ref().unwrap())
    );
    let capabilities: acorde_core::AccordionPresetCapabilities =
        serde_json::from_str(&accordion_preset_capabilities().unwrap()).unwrap();
    assert_eq!(capabilities.contract_version, web.contract_version);
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn standard_bass_chord_candidates_json_matches_native() {
    use acorde_core::model::standard_bass::{
        StandardBassCandidate, StandardBassProfile, standard_bass_candidates,
        standard_bass_request_for_chord,
    };
    let profile_json = r#"{"bass_buttons":[{"id":"C","position":0,"midi":36}],"chord_buttons":[{"id":"Em","position":1,"midi":[64,67,71]}],"max_distance":1}"#;
    let chord_json = r#"{"root":"C","kind":"major-seventh","bass":null}"#;
    let actual: Vec<StandardBassCandidate> = serde_json::from_str(
        &standard_bass_chord_candidates(profile_json, chord_json, false, false).unwrap(),
    )
    .unwrap();
    let profile: StandardBassProfile = serde_json::from_str(profile_json).unwrap();
    let chord: acorde_core::ChordSymbol = serde_json::from_str(chord_json).unwrap();
    let request = standard_bass_request_for_chord(&chord, false, false).unwrap();
    assert_eq!(
        actual,
        standard_bass_candidates(&profile, &request).unwrap()
    );
    assert_eq!(actual[0].chord_button_id, "Em");
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn free_bass_json_preserves_events_and_required_instrument() {
    let mut score = acorde_core::Score::new("split", 90, 4, 4, 0, 1);
    let mut note = acorde_core::Note::new(
        acorde_core::Pitch::from_midi(48, false),
        acorde_core::Duration::Whole,
    );
    note.pitches.push(acorde_core::Pitch::from_midi(67, false));
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let result: acorde_core::FreeBassResult = serde_json::from_str(
        &split_for_free_bass(&serde_json::to_string(&score).unwrap(), "{}").unwrap(),
    )
    .unwrap();
    assert!(result.score.is_some());
    assert_eq!(result.source_map.len(), 2);
    assert_eq!(
        result.required_bass_mode,
        acorde_core::AccordionBassMode::FreeBass
    );
    assert!(result.requires_performer_review);
}

#[cfg(feature = "unstable-arrangement")]
#[test]
fn accordion_reduction_json_matches_native_provenance() {
    let mut score = acorde_core::Score::new("reduction", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::from_midi(72, false),
        acorde_core::Duration::Whole,
    )];
    let mut bass = score.parts[0].clone();
    bass.staves[0].measures[0].voices[0][0].pitches[0] = acorde_core::Pitch::from_midi(48, false);
    score.parts.push(bass);
    let options: acorde_core::AccordionReductionOptions =
        serde_json::from_value(serde_json::json!({
            "right_hand_part_index": 0,
            "left_hand_part_indices": [1],
            "loss_policy": "require-all",
            "octave_fit": false
        }))
        .unwrap();
    let native = acorde_core::arrange_for_accordion_with_options(&score, options.clone());
    let web: acorde_core::AccordionReductionResult = serde_json::from_str(
        &arrange_for_accordion_with_options(
            &serde_json::to_string(&score).unwrap(),
            &serde_json::to_string(&options).unwrap(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(web.diagnostics, native.diagnostics);
    assert_eq!(web.source_map, native.source_map);
    assert_eq!(web.transposition_semitones, native.transposition_semitones);
    let pitches = |score: &acorde_core::Score| {
        acorde_core::to_playback_events(score, &Default::default())
            .into_iter()
            .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        pitches(web.score.as_ref().unwrap()),
        pitches(native.score.as_ref().unwrap())
    );
}

#[test]
fn native_web_offline_manifest_and_view_tree_keep_valid_addresses() {
    let mut score = Score::new("Views", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 4),
        acorde_core::Duration::Whole,
    )];
    score
        .views
        .push(acorde_core::ScoreView::linked_part("part", "Part", 0));
    let json = score_to_json(&score).unwrap();
    let request = serde_json::to_string(&acorde_core::OfflineRenderRequest::default()).unwrap();
    let manifest = build_offline_render_manifest(&json, "{}", &request).unwrap();
    validate_offline_render_manifest(&manifest).unwrap();
    let physical = compute_print_layout_for_view(&json, "{}", "part").unwrap();
    assert!(physical.contains("pages"));
    let trees = export_page_render_trees_for_view(&json, "{}", "part").unwrap();
    validate_page_render_trees(&json, &trees).unwrap();
    let selection = acorde_core::ScoreFragmentSelection {
        start: acorde_core::NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
        end: acorde_core::NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        },
    };
    let fragment =
        extract_score_fragment(&json, &serde_json::to_string(&vec![selection]).unwrap()).unwrap();
    assert!(fragment.contains("voices"));
}

#[test]
fn native_web_typed_note_edits_are_undoable_and_keep_addresses() {
    let score = parse_abc("X:1\nT:Edits\nM:4/4\nL:1/4\nK:C\nCDEF|\n").unwrap();
    let first = r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#;
    let second = r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":1}"#;
    let mut engine = ScoreEngine::new();
    engine.replace_score(&score).unwrap();
    engine
        .set_note_placement(first, Some(2.0), None, None, None)
        .unwrap();
    engine.set_stem(first, "true").unwrap();
    engine.set_duration(first, "\"Quarter\"", 0).unwrap();
    engine.set_arpeggio(first, "true").unwrap();
    engine.set_cue(first, true).unwrap();
    engine.set_hidden(first, true).unwrap();
    engine.set_unpitched(first, true).unwrap();
    engine.set_note_head(first, "\"Diamond\"").unwrap();
    let edited: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    let note = &edited.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.offset_x, Some(2.0));
    assert_eq!(note.stem_up, Some(true));
    assert!(note.is_cue && note.hidden && note.is_unpitched);
    assert_eq!(note.note_head, acorde_core::NoteHead::Diamond);
    engine.undo().unwrap();
    let undone: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    assert_ne!(
        undone.parts[0].staves[0].measures[0].voices[0][0].note_head,
        acorde_core::NoteHead::Diamond
    );
    engine.redo().unwrap();

    engine.toggle_slur(first, second).unwrap();
    engine.toggle_trill_line(first, second).unwrap();
    let with_spans: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
    let voice = &with_spans.parts[0].staves[0].measures[0].voices[0];
    assert!(voice[0].slur_start && voice[1].slur_end);
    assert!(voice[0].trill_line_start && voice[1].trill_line_end);
    engine.copy_range(first, second).unwrap();
    engine.paste_range(first).unwrap();
    assert!(engine.get_version() > 2);
}

#[test]
fn web_beam_inference_keeps_fifteen_in_eight_tuplet_separate_from_next_beat() {
    let pitch = acorde_core::Pitch::new(acorde_core::Step::C, 4);
    let mut run = acorde_core::Note::new(pitch.clone(), acorde_core::Duration::ThirtySecond);
    run.tuplet = Some(acorde_core::TupletInfo {
        actual_notes: 15,
        normal_notes: 8,
    });
    let mut notes = vec![run; 15];
    notes.extend([
        acorde_core::Note::new(pitch.clone(), acorde_core::Duration::Eighth),
        acorde_core::Note::new(pitch, acorde_core::Duration::Eighth),
    ]);
    let meter = acorde_core::TimeSignature {
        numerator: 2,
        denominator: 4,
    };
    let beams: Vec<acorde_core::BeamState> = serde_json::from_str(
        &compute_beams(
            &serde_json::to_string(&notes).unwrap(),
            &serde_json::to_string(&meter).unwrap(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(beams[14], acorde_core::BeamState::End);
    assert_eq!(
        beams[15..],
        [acorde_core::BeamState::Begin, acorde_core::BeamState::End]
    );
}
