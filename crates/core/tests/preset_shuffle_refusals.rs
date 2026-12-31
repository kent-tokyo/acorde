//! Shuffling accordion presets refuses requests it could not reproduce or bound.
#![cfg(feature = "unstable-arrangement")]

use acorde_core::model::arrange::{AccordionBassMode, PositionedAccordionChord};
use acorde_core::model::arrange_presets::{
    AccordionPresetSelection, AccordionShuffleOptions, arrange_accordion_preset,
    shuffle_accordion_preset,
};
use acorde_core::{Duration, Note, Pitch, Score, Step};
use serde_json::json;

fn melody() -> Score {
    let mut score = Score::new("shuffle", 120, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::E, 5), Duration::Whole)];
    }
    score
}

fn selection() -> AccordionPresetSelection {
    AccordionPresetSelection {
        chords: vec![PositionedAccordionChord {
            measure_index: 0,
            offset_beats: 0.0,
            chord: serde_json::from_value(json!({"root": "C", "kind": "major"})).unwrap(),
        }],
        alternative_chords: None,
        inversion: None,
        bass_mode: AccordionBassMode::StandardBass,
    }
}

fn request() -> AccordionShuffleOptions {
    AccordionShuffleOptions {
        selection: selection(),
        alternative_selections: vec![],
        allowed_preset_ids: vec![],
        seed: "7".into(),
        previous_config: None,
    }
}

fn code(score: &Score, request: AccordionShuffleOptions) -> String {
    let result = shuffle_accordion_preset(score, request);
    result
        .diagnostics
        .first()
        .map(|diagnostic| diagnostic.code.to_string())
        .unwrap_or_default()
}

#[test]
fn each_unusable_request_has_its_own_code() {
    let score = melody();
    let mut bad_seed = request();
    bad_seed.seed = "not a number".into();
    assert_eq!(code(&score, bad_seed), "invalid-seed");

    let mut unknown = request();
    unknown.allowed_preset_ids = vec!["no-such-preset".into()];
    assert_eq!(code(&score, unknown), "unknown-preset");

    let mut large = request();
    large.allowed_preset_ids = vec!["bass-pulse".into(); 100];
    assert_eq!(code(&score, large), "input-too-large");
    let mut two_parts = melody();
    two_parts.parts.push(two_parts.parts[0].clone());
    assert_eq!(code(&two_parts, request()), "input-too-large");

    let config = arrange_accordion_preset(&score, selection(), "bass-pulse")
        .resolved_config
        .expect("bass pulse arranges the melody");
    let mut stale = request();
    let mut previous = config.clone();
    previous.input_fingerprint = "0000000000000000".into();
    stale.previous_config = Some(previous);
    assert_eq!(code(&score, stale), "previous-mismatch");

    let mut broken = request();
    let mut previous = config.clone();
    previous.preset_id = "no-such-preset".into();
    broken.previous_config = Some(previous);
    assert!(!code(&score, broken).is_empty());

    let mut again = request();
    again.previous_config = Some(config);
    let result = shuffle_accordion_preset(&score, again);
    assert!(result.score.is_some() || !result.diagnostics.is_empty());
    assert!(
        arrange_accordion_preset(&score, selection(), "no-such-preset")
            .score
            .is_none()
    );
}

#[test]
fn reductions_refuse_sources_they_cannot_keep_faithful() {
    use acorde_core::model::arrange::{
        AccordionReductionOptions, arrange_for_accordion_with_options,
    };
    let base = || {
        let mut score = melody();
        score.parts.push(score.parts[0].clone());
        score
    };
    let options = || AccordionReductionOptions {
        right_hand_part_index: Some(0),
        left_hand_part_indices: vec![1],
        loss_policy: serde_json::from_value(json!("require-all")).unwrap(),
        octave_fit: false,
    };
    let code = |score: &Score, options: AccordionReductionOptions| {
        arrange_for_accordion_with_options(score, options)
            .diagnostics
            .first()
            .map(|d| d.code.to_string())
            .unwrap_or_default()
    };

    let mut spanned = base();
    spanned.spanners = serde_json::from_value(json!([{
        "id": "s", "kind": "Slur",
        "start": {"part": 0, "staff": 0, "measure": 0, "voice": 0, "note": 0},
        "end": {"part": 0, "staff": 0, "measure": 1, "voice": 0, "note": 0}
    }]))
    .unwrap();
    assert_eq!(code(&spanned, options()), "unsupported-notation");

    let mut viewed = base();
    viewed.views = serde_json::from_value(json!([{"id": "v", "name": "View", "parts": [0]}]))
        .unwrap();
    assert!(!code(&viewed, options()).is_empty());

    // Parts left to the analysis: it picks the right hand and every other part.
    let mut chosen = options();
    chosen.right_hand_part_index = None;
    chosen.left_hand_part_indices.clear();
    chosen.octave_fit = true;
    let result = arrange_for_accordion_with_options(&base(), chosen);
    assert!(result.score.is_some() || !result.diagnostics.is_empty());
}
