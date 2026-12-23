//! Commands with out-of-range fields are refused instead of panicking or exhausting memory.

use acorde_core::{Command, ScoreEngine};
use serde_json::json;

fn apply(value: serde_json::Value) -> bool {
    let command: Command = serde_json::from_value(value).unwrap();
    ScoreEngine::new().apply(command).is_ok()
}

#[test]
fn new_score_measure_count_is_bounded() {
    let new_score = |count: u32| {
        json!({"type": "new_score", "title": "t", "composer": "", "tempo_bpm": 120,
               "time_numerator": 4, "time_denominator": 4, "key_fifths": 0,
               "measure_count": count})
    };
    assert!(apply(new_score(10_000)));
    assert!(!apply(new_score(10_001)));
    assert!(!apply(new_score(u32::MAX)));
}

#[test]
fn a_maximal_measure_index_is_an_error() {
    assert!(!apply(
        json!({"type": "toggle_tie", "part_index": 0, "staff_index": 0,
        "measure_index": usize::MAX, "voice": 0, "note_index": 0})
    ));
}
