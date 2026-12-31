#![cfg(feature = "unstable-arrangement")]
//! The preset and layer APIs name why they refuse a request instead of guessing.

use acorde_core::{
    AccordionBassMode, AccordionLayerShuffleOptions, AccordionMelodicVoice,
    AccordionPresetSelection, AccordionPreviousConfig, AccordionShuffleOptions,
    AccordionSwingPolicy, Duration, Note, Pitch, PositionedAccordionChord, Score, Step,
    accordion_preset_capabilities, arrange_accordion_layers, arrange_accordion_preset,
    arrange_from_resolved_layers, arrange_from_resolved_preset, shuffle_accordion_layers,
    shuffle_accordion_preset,
};

fn input() -> (Score, AccordionPresetSelection) {
    let mut score = Score::new("4/4", 90, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![
            Note::new(Pitch::new(Step::E, 5), Duration::Half),
            Note::new(Pitch::new(Step::G, 5), Duration::Half),
        ];
    }
    let chords = (0..2)
        .map(|measure_index| PositionedAccordionChord {
            measure_index,
            offset_beats: 0.0,
            chord: serde_json::from_value(
                serde_json::json!({"root":"C", "kind":"major", "bass":null}),
            )
            .expect("chord"),
        })
        .collect();
    let selection = AccordionPresetSelection {
        chords,
        alternative_chords: None,
        inversion: None,
        bass_mode: AccordionBassMode::StandardBass,
    };
    (score, selection)
}

fn code<T: serde::Serialize>(result: &T) -> String {
    serde_json::to_value(result).expect("json")["diagnostics"][0]["code"]
        .as_str()
        .unwrap_or("accepted")
        .to_string()
}

#[test]
fn every_preset_arranges_replays_and_shuffles() {
    let (score, mut selection) = input();
    for preset in accordion_preset_capabilities().presets {
        selection.bass_mode = if preset.requires_free_bass {
            AccordionBassMode::FreeBass
        } else {
            AccordionBassMode::StandardBass
        };
        let result = arrange_accordion_preset(&score, selection.clone(), &preset.id);
        if let Some(config) = result.resolved_config {
            let replay = arrange_from_resolved_preset(&score, config);
            assert_eq!(
                replay.score.is_some(),
                result.score.is_some(),
                "{}",
                preset.id
            );
        }
    }
}

#[test]
fn preset_requests_are_refused_by_name() {
    let (score, selection) = input();
    assert_eq!(
        code(&arrange_accordion_preset(&score, selection.clone(), "nope")),
        "unknown-preset"
    );
    let ids: Vec<String> = accordion_preset_capabilities()
        .presets
        .iter()
        .map(|preset| preset.id.clone())
        .collect();
    let config = arrange_accordion_preset(&score, selection.clone(), &ids[0])
        .resolved_config
        .expect("config");

    let mut old = config.clone();
    old.contract_version = 9;
    assert_eq!(
        code(&arrange_from_resolved_preset(&score, old.clone())),
        "unsupported-version"
    );
    let mut garbled = config.clone();
    garbled.input_fingerprint = "zz".into();
    assert_eq!(
        code(&arrange_from_resolved_preset(&score, garbled)),
        "unsupported-version"
    );
    let mut legacy = config.clone();
    legacy.input_fingerprint = "0123456789abcdef".into();
    legacy.engine_version = "1.3.4+arrangement-presets.1".into();
    assert_eq!(
        code(&arrange_from_resolved_preset(&score, legacy)),
        "input-mismatch"
    );
    let mut swapped = config.clone();
    swapped.preset_id = ids[ids.len() - 1].clone();
    assert_eq!(
        code(&arrange_from_resolved_preset(&score, swapped)),
        "invalid-configuration"
    );

    let request = AccordionShuffleOptions {
        selection: selection.clone(),
        alternative_selections: Vec::new(),
        allowed_preset_ids: ids.clone(),
        seed: "7".into(),
        previous_config: Some(config.clone()),
    };
    assert_eq!(
        code(&shuffle_accordion_preset(&score, request.clone())),
        "accepted"
    );
    let mut bad = request.clone();
    bad.seed = "-1".into();
    assert_eq!(code(&shuffle_accordion_preset(&score, bad)), "invalid-seed");
    let mut bad = request.clone();
    bad.alternative_selections = vec![selection.clone(); 4];
    assert_eq!(
        code(&shuffle_accordion_preset(&score, bad)),
        "input-too-large"
    );
    let mut bad = request.clone();
    bad.allowed_preset_ids = vec!["nope".into()];
    assert_eq!(
        code(&shuffle_accordion_preset(&score, bad)),
        "unknown-preset"
    );
    let mut bad = request.clone();
    bad.previous_config = Some(old);
    assert_eq!(
        code(&shuffle_accordion_preset(&score, bad)),
        "previous-mismatch"
    );
    let mut bad = request.clone();
    bad.allowed_preset_ids = Vec::new();
    assert_ne!(code(&shuffle_accordion_preset(&score, bad)), "accepted");
}

#[test]
fn layer_requests_are_refused_by_name() {
    let (score, selection) = input();
    let request = AccordionLayerShuffleOptions {
        selection: selection.clone(),
        alternative_selections: Vec::new(),
        allowed_accompaniments: vec![None],
        allowed_melodic_voices: vec![
            AccordionMelodicVoice::Unchanged,
            AccordionMelodicVoice::OctaveBelow,
        ],
        allowed_swing_policies: vec![AccordionSwingPolicy::Straight],
        seed: "3".into(),
        previous_config: None,
    };
    let first = shuffle_accordion_layers(&score, request.clone());
    let config = first.resolved_config.expect("config");
    let mut again = request.clone();
    again.previous_config = Some(AccordionPreviousConfig::Layers(config.clone()));
    assert_eq!(code(&shuffle_accordion_layers(&score, again)), "accepted");

    let replay = arrange_accordion_layers(&score, config.options.clone());
    assert!(replay.score.is_some());
    let mut old = config.clone();
    old.contract_version = 9;
    assert_eq!(
        code(&arrange_from_resolved_layers(&score, old.clone())),
        "unsupported-version"
    );
    let mut other = config.clone();
    other.input_fingerprint = "v2:0123456789abcdef".into();
    assert_eq!(
        code(&arrange_from_resolved_layers(&score, other)),
        "input-mismatch"
    );

    let mut bad = request.clone();
    bad.seed = "x".into();
    assert_eq!(code(&shuffle_accordion_layers(&score, bad)), "invalid-seed");
    let mut bad = request.clone();
    bad.allowed_swing_policies = vec![AccordionSwingPolicy::Straight; 3];
    assert_eq!(
        code(&shuffle_accordion_layers(&score, bad)),
        "input-too-large"
    );
    let mut bad = request.clone();
    bad.previous_config = Some(AccordionPreviousConfig::Layers(old));
    assert_eq!(
        code(&shuffle_accordion_layers(&score, bad)),
        "previous-mismatch"
    );
    let mut bad = request;
    bad.allowed_melodic_voices = Vec::new();
    assert_ne!(code(&shuffle_accordion_layers(&score, bad)), "accepted");
}
