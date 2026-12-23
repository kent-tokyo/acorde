use super::*;
use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[cfg(feature = "measured-print")]
#[wasm_bindgen_test]
fn measured_print_browser_uses_supplied_font_and_preserves_verses() {
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../../tests/fixtures/openscore_lieder_aloha_oe.mxl"
    ))
    .unwrap();
    let config = {
        let mut value = acorde_layout::PrintConfig::default();
        value.measures_per_system = 8;
        value
    };
    let font = include_bytes!("../../../render-svg/tests/fixtures/Tuffy.ttf");
    let output = engrave_print_pages(
        &serde_json::to_string(&score).unwrap(),
        &serde_json::to_string(&config).unwrap(),
        font,
    )
    .unwrap();
    let value: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(value["staff_space_mm"], 1.8);
    // The native measured-print regression pins the same input and settings: the choir
    // staves rest after the first system and are left out, so the song takes two pages.
    assert_eq!(value["pages"].as_array().unwrap().len(), 2);
    let pages = value["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect::<String>();
    assert!(pages.contains("data-acorde-outlined-text"));
    assert!(pages.contains("acorde-lyric-extender\" data-verse=\"2\""));
    assert!(!pages.contains("<text "));
    assert!(
        engrave_print_pages(
            &serde_json::to_string(&score).unwrap(),
            &serde_json::to_string(&config).unwrap(),
            &[]
        )
        .is_err()
    );
}

#[cfg(feature = "unstable-arrangement")]
#[wasm_bindgen_test]
fn browser_chord_plan_proposals_replay_and_render() {
    let mut score = Score::new("chord proposals browser", 120, 4, 4, 0, 1);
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
    let extracted: serde_json::Value =
        serde_json::from_str(&extract_chord_plan(&input, "{}").unwrap()).unwrap();
    assert_eq!(
        extracted["plan"]["entries"][0]["position"]["offset"]["numerator"],
        0
    );
    let request = serde_json::json!({"source_plan":extracted["plan"]});
    let proposals: serde_json::Value =
        serde_json::from_str(&suggest_chord_plans(&input, &request.to_string()).unwrap()).unwrap();
    let resolved = proposals["candidates"][0]["resolved"].to_string();
    let replay: serde_json::Value = serde_json::from_str(
        &arrange_from_chord_proposal(&input, &resolved, "held-chord").unwrap(),
    )
    .unwrap();
    assert!(replay["diagnostics"].as_array().unwrap().is_empty());
    let arranged = replay["arrangement"]["score"].to_string();
    assert!(render_score_svg(&arranged, "{}").unwrap().contains("<svg"));
    assert!(!to_playback_events_ex(&arranged, "{}").unwrap().is_empty());
}

#[cfg(feature = "unstable-arrangement")]
#[wasm_bindgen_test]
fn browser_long_abc_chord_proposals_are_replayable() {
    let abc = format!("X:1\nM:4/4\nL:1/4\nK:C\n{}", "C D E F|".repeat(261));
    let score = parse_abc(&abc).unwrap();
    let proposals: serde_json::Value =
        serde_json::from_str(&suggest_chord_plans(&score, "{}").unwrap()).unwrap();
    assert!(proposals["diagnostics"].as_array().unwrap().is_empty());
    let resolved = proposals["candidates"][0]["resolved"].to_string();
    let replay: serde_json::Value = serde_json::from_str(
        &arrange_from_chord_proposal(&score, &resolved, "held-chord").unwrap(),
    )
    .unwrap();
    assert!(replay["diagnostics"].as_array().unwrap().is_empty());
    assert!(replay["arrangement"]["score"].is_object());
}

