use super::*;

/// One instance of each command, with its i18n key and English label.
const COMMANDS: &[(&str, &str, &str)] = &[
    (
        r#"{"end_note_idx":0,"kind":"Crescendo","measure_index":0,"part_index":0,"staff_index":0,"start_note_idx":0,"type":"add_hairpin","voice":0}"#,
        "AddHairpin",
        "Add Hairpin",
    ),
    (
        r#"{"after_index":0,"type":"add_measure"}"#,
        "AddMeasure",
        "Add Measure",
    ),
    (
        r#"{"dot_count":0,"duration":"Quarter","is_rest":false,"measure_index":0,"part_index":0,"pitch":null,"position":0,"staff_index":0,"tuplet":null,"type":"add_note","voice":0}"#,
        "AddNote",
        "Add Note",
    ),
    (
        r#"{"clefs":[],"midi_channel":0,"midi_program":0,"name":"","short_name":"","type":"add_part"}"#,
        "AddPart",
        "Add Part",
    ),
    (
        r#"{"end_note_idx":0,"measure_index":0,"part_index":0,"staff_index":0,"start_note_idx":0,"type":"add_pedal","voice":0}"#,
        "AddPedal",
        "Add Pedal",
    ),
    (
        r#"{"type":"add_pitch","part_index":0,"staff_index":0,"measure_index":0,"voice":0,"note_index":0,"pitch":{"step":"C","octave":4,"alter":0}}"#,
        "AddPitch",
        "Add Pitch",
    ),
    (
        r#"{"clef":"Treble","part_index":0,"type":"add_staff"}"#,
        "AddStaff",
        "Add Staff",
    ),
    (
        r#"{"commands":[],"label":null,"type":"batch"}"#,
        "Batch",
        "Batch",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"pitch_index":null,"staff_index":0,"type":"cycle_enharmonic_spelling","voice":0}"#,
        "CycleEnharmonicSpelling",
        "Change Enharmonic Spelling",
    ),
    (
        r#"{"measure_index":0,"type":"delete_measure"}"#,
        "DeleteMeasure",
        "Delete Measure",
    ),
    (
        r#"{"measure_index":0,"note_id":"","part_index":0,"staff_index":0,"type":"delete_note","voice":0}"#,
        "DeleteNote",
        "Delete Note",
    ),
    (
        r#"{"part_index":0,"type":"delete_part"}"#,
        "DeletePart",
        "Delete Part",
    ),
    (
        r#"{"part_index":0,"staff_index":0,"type":"delete_staff"}"#,
        "DeleteStaff",
        "Delete Staff",
    ),
    (
        r#"{"end_measure":0,"first_voice":0,"part_index":0,"second_voice":0,"staff_index":0,"start_measure":0,"type":"exchange_voices"}"#,
        "ExchangeVoices",
        "Exchange Voices",
    ),
    (
        r#"{"end_measure":0,"part_index":0,"source_staff":0,"start_measure":0,"target_staves":[],"type":"explode_chord_pitches"}"#,
        "ExplodeChordPitches",
        "Explode Chord Pitches",
    ),
    (
        r#"{"end_measure":0,"part_index":0,"source_staff":0,"start_measure":0,"target_staves":[],"type":"explode_voices"}"#,
        "ExplodeVoices",
        "Explode Voices",
    ),
    (
        r#"{"end_measure":0,"part_index":0,"source_staves":[],"start_measure":0,"target_staff":0,"type":"implode_staves"}"#,
        "ImplodeStaves",
        "Implode Staves",
    ),
    (
        r#"{"measure_index":0,"type":"join_measures"}"#,
        "JoinMeasures",
        "Join Measures",
    ),
    (
        r#"{"composer":"","key_fifths":0,"measure_count":0,"template":null,"tempo_bpm":0,"time_denominator":0,"time_numerator":0,"title":"","type":"new_score"}"#,
        "NewScore",
        "New Score",
    ),
    (
        r#"{"measures":[],"part_index":0,"staff_index":0,"target_measure":0,"type":"paste_range","voice_index":0}"#,
        "PasteRange",
        "Paste Range",
    ),
    (
        r#"{"measure_index":0,"notes":[],"part_index":0,"staff_index":0,"type":"paste_voice","voice_index":0}"#,
        "PasteVoice",
        "Paste Voice",
    ),
    (
        r#"{"part_index":0,"staff_index":0,"target_part":0,"target_staff":0,"target_voice":0,"type":"realize_chord_symbols"}"#,
        "RealizeChordSymbols",
        "Realize Chord Symbols",
    ),
    (
        r#"{"id":"","type":"remove_score_view"}"#,
        "RemoveScoreView",
        "Remove Score View",
    ),
    (
        r#"{"id":"","type":"remove_spanner"}"#,
        "RemoveSpanner",
        "Remove Notation Spanner",
    ),
    (
        r#"{"part_index":0,"staff_index":0,"target_part":0,"target_staff":0,"target_voice":0,"type":"remove_trailing_empty_measures"}"#,
        "RemoveTrailingEmptyMeasures",
        "Remove Empty Trailing Measures",
    ),
    (
        r#"{"order":[],"type":"reorder_parts"}"#,
        "ReorderParts",
        "Reorder Parts",
    ),
    (
        r#"{"end_measure":null,"start_measure":null,"type":"resequence_rehearsal_marks"}"#,
        "ResequenceRehearsalMarks",
        "Resequence Rehearsal Marks",
    ),
    (
        r#"{"prefer_flat":false,"type":"respell_score"}"#,
        "RespellScore",
        "Respell Score (sharp)",
    ),
    (
        r#"{"end_measure":0,"part_index":0,"policy":"Flat","staff_index":0,"start_measure":0,"type":"respell_score_to_key"}"#,
        "RespellScoreToKey",
        "Respell Score to Key",
    ),
    (
        r#"{"type":"respell_staff_region","part_index":0,"staff_index":0,"start_measure":0,"end_measure":0,"policy":"flat"}"#,
        "RespellStaffRegion",
        "Respell Pitches (flat)",
    ),
    (
        r#"{"type":"respell_staff_region","part_index":0,"staff_index":0,"start_measure":0,"end_measure":0,"policy":"sharp"}"#,
        "RespellStaffRegion",
        "Respell Pitches (sharp)",
    ),
    (
        r#"{"type":"respell_staff_region","part_index":0,"staff_index":0,"start_measure":0,"end_measure":0,"policy":"key"}"#,
        "RespellStaffRegion",
        "Respell Pitches to Key",
    ),
    (
        r#"{"end_measure":0,"part_index":0,"scale":"half","staff_index":0,"start_measure":0,"type":"scale_voice_range","voice":0}"#,
        "ScaleVoiceRange",
        "Halve Voice Durations",
    ),
    (
        r#"{"direction":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_arpeggio","voice_index":0}"#,
        "SetArpeggio",
        "Set Arpeggio",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"number":null,"part_index":0,"staff_index":0,"type":"set_arpeggio_number","voice_index":0}"#,
        "SetArpeggioNumber",
        "Set Arpeggio Number",
    ),
    (
        r#"{"barline":"Double","measure_index":0,"side":"","type":"set_barline"}"#,
        "SetBarline",
        "Set Barline",
    ),
    (
        r#"{"chord":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_chord_symbol","voice":0}"#,
        "SetChordSymbol",
        "Set Chord Symbol",
    ),
    (
        r#"{"clef":"Treble","part_index":0,"staff_index":0,"type":"set_clef"}"#,
        "SetClef",
        "Set Clef",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"placement":null,"staff_index":0,"type":"set_cross_staff","voice":0}"#,
        "SetCrossStaff",
        "Set Cross-Staff Placement",
    ),
    (
        r#"{"is_cue":false,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_cue","voice":0}"#,
        "SetCue",
        "Clear Cue Note",
    ),
    (
        r#"{"dot_count":0,"duration":"Quarter","measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_duration","voice":0}"#,
        "SetDuration",
        "Set Duration",
    ),
    (
        r#"{"dynamic":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_dynamic","voice":0}"#,
        "SetDynamic",
        "Set Dynamic",
    ),
    (
        r#"{"above":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_dynamic_placement","voice":0}"#,
        "SetDynamicPlacement",
        "Set Dynamic Placement",
    ),
    (
        r#"{"measure_index":0,"text":null,"type":"set_expression_text"}"#,
        "SetExpressionText",
        "Set Expression Text",
    ),
    (
        r#"{"figures":[],"measure_index":0,"type":"set_figured_bass"}"#,
        "SetFiguredBass",
        "Set Figured Bass",
    ),
    (
        r#"{"fingering":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_fingering","voice":0}"#,
        "SetFingering",
        "Set Fingering",
    ),
    (
        r#"{"fingerings":[],"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_fingerings","voice":0}"#,
        "SetFingerings",
        "Set Fingering Candidates",
    ),
    (
        r#"{"end":false,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"start":false,"type":"set_glissando","voice":0}"#,
        "SetGlissando",
        "Set Glissando",
    ),
    (
        r#"{"is_grace":false,"measure_index":0,"note_index":0,"part_index":0,"slash":false,"staff_index":0,"type":"set_grace","voice":0}"#,
        "SetGrace",
        "Set Grace Note",
    ),
    (
        r#"{"alter_cents":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_guitar_bend_alter","voice":0}"#,
        "SetGuitarBendAlter",
        "Set Guitar Bend Alter",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"points":[],"staff_index":0,"type":"set_guitar_bend_curve","voice":0}"#,
        "SetGuitarBendCurve",
        "Set Guitar Bend Curve",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"technique":null,"type":"set_guitar_technique","voice":0}"#,
        "SetGuitarTechnique",
        "Set Guitar Technique",
    ),
    (
        r#"{"end":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_harmony_range","voice":0}"#,
        "SetHarmonyRange",
        "Set Harmony Range",
    ),
    (
        r#"{"diagrams":[],"measure_index":0,"part_index":0,"staff_index":0,"type":"set_harp_pedal_diagrams"}"#,
        "SetHarpPedalDiagrams",
        "Set Harp Pedal Diagrams",
    ),
    (
        r#"{"measure_index":0,"part_index":0,"registrations":[],"staff_index":0,"type":"set_accordion_registrations"}"#,
        "SetAccordionRegistrations",
        "Set Accordion Registrations",
    ),
    (
        r#"{"marks":[],"measure_index":0,"part_index":0,"staff_index":0,"type":"set_bellows_marks"}"#,
        "SetBellowsMarks",
        "Set Bellows Marks",
    ),
    (
        r#"{"hidden":false,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_hidden","voice":0}"#,
        "SetHidden",
        "Show Note",
    ),
    (
        r#"{"hidden":[],"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_hidden_articulations","voice":0}"#,
        "SetHiddenArticulations",
        "Set Hidden Articulations",
    ),
    (
        r#"{"definition":null,"part_index":0,"type":"set_instrument_definition"}"#,
        "SetInstrumentDefinition",
        "Set Instrument Definition",
    ),
    (
        r#"{"instrument_id":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_instrument_id","voice":0}"#,
        "SetInstrumentId",
        "Set Note Instrument",
    ),
    (
        r#"{"fifths":0,"type":"set_key_signature"}"#,
        "SetKeySignature",
        "Set Key Signature",
    ),
    (
        r#"{"lyric":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_lyric","verse":null,"voice":0}"#,
        "SetLyric",
        "Set Lyric",
    ),
    (
        r#"{"definition":null,"measure_index":0,"part_index":0,"staff_index":0,"type":"set_measure_instrument_change"}"#,
        "SetMeasureInstrumentChange",
        "Set Measure Instrument Change",
    ),
    (
        r#"{"config":null,"measure_index":0,"part_index":0,"staff_index":0,"type":"set_measure_tablature_change"}"#,
        "SetMeasureTablatureChange",
        "Set Measure Tablature Change",
    ),
    (
        r#"{"measure_index":0,"part_index":0,"staff_index":0,"text":null,"text_index":0,"type":"set_measure_text"}"#,
        "SetMeasureText",
        "Remove Measure Text",
    ),
    (
        r#"{"composer":null,"copyright":null,"lyricist":null,"movement_title":null,"print_subtitle":null,"print_title":null,"title":null,"type":"set_metadata","work_number":null}"#,
        "SetMetadata",
        "Set Metadata",
    ),
    (
        r#"{"clefs":[],"measure_index":0,"part_index":0,"staff_index":0,"type":"set_mid_measure_clefs"}"#,
        "SetMidMeasureClefs",
        "Set Mid-Measure Clefs",
    ),
    (
        r#"{"midi_channel":0,"midi_program":0,"part_index":0,"type":"set_midi_instrument"}"#,
        "SetMidiInstrument",
        "Set MIDI Instrument",
    ),
    (
        r#"{"count":null,"measure_index":0,"type":"set_multi_rest"}"#,
        "SetMultiRest",
        "Set Multi-Rest",
    ),
    (
        r#"{"mark":null,"measure_index":0,"type":"set_navigation_mark"}"#,
        "SetNavigationMark",
        "Set Navigation Mark",
    ),
    (
        r#"{"measure_index":0,"note_head":"X","note_index":0,"part_index":0,"staff_index":0,"type":"set_note_head","voice":0}"#,
        "SetNoteHead",
        "Set Note Head",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"offset_x":null,"offset_y":null,"part_index":0,"relative_x":null,"relative_y":null,"staff_index":0,"type":"set_note_placement","voice":0}"#,
        "SetNotePlacement",
        "Set Note Placement",
    ),
    (
        r#"{"overrides":[],"type":"set_object_style_overrides"}"#,
        "SetObjectStyleOverrides",
        "Set Object Style Overrides",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"ottava_end":false,"ottava_start":null,"part_index":0,"staff_index":0,"type":"set_ottava","voice":0}"#,
        "SetOttava",
        "Set Ottava",
    ),
    (
        r#"{"measure_index":0,"type":"set_page_break","value":false}"#,
        "SetPageBreak",
        "Set Page Break",
    ),
    (
        r#"{"group":null,"type":"set_part_group"}"#,
        "SetPartGroup",
        "Set Part Group",
    ),
    (
        r#"{"name":"","part_index":0,"short_name":"","type":"set_part_name"}"#,
        "SetPartName",
        "Set Part Name",
    ),
    (
        r#"{"instruments":[],"part_index":0,"type":"set_percussion_kit"}"#,
        "SetPercussionKit",
        "Set Percussion Kit",
    ),
    (
        r#"{"measure_index":0,"text":null,"type":"set_rehearsal_mark"}"#,
        "SetRehearsalMark",
        "Set Rehearsal Mark",
    ),
    (
        r#"{"overrides":[],"type":"set_score_style_overrides"}"#,
        "SetScoreStyleOverrides",
        "Set Score Style Defaults",
    ),
    (
        r#"{"text":null,"text_index":0,"type":"set_score_text"}"#,
        "SetScoreText",
        "Remove Score Text",
    ),
    (
        r#"{"measure_index":0,"type":"set_section_break","value":false}"#,
        "SetSectionBreak",
        "Set Section Break",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"stem_up":null,"type":"set_stem","voice_index":0}"#,
        "SetStem",
        "Set Stem",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"string_number":null,"type":"set_string_number","voice":0}"#,
        "SetStringNumber",
        "Set String Number",
    ),
    (
        r#"{"measure_index":0,"type":"set_system_break","value":false}"#,
        "SetSystemBreak",
        "Set System Break",
    ),
    (
        r#"{"end_measure":null,"interval":0,"start_measure":null,"type":"set_system_break_interval"}"#,
        "SetSystemBreakInterval",
        "Remove System Breaks",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"position":null,"staff_index":0,"type":"set_tab_position","voice":0}"#,
        "SetTabPosition",
        "Set Tablature Position",
    ),
    (
        r#"{"config":null,"part_index":0,"staff_index":0,"type":"set_tablature_config"}"#,
        "SetTablatureConfig",
        "Set Tablature Configuration",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"text":null,"type":"set_technique_text","voice":0}"#,
        "SetTechniqueText",
        "Set Technique Text",
    ),
    (r#"{"bpm":0,"type":"set_tempo"}"#, "SetTempo", "Set Tempo"),
    (
        r#"{"bpm":null,"measure_index":0,"type":"set_tempo_at_measure"}"#,
        "SetTempoAtMeasure",
        "Set Tempo",
    ),
    (
        r#"{"measure_index":0,"target_bpm":null,"type":"set_tempo_ramp_at_measure"}"#,
        "SetTempoRampAtMeasure",
        "Set Tempo Ramp",
    ),
    (
        r#"{"denominator":0,"numerator":0,"type":"set_time_signature"}"#,
        "SetTimeSignature",
        "Set Time Signature",
    ),
    (
        r#"{"dynamics":[],"measure_index":0,"part_index":0,"staff_index":0,"type":"set_timed_dynamics"}"#,
        "SetTimedDynamics",
        "Set Timed Dynamics",
    ),
    (
        r#"{"part_index":0,"semitones":0,"staff_index":0,"type":"set_transpose"}"#,
        "SetTranspose",
        "Set Transpose",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"tuplet":null,"type":"set_tuplet","voice_index":0}"#,
        "SetTuplet",
        "Clear Tuplet",
    ),
    (
        r#"{"display":null,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_tuplet_display","voice_index":0}"#,
        "SetTupletDisplay",
        "Set Tuplet Display",
    ),
    (
        r#"{"is_unpitched":false,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_unpitched","voice":0}"#,
        "SetUnpitched",
        "Clear Unpitched Note",
    ),
    (
        r#"{"measure_index":0,"type":"set_volta","volta":null}"#,
        "SetVolta",
        "Set Volta",
    ),
    (
        r#"{"measure_index":0,"split_at_beats":1.0,"type":"split_measure"}"#,
        "SplitMeasure",
        "Split Measure",
    ),
    (
        r#"{"articulation":"Staccato","measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"toggle_articulation","voice":0}"#,
        "ToggleArticulation",
        "Toggle Articulation",
    ),
    (
        r#"{"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"toggle_tie","voice":0}"#,
        "ToggleTie",
        "Toggle Tie",
    ),
    (
        r#"{"part_index":0,"staff_index":0,"target_part":0,"target_staff":0,"target_voice":0,"type":"unroll_repeats"}"#,
        "UnrollRepeats",
        "Unroll Repeats",
    ),
];

