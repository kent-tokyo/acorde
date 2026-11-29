//! MSCX export writes a subset of the model. Each field it cannot write is reported at its
//! own path, so a host can tell the user what a MuseScore file will not contain.
#![cfg(feature = "mscz")]

use serde_json::json;

/// A two-part, two-staff score with `edit` applied to its JSON form.
fn score_with(edit: impl FnOnce(&mut serde_json::Value)) -> acorde_core::Score {
    let mut score = acorde_core::Score::new("Losses", 120, 4, 4, 0, 1);
    let mut staff = score.parts[0].staves[0].clone();
    staff.clef = acorde_core::Clef::Bass;
    score.parts[0].staves.push(staff);
    let mut second = score.parts[0].clone();
    second.id = "P2".into();
    score.parts.push(second);
    let mut value = serde_json::to_value(&score).unwrap();
    edit(&mut value);
    serde_json::from_value(value).unwrap()
}

#[test]
fn each_field_mscx_cannot_write_is_reported_at_its_path() {
    type Edit = fn(&mut serde_json::Value);
    let cases: [(&str, Edit); 9] = [
        ("/score/part-groups", |v| {
            v["part_groups"] = json!([{
                "first_part": 0, "last_part": 1, "symbol": "Bracket", "barlines_connect": true
            }]);
        }),
        ("/score/part/1/midi-pitch-bends", |v| {
            v["parts"][0]["midi_pitch_bends"] = json!([{"tick": 0, "channel": 0, "value": 100}]);
        }),
        ("/score/part/1/midi-control-changes", |v| {
            v["parts"][0]["midi_control_changes"] =
                json!([{"tick": 0, "channel": 0, "controller": 7, "value": 90}]);
        }),
        ("/score/part/1/midi-program-changes", |v| {
            v["parts"][0]["midi_program_changes"] =
                json!([{"tick": 0, "channel": 0, "program": 40}]);
        }),
        ("/score/part/1/midi-aftertouch", |v| {
            v["parts"][0]["midi_aftertouch"] =
                json!([{"tick": 0, "channel": 0, "key": null, "value": 30}]);
        }),
        ("/score/part/1/timed-pedals", |v| {
            v["parts"][0]["staves"][0]["measures"][0]["timed_pedals"] =
                json!([{"position_beats": 1.0, "down": true, "number": 1}]);
        }),
        ("/score/part/1/staff/2/transpose-semitones", |v| {
            v["parts"][0]["staves"][1]["transpose_semitones"] = json!(-12);
        }),
        ("/score/spanners/d1", |v| {
            let address =
                |note| json!({"part": 0, "staff": 0, "measure": 0, "voice": 0, "note": note});
            v["parts"][0]["staves"][0]["measures"][0]["voices"][0] = json!([]);
            v["spanners"] = json!([{
                "id": "d1", "kind": "Dashes", "start": address(0), "end": address(0)
            }]);
        }),
        ("/score/spanners/s1", |v| {
            let address =
                |part| json!({"part": part, "staff": 0, "measure": 0, "voice": 0, "note": 0});
            v["spanners"] = json!([{
                "id": "s1", "kind": "Slur", "start": address(0), "end": address(1)
            }]);
        }),
    ];
    let clean = acorde_io::serialize_mscx_with_report(&score_with(|_| {})).unwrap();
    for (path, edit) in cases {
        assert!(
            !clean
                .diagnostics
                .iter()
                .any(|d| d.source_location.as_deref() == Some(path)),
            "{path} reported without the field"
        );
        let report = acorde_io::serialize_mscx_with_report(&score_with(edit))
            .unwrap_or_else(|error| panic!("{path}: {error}"));
        let diagnostic = report
            .diagnostics
            .iter()
            .find(|d| d.source_location.as_deref() == Some(path))
            .unwrap_or_else(|| panic!("{path}: {:?}", report.diagnostics));
        assert_eq!(diagnostic.code, "mscx.export-unsupported-field", "{path}");
    }
}