#[wasm_bindgen_test]
fn browser_print_page_svgs_use_supplied_physical_layout() {
    let score = score_to_json(&Score::new("Print", 120, 4, 4, 0, 2)).unwrap();
    let layout =
        compute_print_layout(&score, r#"{"measures_per_system":1,"systems_per_page":1}"#).unwrap();
    let pages: Vec<String> =
        serde_json::from_str(&render_print_page_svgs(&score, &layout).unwrap()).unwrap();
    assert_eq!(pages.len(), 2);
    assert!(
        pages
            .iter()
            .all(|page| page.contains("width=\"210.000mm\" height=\"297.000mm\""))
    );
    assert!(pages[0].contains("acorde-page-number"));
    assert_ne!(pages[0], pages[1]);
    assert!(render_print_page_svgs(&score, "{}").is_err());
}

#[wasm_bindgen_test]
fn browser_musical_position_comparison_keeps_later_beats_aligned() {
    let parse = |notes: &str| parse_abc(&format!("X:1\nM:4/4\nL:1/8\nK:C\n{notes}|")).unwrap();
    let reference = parse("C2 D2 E2 F2");
    let current = parse("C C D2 E2 F2");
    let report: serde_json::Value =
        serde_json::from_str(&compare_musical_positions(&reference, &current, "{}").unwrap())
            .unwrap();
    let addresses: Vec<_> = report["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|change| change["current"]["note"].as_u64())
        .collect();
    assert_eq!(addresses, vec![0, 1]);
    assert_eq!(report["changes"][0]["reference"]["note"], 0);
    assert!(report["diagnostics"].as_array().unwrap().is_empty());
    let independent = parse("C2 D2 E2 F2");
    let equal: serde_json::Value =
        serde_json::from_str(&compare_musical_positions(&reference, &independent, "{}").unwrap())
            .unwrap();
    assert!(equal["changes"].as_array().unwrap().is_empty());
    let straight = parse("C D E2 F2 G2");
    let swing = parse("(3:2:2 C2 D E2 F2 G2");
    let swung: serde_json::Value =
        serde_json::from_str(&compare_musical_positions(&straight, &swing, "{}").unwrap()).unwrap();
    let swung_addresses: Vec<_> = swung["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|change| change["current"]["note"].as_u64())
        .collect();
    assert_eq!(swung_addresses, vec![0, 1]);
}

#[wasm_bindgen_test]
fn browser_authored_chord_annotations_return_provenance_without_changing_input() {
    let mut source = Score::new("source chords", 120, 4, 4, 0, 1);
    let mut lower = source.parts[0].clone();
    lower.id = "lower".into();
    source.parts.push(lower);
    source.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::from_midi(62, false),
        acorde_core::Duration::Quarter,
    )];
    let mut chord = acorde_core::Note::new(
        acorde_core::Pitch::from_midi(62, false),
        acorde_core::Duration::Half,
    );
    chord.pitches = [62, 66, 69]
        .map(|pitch| acorde_core::Pitch::from_midi(pitch, false))
        .to_vec();
    source.parts[1].staves[0].measures[0].voices[0] = vec![chord];
    let original = score_to_json(&source).unwrap();
    let report: serde_json::Value =
        serde_json::from_str(&annotate_authored_chords(&original, &original, "{}").unwrap())
            .unwrap();
    assert_eq!(report["count"], 1);
    assert_eq!(report["annotations"][0]["source"]["part"], 1);
    assert_eq!(report["annotations"][0]["target"]["note"], 0);
    assert_eq!(
        report["score"]["parts"][0]["staves"][0]["measures"][0]["voices"][0][0]["chord_symbol"]["root"],
        "D"
    );
    let annotated = serde_json::to_string(&report["score"]).unwrap();
    assert!(
        render_score_svg(&annotated, "{}")
            .unwrap()
            .contains("acorde-chord-symbol")
    );
    let restored: serde_json::Value =
        serde_json::from_str(&parse_mscz(&serialize_mscz(&annotated).unwrap()).unwrap()).unwrap();
    assert_eq!(
        restored["parts"][0]["staves"][0]["measures"][0]["voices"][0][0]["chord_symbol"]["root"],
        "D"
    );
    assert_eq!(score_to_json(&source).unwrap(), original);
}

#[wasm_bindgen_test]
fn browser_auto_beams_work_with_precomputed_layout_and_rows() {
    let mut score = Score::new("viewer beams", 120, 4, 4, 1, 1);
    score.parts[0].staves[0].measures[0].voices[0] = (0..4)
        .map(|_| {
            acorde_core::Note::new(
                acorde_core::Pitch::from_midi(60, false),
                acorde_core::Duration::Eighth,
            )
        })
        .collect();
    let score_json = score_to_json(&score).unwrap();
    let layout_json = compute_layout_ex(&score_json, r#"{"measures_per_row":4}"#).unwrap();
    let options = r#"{"auto_beam_unmarked":true}"#;
    let whole = render_score_svg(&score_json, options).unwrap();
    let with_layout = render_score_svg_with_layout(&score_json, &layout_json, options).unwrap();
    let row = render_score_svg_row(&score_json, &layout_json, 0, options).unwrap();
    assert_eq!(whole, with_layout);
    assert!(row.contains("acorde-beam"));
    assert!(
        render_score_svg(&score_json, "{}")
            .unwrap()
            .contains("acorde-flag")
    );
}

#[cfg(feature = "unstable-arrangement")]
#[wasm_bindgen_test]
fn layered_arrangement_renders_plays_and_exports_in_viewer() {
    let mut source = Score::new("layered browser", 120, 4, 4, 0, 1);
    source.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::from_midi(67, false),
        acorde_core::Duration::Whole,
    )];
    let input = score_to_json(&source).expect("source serializes");
    let options = r#"{"chords":[{"measure_index":0,"offset_beats":0.0,"chord":{"root":"C","kind":"major-seventh","bass":null}}],"alternative_chords":null,"inversion":null,"accompaniment":"walking-bass","melodic_voice":"third-below","swing":"straight","bass_mode":"free-bass"}"#;
    let result: acorde_core::LayeredAccordionResult =
        serde_json::from_str(&arrange_with_layers(&input, options).expect("arrangement runs"))
            .expect("result parses");
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let arranged = score_to_json(result.score.as_ref().expect("score returned"))
        .expect("arranged score serializes");
    let svg = render_score_svg(&arranged, "{}").expect("SVG renders");
    assert!(svg.contains("data-note-addr"));
    let events: Vec<acorde_core::PlaybackEvent> =
        serde_json::from_str(&to_playback_events_ex(&arranged, "{}").expect("playback computes"))
            .expect("events parse");
    assert!(events.iter().any(|event| event.pitch_midi == 64));
    let mscz = serialize_mscz(&arranged).expect("MSCZ exports");
    let restored: Score = serde_json::from_str(&parse_mscz(&mscz).expect("MSCZ reparses"))
        .expect("restored score parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].pitches,
        source.parts[0].staves[0].measures[0].voices[0][0].pitches
    );
}