#[test]
fn every_command_has_a_variant_named_key_and_a_pinned_label() {
    let mut labels = std::collections::HashMap::new();
    for (json, key, label) in COMMANDS {
        let command: Command = serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"));
        assert_eq!(command_key(&command), *key, "{json}");
        assert_eq!(command_label(&command), *label, "{json}");
        if let Some(other) = labels.insert(*label, *key) {
            // Two tempo commands share a label on purpose: both read as "Set Tempo".
            assert!(
                matches!(
                    (other, *key),
                    ("SetTempo", "SetTempoAtMeasure") | ("SetTempoAtMeasure", "SetTempo")
                ),
                "{other} and {key} share the label '{label}'"
            );
        }
    }
}

/// Every command either refuses a small score or applies, undoes back to the exact
/// original, and redoes to the exact edited score.
#[test]
fn every_command_undoes_and_redoes_exactly_on_a_small_score() {
    let mut original = Score::new("Undo", 120, 4, 4, 0, 2);
    original.parts[0].staves[0].measures[0].voices[0] = vec![crate::Note::new(
        crate::Pitch::new(crate::Step::C, 4),
        crate::Duration::Whole,
    )];
    let snapshot = |score: &Score| serde_json::to_value(score).unwrap();
    let mut applied = 0;
    for (json, key, _) in COMMANDS {
        let command: Command = serde_json::from_str(json).unwrap();
        let mut score = original.clone();
        let mut stack = CommandStack::new(8);
        if stack.execute(command, &mut score).is_err() {
            assert_eq!(
                snapshot(&score),
                snapshot(&original),
                "{key} changed a refused score"
            );
            continue;
        }
        applied += 1;
        assert_eq!(stack.undo_key().as_deref(), Some(*key));
        let edited = snapshot(&score);
        stack.undo(&mut score).unwrap();
        assert_eq!(snapshot(&score), snapshot(&original), "{key} undo");
        assert_eq!(stack.redo_key().as_deref(), Some(*key));
        stack.redo(&mut score).unwrap();
        assert_eq!(snapshot(&score), edited, "{key} redo");
    }
    assert!(
        applied > COMMANDS.len() / 2,
        "only {applied} commands applied"
    );
}

