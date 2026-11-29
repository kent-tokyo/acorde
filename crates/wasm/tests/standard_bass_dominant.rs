#![cfg(feature = "unstable-arrangement")]
#![cfg(not(all(
    feature = "playback-only",
    not(any(feature = "full", feature = "viewer"))
)))]
#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn dominant_preset_and_explicit_profile_survive_mscz_playback() {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementResult;
    use acorde_core::{AccordionPresetResult, Score, to_playback_events};
    let source = acorde_wasm::parse_abc("X:1\nM:4/4\nL:1/4\nK:C\nG A B c|]\n").unwrap();
    let original: Score = serde_json::from_str(&source).unwrap();
    let signature = |score: &Score| {
        let mut events = to_playback_events(score, &Default::default())
            .into_iter()
            .map(|e| (e.pitch_midi, e.time_beats, e.duration_beats))
            .collect::<Vec<_>>();
        events.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        events
    };
    for root in ["G", "D"] {
        let selection=serde_json::json!({"chords":[{"measure_index":0,"offset_beats":0,"chord":{"root":root,"kind":"dominant"}}],"alternative_chords":null,"inversion":null,"bass_mode":"standard-bass"}).to_string();
        let result: AccordionPresetResult = serde_json::from_str(
            &acorde_wasm::arrange_accordion_preset(&source, &selection, "bass-pulse").unwrap(),
        )
        .unwrap();
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let output = result.score.unwrap();
        assert_eq!(
            output.parts[0].staves[0].measures[0].voices[0]
                .iter()
                .map(|n| n.pitches.clone())
                .collect::<Vec<_>>(),
            original.parts[0].staves[0].measures[0].voices[0]
                .iter()
                .map(|n| n.pitches.clone())
                .collect::<Vec<_>>()
        );
        let encoded =
            acorde_wasm::serialize_mscz(&serde_json::to_string(&output).unwrap()).unwrap();
        let decoded: Score =
            serde_json::from_str(&acorde_wasm::parse_mscz(&encoded).unwrap()).unwrap();
        assert_eq!(signature(&output), signature(&decoded));
    }
    let options = serde_json::json!({"melody_part":0,"melody_staff":0,"melody_voice":0,"allow_source_omissions":false,"chords":[{"measure_index":0,"offset_beats":0,"chord":{"root":"G","kind":"dominant"}}],"profile":{"bass_buttons":[{"id":"G bass","position":0,"midi":43}],"chord_buttons":[{"id":"G7","position":0,"midi":[67,71,77]}],"max_distance":0},"allow_chord_omissions":true,"allow_chord_additions":false});
    let profiled: StandardBassArrangementResult = serde_json::from_str(
        &acorde_wasm::arrange_standard_bass(&source, &options.to_string()).unwrap(),
    )
    .unwrap();
    assert!(
        profiled.diagnostics.is_empty(),
        "{:?}",
        profiled.diagnostics
    );
    assert_eq!(profiled.actions[0].candidate.omitted_pitch_classes, vec![2]);
    assert_eq!(profiled.actions[0].candidate.chord_midi, vec![67, 71, 77]);
    let output = profiled.score.unwrap();
    let encoded = acorde_wasm::serialize_mscz(&serde_json::to_string(&output).unwrap()).unwrap();
    let decoded: Score = serde_json::from_str(&acorde_wasm::parse_mscz(&encoded).unwrap()).unwrap();
    assert_eq!(signature(&output), signature(&decoded));
    let pulse_options = serde_json::json!({
        "selection": {"chords": [{"measure_index":0,"offset_beats":0,"chord":{"root":"G","kind":"dominant"}}],"alternative_chords":null,"inversion":null,"bass_mode":"standard-bass"},
        "profile": options["profile"], "allow_chord_omissions":true, "allow_chord_additions":false
    });
    let pulse: acorde_core::model::standard_bass_preset::ProfiledBassPulseResult =
        serde_json::from_str(
            &acorde_wasm::arrange_profiled_bass_pulse(&source, &pulse_options.to_string()).unwrap(),
        )
        .unwrap();
    assert!(pulse.diagnostics.is_empty(), "{:?}", pulse.diagnostics);
    assert_eq!(pulse.actions[0].sounding_midi, [43]);
    assert_eq!(pulse.actions[1].sounding_midi, [67, 71, 77]);
    assert_eq!(pulse.actions[1].candidate.omitted_pitch_classes, [2]);
    let pulse_score = pulse.score.unwrap();
    let pulse_encoded =
        acorde_wasm::serialize_mscz(&serde_json::to_string(&pulse_score).unwrap()).unwrap();
    let pulse_decoded: Score =
        serde_json::from_str(&acorde_wasm::parse_mscz(&pulse_encoded).unwrap()).unwrap();
    assert_eq!(signature(&pulse_score), signature(&pulse_decoded));
    let mut missing_pulse = pulse_options;
    missing_pulse["profile"]["chord_buttons"] = serde_json::json!([]);
    let missing_result: acorde_core::model::standard_bass_preset::ProfiledBassPulseResult =
        serde_json::from_str(
            &acorde_wasm::arrange_profiled_bass_pulse(&source, &missing_pulse.to_string()).unwrap(),
        )
        .unwrap();
    assert_eq!(
        missing_result.diagnostics[0].code,
        "no-standard-bass-candidate"
    );
    assert!(missing_result.score.is_none() && missing_result.actions.is_empty());

    let mut missing = options;
    missing["profile"]["chord_buttons"] = serde_json::json!([]);
    let rejected: StandardBassArrangementResult = serde_json::from_str(
        &acorde_wasm::arrange_standard_bass(&source, &missing.to_string()).unwrap(),
    )
    .unwrap();
    assert!(rejected.score.is_none());
    assert_eq!(rejected.diagnostics[0].code, "no-standard-bass-candidate");
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn profiled_plan_passes_actual_buttons_to_pulse() {
    use acorde_core::model::profiled_chord_plan::ProfiledChordPlanResult;
    use acorde_core::model::standard_bass_preset::ProfiledBassPulseResult;
    let source = acorde_wasm::parse_abc("X:1\nM:4/4\nL:1/4\nK:C\nC D E F|]\n").unwrap();
    let plan = serde_json::json!({"contract_version":1,"entries":[{"position":{"measure_index":0,"offset":{"numerator":0,"denominator":1}},"offset_beats":0.0,"chord":{"root":"C","kind":"major-seventh"},"origin":"host-authored","sources":[]}]});
    let profile = serde_json::json!({"bass_buttons":[{"id":"C","position":0,"midi":36}],"chord_buttons":[{"id":"Em","position":0,"midi":[64,67,71]}],"max_distance":0});
    let result: ProfiledChordPlanResult = serde_json::from_str(
        &acorde_wasm::profile_chord_plan(&plan.to_string(), &profile.to_string(), false, false)
            .unwrap(),
    )
    .unwrap();
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let pulse: ProfiledBassPulseResult = serde_json::from_str(
        &acorde_wasm::arrange_profiled_bass_pulse(
            &source,
            &serde_json::to_string(&result.options.unwrap()).unwrap(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(pulse.actions[0].sounding_midi, [36]);
    assert_eq!(pulse.actions[1].sounding_midi, [64, 67, 71]);
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn simultaneous_button_annotation_renders_without_changing_sound() {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementResult;
    use acorde_core::to_playback_events;
    let source = acorde_wasm::parse_abc("X:1\nM:4/4\nL:1/4\nK:C\nC D E F|]\n").unwrap();
    let options = serde_json::json!({"melody_part":0,"melody_staff":0,"melody_voice":0,"allow_source_omissions":false,"chords":[{"measure_index":0,"offset_beats":0,"chord":{"root":"C","kind":"major-seventh"}}],"profile":{"bass_buttons":[{"id":"C bass","position":0,"midi":36}],"chord_buttons":[{"id":"Em chord","position":0,"midi":[64,67,71]}],"max_distance":0},"allow_chord_omissions":false,"allow_chord_additions":false}).to_string();
    let normal: StandardBassArrangementResult =
        serde_json::from_str(&acorde_wasm::arrange_standard_bass(&source, &options).unwrap())
            .unwrap();
    let annotated: StandardBassArrangementResult = serde_json::from_str(
        &acorde_wasm::arrange_standard_bass_with_annotations(&source, &options).unwrap(),
    )
    .unwrap();
    assert!(
        annotated.diagnostics.is_empty(),
        "{:?}",
        annotated.diagnostics
    );
    let score = annotated.score.unwrap();
    let svg = acorde_wasm::render_score_svg(&serde_json::to_string(&score).unwrap(), "{}").unwrap();
    assert!(svg.contains("C bass + Em chord"));
    let fingerprint = |s: &acorde_core::Score| {
        to_playback_events(s, &Default::default())
            .into_iter()
            .map(|e| (e.pitch_midi, e.time_beats, e.duration_beats))
            .collect::<Vec<_>>()
    };
    assert_eq!(fingerprint(&normal.score.unwrap()), fingerprint(&score));
    let score_json = serde_json::to_string(&score).unwrap();
    #[cfg(feature = "musicxml")]
    {
        let xml = acorde_wasm::serialize_musicxml(&score_json).unwrap();
        assert!(xml.contains("C bass + Em chord"));
        let parsed: acorde_core::Score =
            serde_json::from_str(&acorde_wasm::parse_musicxml(&xml).unwrap()).unwrap();
        assert_eq!(fingerprint(&score), fingerprint(&parsed));
    }
    let mscz = acorde_wasm::serialize_mscz(&score_json).unwrap();
    let parsed_mscz: acorde_core::Score =
        serde_json::from_str(&acorde_wasm::parse_mscz(&mscz).unwrap()).unwrap();
    assert_eq!(fingerprint(&score), fingerprint(&parsed_mscz));
}