#[cfg(feature = "unstable-arrangement")]
mod standard_bass_staves_fixture {
    include!("../../../../tests/fixtures/arrangement/standard_bass_staves.rs");
}

#[cfg(feature = "unstable-arrangement")]
#[wasm_bindgen_test]
fn browser_standard_bass_presets_preserve_playback_and_render_three_staves() {
    let baseline: std::collections::BTreeMap<String, Vec<(f64, f64, u8)>> = serde_json::from_str(
        include_str!("../../../../tests/fixtures/arrangement/standard-bass-staves-events.json"),
    )
    .unwrap();
    let selection = serde_json::to_string(&standard_bass_staves_fixture::selection()).unwrap();
    let events = |score: &str| {
        let mut tuples: Vec<_> = serde_json::from_str::<Vec<acorde_core::PlaybackEvent>>(
            &to_playback_events_ex(score, "{}").unwrap(),
        )
        .unwrap()
        .into_iter()
        .map(|event| (event.time_beats, event.duration_beats, event.pitch_midi))
        .collect();
        tuples.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then(a.2.cmp(&b.2))
        });
        tuples
    };
    for (preset, abc) in standard_bass_staves_fixture::EXAMPLES {
        let source = parse_abc(abc).unwrap();
        let result: acorde_core::AccordionPresetResult =
            serde_json::from_str(&arrange_accordion_preset(&source, &selection, preset).unwrap())
                .unwrap();
        let score = result.score.unwrap();
        assert_eq!(score.parts[0].staves.len(), 3, "{preset}");
        let json = score_to_json(&score).unwrap();
        let svg = render_score_svg(&json, r#"{"interactive":true}"#).unwrap();
        assert!(svg.contains("data-note-addr=\"0:1:") && svg.contains("data-note-addr=\"0:2:"));
        assert_eq!(events(&json), baseline[preset], "{preset}");
        #[cfg(feature = "musicxml")]
        assert_eq!(
            events(&parse_musicxml(&serialize_musicxml(&json).unwrap()).unwrap()),
            baseline[preset],
            "{preset} MusicXML"
        );
    }
}

#[cfg(feature = "unstable-arrangement")]
#[wasm_bindgen_test]
fn browser_nine_eight_preset_writes_bass_staff_and_playback() {
    let source = parse_abc("X:1\nM:9/8\nL:1/8\nK:C\nC3 C3 C3 |]").unwrap();
    let selection = r#"{"chords":[{"measure_index":0,"offset_beats":0,"chord":{"root":"C","kind":"major","bass":null}}],"alternative_chords":null,"inversion":null,"bass_mode":"standard-bass"}"#;
    for preset in ["bass-pulse", "alternating-bass", "offbeat-chords"] {
        let result: acorde_core::AccordionPresetResult =
            serde_json::from_str(&arrange_accordion_preset(&source, selection, preset).unwrap())
                .unwrap();
        assert!(
            result.diagnostics.is_empty(),
            "{preset}: {:?}",
            result.diagnostics
        );
        assert_eq!(result.score.as_ref().unwrap().parts[0].staves.len(), 3);
        assert!(
            result
                .generated_notes
                .iter()
                .all(|address| address.staff > 0)
        );
        let arranged = score_to_json(result.score.as_ref().unwrap()).unwrap();
        let svg = render_score_svg(&arranged, "{}").unwrap();
        assert!(svg.contains("<svg"));
        let events: Vec<acorde_core::PlaybackEvent> =
            serde_json::from_str(&to_playback_events_ex(&arranged, "{}").unwrap()).unwrap();
        assert!(events.iter().any(|event| {
            event
                .source
                .as_ref()
                .is_some_and(|address| address.staff == 1)
        }));
    }
}

