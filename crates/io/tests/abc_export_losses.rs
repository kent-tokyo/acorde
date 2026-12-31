//! Writing ABC names everything it has to leave out.
#![cfg(feature = "abc")]

use acorde_core::{Barline, Duration, Note, Pitch, Score, Step};
use acorde_io::serialize_abc_with_report;
use serde_json::json;

#[test]
fn every_unrepresentable_field_is_reported() {
    let mut score = Score::new("losses", 120, 4, 4, 0, 3);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    }
    let mut json = serde_json::to_value(&score).unwrap();
    let part = &mut json["parts"][0];
    part["midi_channel"] = json!(2);
    part["midi_program"] = json!(5);
    part["midi_pitch_bends"] = json!([{"tick": 0, "channel": 0, "value": 1}]);
    part["midi_control_changes"] =
        json!([{"tick": 0, "channel": 0, "controller": 1, "value": 1}]);
    part["midi_program_changes"] = json!([{"tick": 0, "channel": 0, "program": 1}]);
    part["midi_aftertouch"] = json!([{"tick": 0, "channel": 0, "value": 1}]);
    part["staves"][0]["clef"] = json!("Treble8vb");
    part["staves"][0]["tablature"] =
        json!({"lines": 6, "tuning_midi": [64, 59, 55, 50, 45, 40]});
    let measure = &mut part["staves"][0]["measures"][0];
    measure["time_sig_hidden"] = json!(true);
    measure["figured_bass_groups"] = json!([
        {"voice": 1, "position_beats": 1.0, "figures": [], "extend_types": ["continue"]},
        {"position_beats": 0.0, "figures": []}
    ]);
    let mut score: Score = serde_json::from_value(json).unwrap();
    let bars = &mut score.parts[0].staves[0].measures;
    bars[0].barline_right = Barline::Dashed;
    bars[1].barline_left = Barline::Invisible;
    bars[1].voices[0][0].ottava_start = Some(acorde_core::OttavaKind::Va8);
    bars[2].voices[0][0].ottava_end = true;
    bars[2].volta = serde_json::from_value(json!({"number": 1, "kind": "end"})).unwrap();

    let report = serialize_abc_with_report(&score).unwrap();
    let text = serde_json::to_string(&report.diagnostics).unwrap();
    for field in [
        "midi_channel",
        "midi_program",
        "midi_pitch_bends",
        "midi_control_changes",
        "midi_program_changes",
        "midi_aftertouch",
        "tablature",
        "figured-bass-groups",
        "time_sig_hidden",
        "barline",
        "ottavas",
        "clef",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
}

#[test]
fn every_clef_is_written() {
    for clef in [
        "Bass",
        "Alto",
        "Tenor",
        "Soprano",
        "MezzoSoprano",
        "Baritone",
        "Bass8vb",
        "Treble8va",
        "Percussion",
    ] {
        let mut score = Score::new("clef", 120, 4, 4, 0, 2);
        score.parts[0].staves[0].clef = serde_json::from_value(json!(clef)).unwrap();
        score.parts[0].staves[0].measures[1].clef =
            Some(serde_json::from_value(json!(clef)).unwrap());
        let report = serialize_abc_with_report(&score).unwrap();
        assert!(report.output.contains("clef="), "{clef}: {}", report.output);
    }
}
