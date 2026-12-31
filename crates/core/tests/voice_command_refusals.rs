//! Voice and staff restructuring commands refuse bad addresses without changing the score.

use acorde_core::{Clef, Command, Duration, Note, Pitch, Score, ScoreEngine, Staff, Step};
use serde_json::{Value, json};

fn engine() -> ScoreEngine {
    let mut score = Score::new("4/4", 90, 4, 4, 0, 2);
    let mut second = Staff::new(Clef::Bass);
    second.measures = score.parts[0].staves[0].measures.clone();
    let chord = {
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Half);
        note.pitches.push(Pitch::new(Step::E, 4));
        note
    };
    score.parts[0].staves[0].measures[0].voices[0] = vec![chord.clone(), chord];
    score.parts[0].staves.push(second);
    let mut engine = ScoreEngine::new();
    engine.try_replace_score(score).expect("score");
    engine
}

fn refused(command: Value) {
    let mut engine = engine();
    let before = serde_json::to_value(&engine.score).expect("json");
    let parsed: Command = serde_json::from_value(command.clone()).expect("command");
    assert!(engine.apply(parsed).is_err(), "{command}");
    assert_eq!(
        before,
        serde_json::to_value(&engine.score).expect("json"),
        "{command}"
    );
}

/// Refuse every variant made by replacing one field of a command that is accepted.
fn check(valid: Value, variants: &[(&str, Value)]) {
    let parsed: Command = serde_json::from_value(valid.clone()).expect("command");
    engine()
        .apply(parsed)
        .unwrap_or_else(|error| panic!("{valid}: {error}"));
    for (field, value) in variants {
        let mut command = valid.clone();
        command[*field] = value.clone();
        refused(command);
    }
}

#[test]
fn exchange_voices() {
    check(
        json!({"type":"exchange_voices","part_index":0,"staff_index":0,
               "start_measure":0,"end_measure":1,"first_voice":0,"second_voice":1}),
        &[
            ("first_voice", json!(4)),
            ("second_voice", json!(4)),
            ("second_voice", json!(0)),
            ("part_index", json!(9)),
            ("staff_index", json!(9)),
            ("end_measure", json!(9)),
        ],
    );
}

#[test]
fn move_or_copy_voice_range() {
    let at = |part, staff, measure, voice| json!({"part":part,"staff":staff,"measure":measure,"voice":voice,"note":0});
    check(
        json!({"type":"move_or_copy_voice_range","source_start":at(0,0,0,0),
               "source_end":at(0,0,0,0),"target":at(0,1,1,0),"move_source":true}),
        &[
            ("source_end", at(0, 1, 0, 0)),
            ("source_start", at(0, 0, 0, 5)),
            ("target", at(0, 0, 0, 0)),
            ("target", at(9, 0, 0, 0)),
            ("target", at(0, 0, usize::MAX, 0)),
        ],
    );
}

#[test]
fn implode_and_explode() {
    let mut implodable = engine();
    for command in [
        json!({"type":"explode_chord_pitches","part_index":0,"source_staff":0,
               "target_staves":[0,1],"start_measure":0,"end_measure":0}),
        json!({"type":"implode_staves","part_index":0,"source_staves":[0,1],
               "target_staff":0,"start_measure":0,"end_measure":0}),
        json!({"type":"explode_voices","part_index":0,"source_staff":0,
               "target_staves":[0,1],"start_measure":0,"end_measure":0}),
    ] {
        let parsed: Command = serde_json::from_value(command.clone()).expect("command");
        implodable
            .apply(parsed)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let bad_ranges = [("part_index", json!(9)), ("end_measure", json!(9))];
    for (kind, list, anchor) in [
        ("implode_staves", "source_staves", "target_staff"),
        ("explode_voices", "target_staves", "source_staff"),
        ("explode_chord_pitches", "target_staves", "source_staff"),
    ] {
        let mut valid = json!({"type":kind,"part_index":0,"start_measure":0,"end_measure":0});
        valid[list] = json!([0, 1]);
        valid[anchor] = json!(0);
        for (field, value) in bad_ranges.iter().cloned().chain([
            (list, json!([0])),
            (list, json!([0, 0])),
            (list, json!([0, 9])),
            (list, json!([0, 1, 2, 3, 4])),
            (anchor, json!(9)),
        ]) {
            let mut command = valid.clone();
            command[field] = value;
            refused(command);
        }
    }
}

#[test]
fn scale_voice_range() {
    check(
        json!({"type":"scale_voice_range","part_index":0,"staff_index":0,"voice":0,
               "start_measure":0,"end_measure":0,"scale":"half"}),
        &[
            ("voice", json!(4)),
            ("part_index", json!(9)),
            ("staff_index", json!(9)),
            ("end_measure", json!(9)),
            ("scale", json!("double")),
        ],
    );
}