#[cfg(feature = "unstable-arrangement")]
#[wasm_bindgen_test]
fn preset_choose_shuffle_replay_and_render_in_viewer() {
    let mut source = Score::new("presets browser", 120, 4, 4, 0, 1);
    source.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::from_midi(67, false),
        acorde_core::Duration::Whole,
    )];
    let input = score_to_json(&source).expect("source serializes");
    let selection = r#"{"chords":[{"measure_index":0,"offset_beats":0.0,"chord":{"root":"C","kind":"major-seventh","bass":null}}],"alternative_chords":null,"inversion":null,"bass_mode":"free-bass"}"#;
    let capabilities: serde_json::Value =
        serde_json::from_str(&accordion_preset_capabilities().expect("capabilities serialize"))
            .expect("capabilities parse");
    assert_eq!(capabilities["contract_version"], 1);
    for preset_id in ["swing-third", "walking-bass", "walking-third"] {
        let result: acorde_core::AccordionPresetResult = serde_json::from_str(
            &arrange_accordion_preset(&input, selection, preset_id).expect("preset arranges"),
        )
        .expect("result parses");
        assert!(
            result.diagnostics.is_empty(),
            "{preset_id}: {:?}",
            result.diagnostics
        );
        let arranged = score_to_json(result.score.as_ref().expect("score returned"))
            .expect("arranged score serializes");
        assert!(
            render_score_svg(&arranged, "{}")
                .expect("SVG renders")
                .contains("<svg")
        );
        let events: Vec<acorde_core::PlaybackEvent> = serde_json::from_str(
            &to_playback_events_ex(&arranged, "{}").expect("playback computes"),
        )
        .expect("events parse");
        assert!(events.iter().any(|event| event.pitch_midi == 67));
        if preset_id == "swing-third" {
            assert!(result.notated_swing);
            assert!(events.iter().any(|event| event.pitch_midi == 64));
        }
    }
    let request = format!(
        r#"{{"selection":{selection},"allowed_preset_ids":["swing-third","walking-third"],"seed":"42","previous_config":null}}"#
    );
    let shuffled: acorde_core::AccordionPresetResult = serde_json::from_str(
        &shuffle_accordion_preset(&input, &request).expect("shuffle arranges"),
    )
    .expect("shuffle parses");
    let config = serde_json::to_string(shuffled.resolved_config.as_ref().unwrap()).unwrap();
    let replay: acorde_core::AccordionPresetResult = serde_json::from_str(
        &arrange_from_resolved_preset(&input, &config).expect("replay arranges"),
    )
    .expect("replay parses");
    assert_eq!(shuffled.resolved_config, replay.resolved_config);
    let arranged = score_to_json(replay.score.as_ref().unwrap()).unwrap();
    assert!(!serialize_mscz(&arranged).expect("MSCZ exports").is_empty());
}

#[cfg(feature = "musicxml")]
#[wasm_bindgen_test]
fn parse_musicxml_empty_returns_err() {
    assert!(parse_musicxml("").is_err());
}

#[cfg(feature = "musicxml")]
#[wasm_bindgen_test]
fn parse_musicxml_garbage_returns_err() {
    assert!(parse_musicxml("not xml at all!!!").is_err());
}

#[wasm_bindgen_test]
fn abc_svg_rendering_preserves_whitespace_beam_groups() {
    let abc = "X:1\nT:Beam test\nM:2/2\nL:1/8\nK:G\n|:G2BG DGBG:|\n";
    let svg = parse_abc_render_svg(abc, "{}").expect("renders ABC beam fixture");

    // `BG` and `DGBG` are separate adjacent-note runs. The spaces around them must not
    // be treated as formatting-only whitespace, or SVG would join the two beam groups.
    assert_eq!(svg.matches("acorde-beam").count(), 2);
}

#[wasm_bindgen_test]
fn viewer_abc_layout_playback_and_mscz_contract() {
    let abc = "X:1\nT:Viewer contract\nM:4/4\nL:1/8\nK:C\nCDEF GABc|cBAG FEDC|\n";
    let score_json = parse_abc(abc).expect("ABC parses");
    let score: Score = serde_json::from_str(&score_json).expect("score JSON parses");
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice.len(), 8);
    let notes_json = serde_json::to_string(voice).expect("notes serialize");
    let time_json =
        serde_json::to_string(&score.settings.time_signature).expect("meter serializes");
    let beams: Vec<acorde_core::BeamState> =
        serde_json::from_str(&compute_beams(&notes_json, &time_json).expect("beams compute"))
            .expect("beam JSON parses");
    assert_eq!(beams.len(), voice.len());
    let layout =
        compute_layout_ex(&score_json, r#"{"measures_per_row":4}"#).expect("layout computes");
    let svg = render_score_svg_with_layout(&score_json, &layout, "{}").expect("SVG renders");
    assert!(svg.contains("data-note-addr"));
    assert!(svg.contains("acorde-beam"));
    let events: Vec<acorde_core::PlaybackEvent> = serde_json::from_str(
        &to_playback_events_ex(&score_json, "{}").expect("playback events compute"),
    )
    .expect("playback JSON parses");
    assert_eq!(events.len(), 16);
    let mscz = serialize_mscz(&score_json).expect("MSCZ exports");
    let restored: Score = serde_json::from_str(&parse_mscz(&mscz).expect("MSCZ reparses"))
        .expect("restored score JSON parses");
    let restored_voice = &restored.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(restored_voice.len(), voice.len());
    for (original, restored) in voice.iter().zip(restored_voice) {
        assert_eq!(original.pitches, restored.pitches);
        assert_eq!(original.duration, restored.duration);
        assert_eq!(original.dot_count, restored.dot_count);
    }
    let restored_events: Vec<acorde_core::PlaybackEvent> = serde_json::from_str(
        &to_playback_events_ex(&score_to_json(&restored).expect("score serializes"), "{}")
            .expect("restored playback computes"),
    )
    .expect("restored playback JSON parses");
    assert_eq!(
        serde_json::to_value(events).expect("events serialize"),
        serde_json::to_value(restored_events).expect("restored events serialize")
    );
}

