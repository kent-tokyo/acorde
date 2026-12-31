//! Patches and voice commands must refuse addresses and layouts they cannot honour, and
//! leave the score alone when they do.

use acorde_core::{Command, Score, ScoreEngine, ScorePatch, apply_patch, score_patch};
use serde_json::{Value, json};

fn score() -> Score {
    Score::new("patches", 120, 4, 4, 0, 4)
}

fn patch(name: &str, body: Value) -> ScorePatch {
    serde_json::from_value(json!({ name: body })).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn every_addressed_patch_applies_in_range_and_rejects_out_of_range() {
    let base = score();
    let note = serde_json::to_value(acorde_core::Note::rest(acorde_core::Duration::Quarter))
        .expect("note");
    let cases: Vec<(&str, Value)> = vec![
        ("SetMeasureTexts", json!({"value": []})),
        ("SetFiguredBass", json!({"value": []})),
        ("SetFiguredBassGroups", json!({"value": []})),
        ("SetHarpPedalDiagrams", json!({"value": []})),
        ("SetTimedPedals", json!({"value": []})),
        ("SetTimedDynamics", json!({"value": []})),
        ("SetAccordionRegistrations", json!({"value": []})),
        ("SetBellowsMarks", json!({"value": []})),
        ("SetMeasureTablatureChange", json!({"value": null})),
        ("SetMeasureMidClefs", json!({"value": []})),
        (
            "SetMeasurePresentation",
            json!({"number": 7, "clef": null, "tempo_text": "x", "navigation": null,
                "expression_text": null, "multi_rest_count": null,
                "system_break": true, "page_break": false}),
        ),
        ("SetKeySignature", json!({"value": null})),
        ("SetTimeSignature", json!({"value": null})),
        ("SetTimeVisibility", json!({"hidden": true})),
        ("SetTimeSymbol", json!({"value": null})),
        ("SetBarlines", json!({"left": "Normal", "right": "Final"})),
        ("SetRehearsal", json!({"value": "A"})),
        ("SetVolta", json!({"value": null})),
        ("SetMeasureTempo", json!({"value": 90})),
        ("SetMeasureMetronomeMark", json!({"value": null})),
        ("SetMeasureTempoRamp", json!({"value": 100})),
        ("SetMeasureTempoChanges", json!({"value": []})),
        (
            "AddNote",
            json!({"voice": 0, "note_index": 0, "note": note}),
        ),
        (
            "ReplaceNote",
            json!({"voice": 0, "note_index": 0, "note": note}),
        ),
        ("RemoveNote", json!({"voice": 0, "note_index": 0})),
    ];
    for (name, extra) in cases {
        let body = |part: usize, staff: usize, measure: usize| {
            let mut body = extra.clone();
            body["part"] = json!(part);
            body["staff"] = json!(staff);
            body["measure"] = json!(measure);
            patch(name, body)
        };
        // Adding a note needs room in the bar.
        let mut room = base.clone();
        if name == "AddNote" {
            room.parts[0].staves[0].measures[0].voices[0].clear();
        }
        apply_patch(&room, &[body(0, 0, 0)]).unwrap_or_else(|e| panic!("{name}: {e}"));
        for (part, staff, measure) in [(9, 0, 0), (0, 9, 0), (0, 0, 9)] {
            assert!(
                apply_patch(&base, &[body(part, staff, measure)]).is_err(),
                "{name} {part} {staff} {measure}"
            );
        }
    }
}

#[test]
fn part_and_staff_patches_reject_missing_targets() {
    let base = score();
    for (name, extra) in [
        ("SetPartNames", json!({"name": "a", "short_name": "b"})),
        ("SetPartMidi", json!({"channel": 1, "program": 2})),
        ("SetInstrumentDefinition", json!({"value": null})),
        (
            "SetPartMidiAutomation",
            json!({"pitch_bends": [], "control_changes": [], "program_changes": [], "aftertouch": []}),
        ),
        (
            "SetStaffConfiguration",
            json!({"staff": 0, "clef": "Bass", "transpose_semitones": 2}),
        ),
        ("SetTablatureConfig", json!({"staff": 0, "value": null})),
        (
            "SetStaffPresentation",
            json!({"staff": 0, "value": serde_json::to_value(&base.parts[0].staves[0].presentation).expect("presentation")}),
        ),
    ] {
        let mut body = extra.clone();
        body["part"] = json!(0);
        apply_patch(&base, &[patch(name, body.clone())]).unwrap_or_else(|e| panic!("{name}: {e}"));
        body["part"] = json!(9);
        assert!(
            apply_patch(&base, &[patch(name, body.clone())]).is_err(),
            "{name}"
        );
        if body.get("staff").is_some() {
            body["part"] = json!(0);
            body["staff"] = json!(9);
            assert!(apply_patch(&base, &[patch(name, body)]).is_err(), "{name}");
        }
    }
}

#[test]
fn structural_differences_fall_back_to_replacing_the_score() {
    let a = score();
    let mut grouped = a.clone();
    grouped.parts[0].name_hidden = true;
    let patches = score_patch(&a, &grouped);
    assert!(matches!(patches[..], [ScorePatch::ReplaceScore { .. }]));
    let mut longer = a.clone();
    longer.parts[0].staves[0].measures.pop();
    let patches = score_patch(&a, &longer);
    let applied = apply_patch(&a, &patches).expect("replace");
    assert_eq!(applied.parts[0].staves[0].measures.len(), 3);
    let mut titled = a.clone();
    titled.metadata.copyright = "c".into();
    titled.settings.tempo_bpm = 77;
    titled.parts[0].staves[0].measures[1].system_break = true;
    let applied = apply_patch(&a, &score_patch(&a, &titled)).expect("patch");
    assert_eq!(applied.metadata.copyright, "c");
    assert_eq!(applied.settings.tempo_bpm, 77);
    assert!(applied.parts[0].staves[0].measures[1].system_break);
}

fn address(part: usize, staff: usize, measure: usize, voice: usize) -> Value {
    json!({"part": part, "staff": staff, "measure": measure, "voice": voice, "note": 0})
}

fn refused(command: Value, expected: &str) {
    let mut engine = ScoreEngine::new();
    engine.replace_score(score());
    let before = serde_json::to_value(&engine.score).expect("score");
    let command: Command =
        serde_json::from_value(command.clone()).unwrap_or_else(|e| panic!("{command}: {e}"));
    let error = engine.apply(command).expect_err(expected).to_string();
    assert!(error.contains(expected), "{expected}: {error}");
    assert_eq!(serde_json::to_value(&engine.score).expect("score"), before);
}

#[test]
fn voice_commands_refuse_impossible_requests() {
    let exchange = |a: usize, b: usize, end: usize, part: usize, staff: usize| {
        json!({"type": "exchange_voices", "part_index": part, "staff_index": staff,
            "start_measure": 0, "end_measure": end, "first_voice": a, "second_voice": b})
    };
    refused(exchange(4, 0, 0, 0, 0), "4");
    refused(exchange(0, 4, 0, 0, 0), "4");
    refused(exchange(1, 1, 0, 0, 0), "distinct");
    refused(exchange(0, 1, 9, 0, 0), "9");
    refused(exchange(0, 1, 0, 9, 0), "9");
    refused(exchange(0, 1, 0, 0, 9), "9");

    let copy = |start: Value, end: Value, target: Value, move_source: bool| {
        json!({"type": "move_or_copy_voice_range", "source_start": start, "source_end": end,
            "target": target, "move_source": move_source})
    };
    refused(
        copy(
            address(0, 0, 0, 0),
            address(0, 0, 0, 1),
            address(0, 0, 1, 0),
            false,
        ),
        "share part",
    );
    refused(
        copy(
            address(0, 0, 0, 4),
            address(0, 0, 0, 4),
            address(0, 0, 1, 0),
            false,
        ),
        "4",
    );
    refused(
        copy(
            address(0, 0, 0, 0),
            address(0, 0, 1, 0),
            address(0, 0, 1, 0),
            true,
        ),
        "onto itself",
    );

    let implode = |sources: &[usize], target: usize| {
        json!({"type": "implode_staves", "part_index": 0, "source_staves": sources,
            "target_staff": target, "start_measure": 0, "end_measure": 0})
    };
    refused(implode(&[0, 0], 0), "distinct");
    refused(implode(&[0, 1], 2), "must be included");
    refused(implode(&[0, 9], 0), "9");

    for kind in ["explode_voices", "explode_chord_pitches"] {
        refused(
            json!({"type": kind, "part_index": 0, "source_staff": 0, "target_staves": [1, 0],
                "start_measure": 0, "end_measure": 0}),
            "begin with the source staff",
        );
    }
}