/// The commands whose payload is a nested score value, built from the small score.
fn nested_commands(score: &Score) -> Vec<(Command, &'static str, &'static str)> {
    let at = |measure| NoteAddr {
        part: 0,
        staff: 0,
        measure,
        voice: 0,
        note: 0,
    };
    let spanner = NotationSpanner {
        id: "gliss".into(),
        kind: NotationSpannerKind::Glissando,
        start: at(0),
        end: at(1),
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
    };
    let fragment = crate::extract_score_fragment(
        score,
        &[crate::ScoreFragmentSelection {
            start: at(0),
            end: at(0),
        }],
    )
    .unwrap();
    let view: crate::ScoreView =
        serde_json::from_value(serde_json::json!({"id": "v", "name": "View", "parts": [0]}))
            .unwrap();
    vec![
        (
            Command::ToggleSlur(ToggleSlurCmd {
                start: at(0),
                end: at(1),
            }),
            "ToggleSlur",
            "Toggle Slur",
        ),
        (
            Command::ToggleTrillLine(ToggleTrillLineCmd {
                start: at(0),
                end: at(1),
            }),
            "ToggleTrillLine",
            "Toggle Trill Line",
        ),
        (
            Command::AddSpanner(AddSpannerCmd {
                spanner: spanner.clone(),
            }),
            "AddSpanner",
            "Add Notation Spanner",
        ),
        (
            Command::UpdateSpanner(UpdateSpannerCmd { spanner }),
            "UpdateSpanner",
            "Update Notation Spanner",
        ),
        (
            Command::MoveOrCopyVoiceRange(MoveOrCopyVoiceRangeCmd {
                source_start: at(0),
                source_end: at(0),
                target: at(1),
                move_source: false,
            }),
            "MoveOrCopyVoiceRange",
            "Copy Voice Range",
        ),
        (
            Command::PasteScoreFragment(PasteScoreFragmentCmd {
                fragment,
                target: at(1),
                policy: ScoreFragmentPastePolicy::Replace,
            }),
            "PasteScoreFragment",
            "Paste Score Fragment",
        ),
        (
            Command::TransposeStaffRegion(TransposeStaffRegionCmd {
                part_index: 0,
                staff_index: 0,
                start_measure: 0,
                end_measure: 1,
                semitones: 2,
                target: crate::RegionalTranspositionTarget::Written,
            }),
            "TransposeStaffRegion",
            "Transpose Staff Region",
        ),
        (
            Command::SetStaffPresentation(SetStaffPresentationCmd {
                part_index: 0,
                staff_index: 0,
                presentation: score.parts[0].staves[0].presentation.clone(),
            }),
            "SetStaffPresentation",
            "Set Staff Presentation",
        ),
        (
            Command::UpsertScoreView(UpsertScoreViewCmd { view }),
            "UpsertScoreView",
            "Update Score View",
        ),
    ]
}