#[wasm_bindgen_test]
fn staff_gap_json_moves_lower_staff_without_changing_notes_or_playback() {
    let mut score = Score::new("staff gap", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 5),
        acorde_core::Duration::Whole,
    )];
    let mut lower = score.parts[0].staves[0].clone();
    lower.clef = acorde_core::Clef::Bass;
    lower.measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 3),
        acorde_core::Duration::Whole,
    )];
    score.parts[0].staves.push(lower);
    let score_json = score_to_json(&score).expect("score serializes");
    let layout_json =
        compute_layout_ex(&score_json, r#"{"measures_per_row":1}"#).expect("layout computes");
    let compact_options = r#"{"width":1200,"staff_size":10,"measures_per_system":1,"staff_gap":8}"#;
    let spacious_options =
        r#"{"width":1200,"staff_size":10,"measures_per_system":1,"staff_gap":20}"#;
    let compact_svg = render_score_svg(&score_json, compact_options).expect("compact SVG");
    let spacious_svg = render_score_svg(&score_json, spacious_options).expect("spacious SVG");
    assert_ne!(compact_svg, spacious_svg);
    assert_ne!(
        render_score_svg_with_layout(&score_json, &layout_json, compact_options)
            .expect("compact layout SVG"),
        render_score_svg_with_layout(&score_json, &layout_json, spacious_options)
            .expect("spacious layout SVG")
    );
    assert_ne!(
        render_score_svg_row(&score_json, &layout_json, 0, compact_options)
            .expect("compact row SVG"),
        render_score_svg_row(&score_json, &layout_json, 0, spacious_options)
            .expect("spacious row SVG")
    );
    let metadata = |options| -> acorde_render_svg::RenderMetadata {
        serde_json::from_str(
            &render_score_metadata(&score_json, &layout_json, options).expect("metadata renders"),
        )
        .expect("metadata JSON parses")
    };
    let compact = metadata(compact_options);
    let spacious = metadata(spacious_options);
    let bounds = |metadata: &acorde_render_svg::RenderMetadata, staff| {
        let note = metadata
            .address_bounds
            .iter()
            .find(|bounds| bounds.staff == staff)
            .expect("staff note has bounds");
        (note.y, note.height)
    };
    assert_eq!(compact.note_count, spacious.note_count);
    assert!((spacious.height - compact.height - 120.0).abs() < 0.1);
    assert!((bounds(&spacious, 1).0 - bounds(&compact, 1).0 - 120.0).abs() < 0.1);
    assert!((bounds(&spacious, 0).0 - bounds(&compact, 0).0).abs() < 0.1);
    assert!((bounds(&spacious, 1).1 - bounds(&compact, 1).1).abs() < 0.1);
    let playback = to_playback_events_ex(&score_json, "{}").expect("playback computes");
    assert_eq!(
        serde_json::from_str::<Vec<acorde_core::PlaybackEvent>>(&playback)
            .expect("events parse")
            .len(),
        2
    );
    assert_eq!(playback, to_playback_events_ex(&score_json, "{}").unwrap());
    assert!(render_score_svg(&score_json, r#"{"staff_gap":0}"#).is_err());
    assert!(render_score_svg(&score_json, r#"{"staff_gap":"bad"}"#).is_err());
}

#[wasm_bindgen_test]
fn engine_undo_empty_returns_err() {
    let mut engine = ScoreEngine::new();
    assert!(engine.undo().is_err());
}

#[wasm_bindgen_test]
fn browser_render_contract_roundtrips_and_rejects_bad_json() {
    let score_json = serde_json::to_string(&Score::default()).unwrap();
    let layout_json = compute_layout_ex(&score_json, r#"{"measures_per_row":4}"#).unwrap();
    let svg = render_score_svg_with_layout(&score_json, &layout_json, "{}").unwrap();
    assert!(svg.starts_with("<svg"));
    let row = render_score_svg_row(&score_json, &layout_json, 0, "{}").unwrap();
    assert!(row.starts_with("<svg"));
    let metadata = render_score_metadata(&score_json, &layout_json, "{}").unwrap();
    assert!(metadata.contains("contract_version"));
    assert!(metadata.contains("accessible_text"));
    assert!(metadata.contains("address_bounds"));
    assert!(metadata.contains("score_texts"));
    assert!(metadata.contains("tablature_positions"));
    assert!(metadata.contains("note_semantics"));
    assert_eq!(render_preflight(&score_json).unwrap(), "[]");
    assert_eq!(glyph_resource_contract_version(), 1);
    let descriptor = r#"{
            "contract_version":1,
            "resource_key":"publisher-font-v2",
            "metrics_contract_version":1,
            "license_notice":"licensed by publisher",
            "fallback":"Reject"
        }"#;
    assert!(validate_glyph_resource_descriptor(descriptor).is_ok());
    assert!(validate_glyph_resource_descriptor("{}").is_err());
    let print_layout = compute_print_layout(&score_json, "{}").unwrap();
    assert!(print_layout.contains("contract_version"));
    assert!(print_layout.contains("pages"));
    let page_trees = export_page_render_trees(&score_json, "{}").unwrap();
    assert!(page_trees.contains("contract_version"));
    assert!(page_trees.contains("nodes"));
    assert!(validate_page_render_trees(&score_json, &page_trees).is_ok());
    let native_trees = acorde_layout::compute_print_layout(
        &Score::default(),
        &acorde_layout::PrintConfig::default(),
    )
    .unwrap()
    .export_page_render_trees(&Score::default())
    .unwrap();
    // Compare both through JSON text: f32 fields print shortest-form there, while
    // `to_value` widens them to f64 (38.4 vs 38.400001525878906).
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&page_trees).unwrap(),
        serde_json::from_str::<serde_json::Value>(&serde_json::to_string(&native_trees).unwrap())
            .unwrap()
    );
    assert!(compute_print_layout(&score_json, "not-json").is_err());
    assert!(render_score_svg_with_layout("{}", &layout_json, "{}").is_err());
    assert!(render_score_svg_row(&score_json, &layout_json, 99, "{}").is_err());
    assert!(render_score_metadata(&score_json, "not-json", "{}").is_err());

    let mut view_score = Score::default();
    let mut view = acorde_core::ScoreView::linked_part("part", "Part", 0);
    view.layout.measures_per_row = Some(1);
    view_score.views.push(view);
    let view_score_json = serde_json::to_string(&view_score).unwrap();
    let view_layout = compute_print_layout_for_view(&view_score_json, "{}", "part").unwrap();
    assert!(view_layout.contains("systems"));
    let view_trees = export_page_render_trees_for_view(&view_score_json, "{}", "part").unwrap();
    assert!(validate_page_render_trees(&view_score_json, &view_trees).is_ok());
}

#[wasm_bindgen_test]
fn offline_manifest_matches_native_core_contract() {
    let mut score = Score::new("offline", 120, 4, 4, 0, 1);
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
    let options = acorde_core::PlaybackOptions::default();
    let request = {
        let mut value = acorde_core::OfflineRenderRequest::default();
        value.sample_rate_hz = 48_000;
        value.release_tail_millis = 100;
        value
    };
    let score_json = serde_json::to_string(&score).unwrap();
    let options_json = serde_json::to_string(&options).unwrap();
    let request_json = serde_json::to_string(&request).unwrap();
    let wasm: serde_json::Value = serde_json::from_str(
        &build_offline_render_manifest(&score_json, &options_json, &request_json).unwrap(),
    )
    .unwrap();
    let native = serde_json::to_value(
        acorde_core::build_offline_render_manifest(&score, &options, &request).unwrap(),
    )
    .unwrap();
    assert_eq!(wasm, native);
    assert!(
        wasm["semantic_events"]
            .as_array()
            .is_some_and(|events| events.len() >= 4)
    );
    assert!(
        validate_offline_render_manifest(
            &serde_json::to_string(&wasm).expect("manifest JSON serializes")
        )
        .is_ok()
    );
    let mut invalid = wasm;
    invalid["duration_frames"] = serde_json::json!(1);
    assert!(
        validate_offline_render_manifest(
            &serde_json::to_string(&invalid).expect("invalid manifest JSON serializes")
        )
        .is_err()
    );
}

#[wasm_bindgen_test]
fn tuplet_duration_scaling_matches_native_core_contract() {
    let mut score = Score::new("tuplet scaling", 120, 4, 4, 0, 1);
    let mut note = acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 4),
        acorde_core::Duration::Quarter,
    );
    note.tuplet = Some(acorde_core::TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let command = acorde_core::Command::ScaleVoiceRange(acorde_core::ScaleVoiceRangeCmd::new(
        0,
        0,
        0,
        0,
        0,
        acorde_core::DurationScale::Half,
    ));
    let score_json = serde_json::to_string(&score).unwrap();
    let command_json = serde_json::to_string(&command).unwrap();
    let mut wasm: serde_json::Value =
        serde_json::from_str(&apply_score_command(&score_json, &command_json).unwrap()).unwrap();

    let mut native = acorde_core::ScoreEngine::new();
    native.try_replace_score(score).unwrap();
    let hint = native.apply(command).unwrap();
    let mut native = serde_json::json!({ "score": native.score, "hint": hint });
    fn remove_generated_ids(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Array(items) => {
                for item in items {
                    remove_generated_ids(item);
                }
            }
            serde_json::Value::Object(object) => {
                object.remove("id");
                for value in object.values_mut() {
                    remove_generated_ids(value);
                }
            }
            _ => {}
        }
    }
    remove_generated_ids(&mut wasm);
    remove_generated_ids(&mut native);
    assert_eq!(wasm, native);
}

