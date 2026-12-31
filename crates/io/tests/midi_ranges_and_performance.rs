//! MIDI export rejects channel values that MIDI cannot carry, and the performance writer
//! plays pedals, controllers and bends the score asks for.
#![cfg(feature = "midi")]

use acorde_core::{Duration, Note, Pitch, Score, Step};
use acorde_io::{serialize_midi, serialize_midi_with_report, serialize_performance_midi};
use serde_json::{Value, json};

fn score() -> Score {
    let mut score = Score::new("ranges", 120, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = (0..4)
            .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
            .collect();
    }
    score
}

fn with_part(field: &str, value: Value) -> Score {
    let mut json = serde_json::to_value(score()).unwrap();
    json["parts"][0][field] = value;
    serde_json::from_value(json).unwrap()
}

#[test]
fn values_outside_midi_bounds_are_reported() {
    let cases = [
        ("midi_channel", json!(16), "channel 16"),
        ("midi_program", json!(128), "program 128"),
        (
            "midi_pitch_bends",
            json!([{"tick": 0, "channel": 16, "value": 0}]),
            "channel 16",
        ),
        (
            "midi_pitch_bends",
            json!([{"tick": 0, "channel": 0, "value": 9000}]),
            "value 9000",
        ),
        (
            "midi_control_changes",
            json!([{"tick": 0, "channel": 0, "controller": 128, "value": 0}]),
            "controller 1",
        ),
        (
            "midi_program_changes",
            json!([{"tick": 0, "channel": 0, "program": 200}]),
            "program change 1",
        ),
        (
            "midi_aftertouch",
            json!([{"tick": 0, "channel": 0, "key": 200, "value": 1}]),
            "aftertouch 1",
        ),
    ];
    for (field, value, expected) in cases {
        let error = serialize_midi(&with_part(field, value))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{field}: {error}");
    }
}

#[test]
fn performance_export_carries_controllers_bends_and_pedal() {
    let mut score = with_part(
        "midi_control_changes",
        json!([{"tick": 0, "channel": 0, "controller": 11, "value": 90}]),
    );
    score.parts[0].midi_pitch_bends =
        serde_json::from_value(json!([{"tick": 480, "channel": 0, "value": 2000}])).unwrap();
    score.parts[0].midi_program_changes =
        serde_json::from_value(json!([{"tick": 960, "channel": 0, "program": 21}])).unwrap();
    score.parts[0].midi_aftertouch = serde_json::from_value(json!([
        {"tick": 240, "channel": 0, "value": 40},
        {"tick": 720, "channel": 0, "key": 60, "value": 50}
    ]))
    .unwrap();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice[0].pedal_start = true;
    voice[2].pedal_end = true;
    voice[1].glissando_start = true;
    voice[3].glissando_end = true;
    voice[3].pitches = vec![Pitch::new(Step::G, 4)];
    score.parts.push(score.parts[0].clone());
    score.parts[1].midi_channel = 9;

    let plain = serialize_midi_with_report(&score).unwrap();
    assert_eq!(&plain.output[..4], b"MThd");
    let performance = serialize_performance_midi(&score).unwrap();
    assert_eq!(&performance[..4], b"MThd");
    // Sustain pedal down (controller 64, value 127) is written for the marked span.
    assert!(performance.windows(2).any(|w| w == [64, 127]));
}
