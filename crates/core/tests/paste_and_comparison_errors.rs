//! Pasting a fragment that does not fit, comparing scores with bad correspondences and
//! extracting a chord plan from hostile sources are refused with a reason.

use acorde_core::{
    Command, CommandStack, Duration, MusicalComparisonOptions, Note, NoteAddr, Pitch, Score,
    ScoreFragment, ScoreFragmentSelection, Step, compare_musical_positions, extract_chord_plan,
    extract_score_fragment,
};
use serde_json::{Value, json};

fn score(bars: u32) -> Score {
    let mut score = Score::new("paste", 120, 4, 4, 0, bars);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = (0..4)
            .map(|_| Note::new(Pitch::new(Step::C, 5), Duration::Quarter))
            .collect();
    }
    score
}

fn fragment(score: &Score) -> ScoreFragment {
    let selection: ScoreFragmentSelection = serde_json::from_value(json!({
        "start": {"part": 0, "staff": 0, "measure": 0, "voice": 0, "note": 0},
        "end": {"part": 0, "staff": 0, "measure": 1, "voice": 0, "note": 3},
    }))
    .unwrap();
    extract_score_fragment(score, std::slice::from_ref(&selection)).unwrap()
}

fn paste(
    fragment: Value,
    target: (usize, usize, usize, usize),
    policy: &str,
) -> Result<(), String> {
    let mut score = score(3);
    let command: Command = serde_json::from_value(json!({
        "type": "paste_score_fragment",
        "fragment": fragment,
        "target": {"part": target.0, "staff": target.1, "measure": target.2,
                   "voice": target.3, "note": 0},
        "policy": policy,
    }))
    .map_err(|error| error.to_string())?;
    CommandStack::new(4)
        .execute(command, &mut score)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[test]
fn a_fragment_that_does_not_fit_is_refused() {
    let good = serde_json::to_value(fragment(&score(2))).unwrap();
    let edit = |pointer: &str, value: Value| {
        let mut changed = good.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        changed
    };
    let edit_insert = |key: &str, value: Value| {
        let mut changed = good.clone();
        changed["voices"][0]["measures"][0][key] = value;
        changed
    };
    let mut twice = good.clone();
    let lane = twice["voices"][0].clone();
    twice["voices"].as_array_mut().unwrap().push(lane);

    paste(good.clone(), (0, 0, 1, 0), "replace").unwrap();
    for (fragment, target, policy, expected) in [
        (
            edit("/contract_version", json!(999)),
            (0, 0, 0, 0),
            "replace",
            "contract version",
        ),
        (edit("/voices", json!([])), (0, 0, 0, 0), "replace", "empty"),
        (good.clone(), (9, 0, 0, 0), "replace", ""),
        (good.clone(), (0, 9, 0, 0), "replace", ""),
        (good.clone(), (0, 0, 9, 0), "replace", ""),
        (good.clone(), (0, 0, 0, 4), "replace", ""),
        (good.clone(), (0, 0, 2, 0), "replace", ""),
        (twice, (0, 0, 0, 0), "replace", "duplicate"),
        (good.clone(), (0, 0, 0, 0), "merge", "merge"),
        (
            edit_insert("cross_staff_targets", json!([null])),
            (0, 0, 0, 0),
            "replace",
            "note count",
        ),
        (
            edit_insert(
                "cross_staff_targets",
                json!([{"staff_offset": 5}, null, null, null]),
            ),
            (0, 0, 0, 0),
            "replace",
            "outside",
        ),
        (
            edit_insert(
                "cross_staff_targets",
                json!([{"staff_offset": 0, "target_voice": 7}, null, null, null]),
            ),
            (0, 0, 0, 0),
            "replace",
            "outside",
        ),
    ] {
        let error = paste(fragment, target, policy).unwrap_err();
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

fn compare(options: Value, reference: &Score, current: &Score) -> Vec<String> {
    let options: MusicalComparisonOptions = serde_json::from_value(options).unwrap();
    let result = compare_musical_positions(reference, current, &options);
    let value = serde_json::to_value(&result).unwrap();
    value["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn comparisons_report_bad_correspondences_and_moved_measures() {
    let a = score(3);
    let voice = json!({"part": 0, "staff": 0, "voice": 0});
    let pair = json!({"reference": voice, "current": voice});
    let addr = |measure: usize, note: usize| {
        serde_json::to_value(NoteAddr {
            part: 0,
            staff: 0,
            measure,
            voice: 0,
            note,
        })
        .unwrap()
    };

    let bad_voice = json!({"reference": {"part": 3, "staff": 0, "voice": 0}, "current": voice});
    assert!(
        compare(json!({"voice_pairs": [bad_voice]}), &a, &a)
            .contains(&"invalid-voice-correspondence".into())
    );
    assert!(
        compare(json!({"voice_pairs": [pair, pair]}), &a, &a)
            .contains(&"invalid-voice-correspondence".into())
    );
    for (reference, current) in [
        (addr(0, 9), addr(0, 0)),
        (addr(0, 0), addr(1, 0)),
        (addr(0, 0), addr(0, 9)),
    ] {
        let options = json!({"voice_pairs": [pair],
            "note_pairs": [{"reference": reference, "current": current}]});
        assert!(compare(options, &a, &a).contains(&"invalid-note-correspondence".into()));
    }
    let twice = json!({"voice_pairs": [pair], "note_pairs": [
        {"reference": addr(0, 0), "current": addr(0, 0)},
        {"reference": addr(0, 0), "current": addr(0, 1)}]});
    assert!(compare(twice, &a, &a).contains(&"invalid-note-correspondence".into()));

    assert!(
        compare(json!({"voice_pairs": [pair]}), &a, &score(2))
            .contains(&"measure-count-mismatch".into())
    );
    let mut renumbered = a.clone();
    renumbered.parts[0].staves[0].measures[1].number = 40;
    assert!(
        compare(json!({"voice_pairs": [pair]}), &a, &renumbered)
            .contains(&"measure-number-mismatch".into())
    );

    let mut edited = a.clone();
    let notes = &mut edited.parts[0].staves[0].measures[0].voices[0];
    notes.remove(1);
    notes[0].pitches = vec![Pitch::new(Step::D, 5)];
    notes[0].dynamic = Some(acorde_core::Dynamic::F);
    edited.parts[0].staves[0].measures[2].voices[0].clear();
    compare(json!({"voice_pairs": [pair]}), &a, &edited);
    compare(json!({"voice_pairs": [pair]}), &edited, &a);
    compare(
        json!({"voice_pairs": [pair],
            "note_pairs": [{"reference": addr(0, 2), "current": addr(0, 0)}]}),
        &a,
        &edited,
    );
}

#[test]
fn chord_plans_name_what_they_could_not_read() {
    let mut source = score(2);
    let chord = |root: &str, kind: &str| {
        serde_json::from_value(json!({"root": root, "kind": kind})).unwrap()
    };
    let notes = &mut source.parts[0].staves[0].measures[0].voices[0];
    notes[0].chord_symbol = Some(chord("C", "major"));
    notes[1].chord_symbol = Some(chord("C", "major"));
    notes[2].chord_symbol = Some(chord("Q", "nonsense"));
    notes[3].chord_symbol = Some(chord("G", "dominant"));
    let voice = &mut source.parts[0].staves[0].measures[1].voices[0];
    voice[0].duration = Duration::Breve;
    voice[1].chord_symbol = Some(chord("F", "major"));

    let options = |edits: Value| {
        let mut full =
            serde_json::to_value(acorde_core::ChordPlanExtractionOptions::default()).unwrap();
        for (key, value) in edits.as_object().unwrap() {
            full[key] = value.clone();
        }
        serde_json::from_value::<acorde_core::ChordPlanExtractionOptions>(full).unwrap()
    };
    let notes = &mut source.parts[0].staves[0].measures[1].voices[0];
    notes[1].is_cue = true;
    let codes = |score: &Score, edits: Value| {
        let result = extract_chord_plan(score, &options(edits));
        serde_json::to_string(&result).unwrap()
    };
    let written = codes(&source, json!({"mode": "written-symbols", "voices": [0]}));
    assert!(written.contains("unresolved-chord-position"), "{written}");
    for edits in [
        json!({"part": 5}),
        json!({"staff": 5}),
        json!({"voices": [0, 9]}),
        json!({"voices": []}),
        json!({"voices": [0, 0]}),
        json!({"source_reference": "x".repeat(10_000)}),
    ] {
        assert!(
            codes(&source, edits.clone()).contains("diagnostics"),
            "{edits}"
        );
    }
    // A written cluster that names no chord is reported when accompaniment is analyzed.
    let mut cluster = score(1);
    cluster.parts[0].staves[0].measures[0].voices[0][0].pitches = vec![
        Pitch::new(Step::C, 4),
        Pitch::new(Step::D, 4),
        Pitch::new(Step::E, 4),
        Pitch::new(Step::F, 4),
    ];
    let analyzed = codes(
        &cluster,
        json!({"mode": "analyze-written-accompaniment", "voices": [0]}),
    );
    assert!(analyzed.contains("unrecognized-chord"), "{analyzed}");
    let mut chords = score(1);
    chords.parts[0].staves[0].measures[0].voices[0][0].pitches = vec![
        Pitch::new(Step::C, 4),
        Pitch::new(Step::C, 4),
        Pitch::new(Step::E, 4),
    ];
    let _ = extract_chord_plan(&chords, &Default::default());
}