#[wasm_bindgen_test]
fn tuplet_measure_split_matches_native_core_contract() {
    let mut score = Score::new("tuplet split", 120, 4, 4, 0, 1);
    let ratio = acorde_core::TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    };
    let mut first = acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 4),
        acorde_core::Duration::Quarter,
    );
    first.tuplet = Some(ratio.clone());
    let mut second = acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::D, 4),
        acorde_core::Duration::Quarter,
    );
    second.tuplet = Some(ratio.clone());
    let mut third = acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::E, 4),
        acorde_core::Duration::Quarter,
    );
    third.tuplet = Some(ratio);
    let fourth = acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::F, 4),
        acorde_core::Duration::Half,
    );
    score.parts[0].staves[0].measures[0].voices[0] = vec![first, second, third, fourth];
    let command = acorde_core::Command::SplitMeasure(acorde_core::SplitMeasureCmd {
        measure_index: 0,
        split_at_beats: 2.0,
    });
    let score_json = serde_json::to_string(&score).unwrap();
    let command_json = serde_json::to_string(&command).unwrap();
    let wasm: serde_json::Value =
        serde_json::from_str(&apply_score_command(&score_json, &command_json).unwrap()).unwrap();

    let mut native = acorde_core::ScoreEngine::new();
    native.try_replace_score(score).unwrap();
    let hint = native.apply(command).unwrap();
    let native = serde_json::json!({ "score": native.score, "hint": hint });
    assert_eq!(wasm, native);
}