#[test]
fn nested_payload_commands_are_named_and_undo_exactly() {
    let mut original = Score::new("Undo", 120, 4, 4, 0, 2);
    original.parts[0].staves[0].measures[0].voices[0] = vec![crate::Note::new(
        crate::Pitch::new(crate::Step::C, 4),
        crate::Duration::Whole,
    )];
    original.parts[0].staves[0].measures[1].voices[0] = vec![crate::Note::new(
        crate::Pitch::new(crate::Step::E, 4),
        crate::Duration::Whole,
    )];
    let snapshot = |score: &Score| serde_json::to_value(score).unwrap();
    let start = original.clone();
    for (command, key, label) in nested_commands(&start) {
        let mut original = start.clone();
        assert_eq!(command_key(&command), key);
        assert_eq!(command_label(&command), label, "{key}");
        let round_trip: Command =
            serde_json::from_value(serde_json::to_value(&command).unwrap()).unwrap();
        assert_eq!(command_key(&round_trip), key, "{key} serde");
        let mut score = original.clone();
        let mut stack = CommandStack::new(8);
        if key == "UpdateSpanner" {
            // Updating needs the spanner to exist; a refusal leaves the score alone.
            assert!(stack.execute(command.clone(), &mut score).is_err());
            assert_eq!(snapshot(&score), snapshot(&original), "{key} refused");
            let Command::UpdateSpanner(update) = &command else {
                unreachable!()
            };
            stack
                .execute(
                    Command::AddSpanner(AddSpannerCmd {
                        spanner: update.spanner.clone(),
                    }),
                    &mut score,
                )
                .unwrap();
            original = score.clone();
            stack = CommandStack::new(8);
        }
        let mut command = command;
        if let Command::UpdateSpanner(update) = &mut command {
            update.spanner.placement = Some("below".into());
        }
        stack
            .execute(command, &mut score)
            .unwrap_or_else(|error| panic!("{key}: {error}"));
        let edited = snapshot(&score);
        stack.undo(&mut score).unwrap();
        assert_eq!(snapshot(&score), snapshot(&original), "{key} undo");
        stack.redo(&mut score).unwrap();
        assert_eq!(snapshot(&score), edited, "{key} redo");
    }
}

