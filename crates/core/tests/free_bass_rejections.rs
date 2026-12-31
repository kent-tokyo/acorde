//! The free-bass splitter names why it will not split a source.

use acorde_core::{Duration, FreeBassOptions, Note, Pitch, Score, Step, split_for_free_bass};
use serde_json::json;

fn melody() -> Score {
    let mut score = Score::new("split", 120, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 5), Duration::Whole)];
    }
    score
}

fn code(score: &Score, options: FreeBassOptions) -> String {
    let result = split_for_free_bass(score, options);
    let value = serde_json::to_value(&result).unwrap();
    assert!(value["score"].is_null() || value["diagnostics"].as_array().unwrap().is_empty());
    value["diagnostics"][0]["code"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn unusable_options_and_sources_are_rejected() {
    let good = FreeBassOptions::default;
    let edited = |pointer: &str, value: serde_json::Value| {
        let mut json = serde_json::to_value(good()).unwrap();
        *json.pointer_mut(pointer).unwrap() = value;
        serde_json::from_value::<FreeBassOptions>(json).unwrap()
    };
    let score = melody();
    for options in [
        edited("/preferred_split_midi", json!(200)),
        edited("/right_hand/highest_midi", json!(200)),
        edited("/left_hand/max_simultaneous_pitches", json!(0)),
        edited("/left_hand/max_simultaneous_pitches", json!(9)),
        edited("/right_hand/max_span_semitones", json!(200)),
    ] {
        assert_eq!(code(&score, options), "invalid-options");
    }
    let mut two_parts = melody();
    two_parts.parts.push(two_parts.parts[0].clone());
    assert_eq!(code(&two_parts, good()), "unsupported-source");

    let mut drums = melody();
    drums.parts[0].midi_channel = 9;
    let mut transposing = melody();
    transposing.parts[0].staves[0].transpose_semitones = 2;
    for source in [drums, transposing] {
        assert_eq!(code(&source, good()), "unsupported-notation");
    }

    let mut crowded = melody();
    crowded.parts[0].staves[0].measures[0].voices[0] = (0..600)
        .map(|_| Note::new(Pitch::new(Step::C, 5), Duration::SixtyFourth))
        .collect();
    assert!(!code(&crowded, good()).is_empty());

    // A tied bass note with a high note above it, and a chord spread over both hands.
    let mut tied = melody();
    let bars = &mut tied.parts[0].staves[0].measures;
    for bar in bars.iter_mut() {
        bar.voices[0][0].pitches = vec![
            Pitch::new(Step::C, 3),
            Pitch::new(Step::E, 5),
            Pitch::new(Step::G, 5),
        ];
    }
    bars[0].voices[0][0].tie_start = true;
    bars[1].voices[0][0].tie_end = true;
    let _ = split_for_free_bass(&tied, good());
    let wide = edited("/preferred_split_midi", json!(1));
    let _ = split_for_free_bass(&tied, wide);
}