#[wasm_bindgen_test]
fn score_fragment_matches_native_core_contract() {
    let mut score = Score::new("fragment", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 4),
        acorde_core::Duration::Quarter,
    )];
    let selections = vec![acorde_core::ScoreFragmentSelection {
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
    }];
    let score_json = serde_json::to_string(&score).unwrap();
    let selections_json = serde_json::to_string(&selections).unwrap();
    let wasm: serde_json::Value =
        serde_json::from_str(&extract_score_fragment(&score_json, &selections_json).unwrap())
            .unwrap();
    let native =
        serde_json::to_value(acorde_core::extract_score_fragment(&score, &selections).unwrap())
            .unwrap();
    assert_eq!(wasm, native);
}

#[wasm_bindgen_test]
fn browser_render_preflight_accepts_percussion_clef() {
    let mut score = Score::new("preflight", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].clef = acorde_core::Clef::Percussion;
    let score_json = serde_json::to_string(&score).unwrap();
    let report = render_preflight(&score_json).unwrap();
    assert_eq!(report, "[]");
}

#[wasm_bindgen_test]
fn browser_render_preflight_preserves_text_boundary_diagnostics() {
    let mut score = Score::new("preflight", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0]
        .texts
        .push(acorde_core::StyledText::new(
            acorde_core::TextStyle::Expression,
            "bad\u{1}".to_string(),
        ));
    let score_json = serde_json::to_string(&score).unwrap();
    let report = render_preflight(&score_json).unwrap();
    assert!(report.contains("InvalidXmlCharacter"));
    assert!(report.contains("/score/part/1/staff/1/measure/1/text/1"));
}

#[cfg(feature = "soundfont")]
#[wasm_bindgen_test]
fn browser_soundfont_snapshot_exposes_materialized_zone_metadata() {
    let snapshot = soundfont_preset_snapshot(
        include_bytes!("../../../../tests/fixtures/UprightPianoKW-small-20190703.sf2"),
        "fixture-provider",
        0,
        0,
    )
    .unwrap();
    assert!(snapshot.contains("\"format\":\"Sf2\""));
    assert!(snapshot.contains("\"checksum\":"));
    assert!(snapshot.contains("\"provider_version\":\"fixture-provider\""));
    assert!(snapshot.contains("\"zones\":["));
}

#[wasm_bindgen_test]
fn browser_analysis_cache_reuses_results_and_reports_stats() {
    let score_json = serde_json::to_string(&Score::default()).unwrap();
    let mut cache = AnalysisCache::new(2).unwrap();
    assert_eq!(cache.capacity(), 2);
    let first = cache.analyze(&score_json).unwrap();
    let second = cache.analyze(&score_json).unwrap();
    assert_eq!(first, second);
    assert_eq!(cache.len(), 1);
    let stats = cache.stats().unwrap();
    assert!(stats.contains("\"hits\":1"));
    assert!(stats.contains("\"misses\":1"));
}

#[wasm_bindgen_test]
fn browser_analysis_preserves_microtonal_intervals_and_key_weights() {
    let mut score = Score::new("microtone", 120, 9, 8, 0, 1);
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(acorde_core::Note::new(
        acorde_core::Pitch::try_with_microtone(acorde_core::Step::C, 4, 0, 25)
            .expect("valid microtone"),
        acorde_core::Duration::Whole,
    ));
    voice.push(acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::D, 4),
        acorde_core::Duration::Eighth,
    ));
    let score_json = serde_json::to_string(&score).unwrap();
    let analysis = analyze_score(&score_json).unwrap();
    assert!(analysis.contains("\"cents\":175"));
    assert!(analysis.contains("\"weighted_covered_beats\":"));
    assert!(analysis.contains("\"total_duration_beats\":4.5"));
}