#[test]
fn labels_follow_the_command_state_they_set() {
    let flipped = [
        r#"{"is_unpitched":true,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_unpitched","voice":0}"#,
        r#"{"is_cue":true,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_cue","voice":0}"#,
        r#"{"hidden":true,"measure_index":0,"note_index":0,"part_index":0,"staff_index":0,"type":"set_hidden","voice":0}"#,
        r#"{"prefer_flat":true,"type":"respell_score"}"#,
        r#"{"end_measure":null,"interval":4,"start_measure":null,"type":"set_system_break_interval"}"#,
        r#"{"measure_index":0,"part_index":0,"staff_index":0,"text":{"style":"Expression","text":"dolce"},"text_index":0,"type":"set_measure_text"}"#,
        r#"{"text":{"style":"Generic","text":"Title"},"text_index":0,"type":"set_score_text"}"#,
    ];
    for json in flipped {
        let command: Command = serde_json::from_str(json).unwrap();
        let original = COMMANDS
            .iter()
            .find(|(_, key, _)| *key == command_key(&command))
            .map(|(_, _, label)| *label)
            .unwrap();
        assert_ne!(command_label(&command), original, "{json}");
    }
}

#[test]
fn batch_label_falls_back_to_first_command_then_batch() {
    let first: Command = serde_json::from_str(COMMANDS[0].0).unwrap();
    let labelled = Command::Batch(BatchCmd {
        label: Some("Paste".into()),
        commands: vec![first.clone()],
    });
    assert_eq!(command_label(&labelled), "Paste");
    let unlabelled = Command::Batch(BatchCmd {
        label: None,
        commands: vec![first.clone()],
    });
    assert_eq!(command_label(&unlabelled), command_label(&first));
    let empty = Command::Batch(BatchCmd {
        label: None,
        commands: Vec::new(),
    });
    assert_eq!(command_label(&empty), "Batch");
}