#[wasm_bindgen_test]
fn browser_aarden_essen_keys_match_the_native_candidate_set() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [
        acorde_core::Step::C,
        acorde_core::Step::D,
        acorde_core::Step::E,
        acorde_core::Step::F,
        acorde_core::Step::G,
        acorde_core::Step::A,
        acorde_core::Step::B,
        acorde_core::Step::C,
    ] {
        voice.push(acorde_core::Note::new(
            acorde_core::Pitch::new(step, 4),
            acorde_core::Duration::Eighth,
        ));
    }
    let score_json = serde_json::to_string(&score).unwrap();
    let result = estimate_keys_with_aarden_essen_profile(&score_json).unwrap();
    let parsed: Vec<acorde_analysis::KeyEstimate> = serde_json::from_str(&result).unwrap();
    assert_eq!(
        parsed,
        acorde_analysis::estimate_keys_with_aarden_essen_profile(&score)
    );
}

#[wasm_bindgen_test]
fn browser_analysis_diff_reports_category_changes() {
    let previous_score = Score::default();
    let mut current_score = Score::default();
    let voice = &mut current_score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [
        acorde_core::Step::C,
        acorde_core::Step::E,
        acorde_core::Step::G,
    ] {
        voice.push(acorde_core::Note::new(
            acorde_core::Pitch::new(step, 4),
            acorde_core::Duration::Quarter,
        ));
    }
    let previous = analyze_score(&serde_json::to_string(&previous_score).unwrap()).unwrap();
    let current = analyze_score(&serde_json::to_string(&current_score).unwrap()).unwrap();
    let diff = diff_analysis(&previous, &current).unwrap();
    assert!(diff.contains("Chords"));
    assert!(diff.contains("Intervals"));
}

#[wasm_bindgen_test]
fn browser_compatibility_report_combines_score_and_analysis_gates() {
    let source = serde_json::to_string(&Score::default()).unwrap();
    let mut candidate_score = Score::default();
    candidate_score.metadata.title = "Candidate".to_owned();
    let candidate = serde_json::to_string(&candidate_score).unwrap();
    let report = compatibility_report(&source, &candidate).unwrap();
    assert!(report.contains("\"semantic_equivalent\":false"));
    assert!(report.contains("\"analysis_equivalent\":true"));
    assert!(report.contains("\"lossless\":false"));

    let identical = compatibility_report(&source, &source).unwrap();
    assert!(identical.contains("\"semantic_equivalent\":true"));
    assert!(identical.contains("\"analysis_equivalent\":true"));
    assert!(identical.contains("\"lossless\":true"));
}

#[wasm_bindgen_test]
fn browser_analysis_explanation_roundtrips_provenance() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [
        acorde_core::Step::C,
        acorde_core::Step::E,
        acorde_core::Step::G,
    ] {
        voice.push(acorde_core::Note::new(
            acorde_core::Pitch::new(step, 4),
            acorde_core::Duration::Quarter,
        ));
    }
    let score_json = serde_json::to_string(&score).unwrap();
    let analysis = analyze_score(&score_json).unwrap();
    let address = r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#;
    let provenance = analysis_provenance(&analysis, address).unwrap();
    assert!(provenance.contains("pitch-class-template"));
    let explanation = explain_analysis_change(&analysis, &analysis, address).unwrap();
    assert!(explanation.contains("pitch-class-template"));
    assert!(explanation.contains("previous"));
    assert!(explanation.contains("current"));
}

#[wasm_bindgen_test]
fn browser_score_patch_roundtrips() {
    let before = serde_json::to_string(&Score::default()).unwrap();
    let mut after_score = Score::default();
    after_score.metadata.title = "Patched".to_string();
    let after = serde_json::to_string(&after_score).unwrap();
    let patches = score_patch(&before, &after).unwrap();
    let patched = apply_score_patch(&before, &patches).unwrap();
    assert!(patched.contains("Patched"));
    assert!(apply_score_patch(&before, "not-json").is_err());
}

#[wasm_bindgen_test]
fn browser_fingering_selection_is_deterministic() {
    let mut score = Score::default();
    score.parts[0].staves[0].measures[0].voices[0].push(acorde_core::Note::new(
        acorde_core::Pitch::new(acorde_core::Step::C, 4),
        acorde_core::Duration::Quarter,
    ));
    let note = &mut score.parts[0].staves[0].measures[0].voices[0][0];
    note.fingerings = vec![3, 1, 4];
    note.fingering = Some(3);
    let score_json = serde_json::to_string(&score).unwrap();
    assert_eq!(
        select_fingering(&score_json, 0, 0, 0, 0, 0, "source-order").unwrap(),
        "3"
    );
    assert_eq!(
        select_fingering(&score_json, 0, 0, 0, 0, 0, "lowest").unwrap(),
        "1"
    );
    assert_eq!(
        select_fingering(&score_json, 0, 0, 0, 0, 0, "highest").unwrap(),
        "4"
    );
    assert!(select_fingering(&score_json, 9, 0, 0, 0, 0, "lowest").is_err());
}

#[wasm_bindgen_test]
fn browser_json_limits_reject_oversized_inputs() {
    let oversized_score = "{".to_string() + &"x".repeat(MAX_SCORE_JSON_BYTES);
    assert!(render_score_svg(&oversized_score, "{}").is_err());

    let oversized_options = "{".to_string() + &"x".repeat(MAX_OPTIONS_JSON_BYTES);
    let score_json = serde_json::to_string(&Score::default()).unwrap();
    assert!(render_score_svg(&score_json, &oversized_options).is_err());
}
