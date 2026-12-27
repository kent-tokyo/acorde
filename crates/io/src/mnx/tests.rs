use super::*;

const HELLO: &str = r#"{
  "mnx": {"version": 1},
  "global": {"measures": [{"time": {"count": 4, "unit": 4}, "key": {"fifths": 1}}]},
  "parts": [{"measures": [{
    "clefs": [{"clef": {"sign": "G", "staffPosition": -2}}],
    "sequences": [{"content": [
      {"type": "tuplet", "inner": {"multiple": 3, "duration": {"base": "eighth"}},
       "outer": {"multiple": 2, "duration": {"base": "eighth"}},
       "content": [
         {"id": "a", "duration": {"base": "eighth"}, "slurs": [{"target": "c"}],
          "notes": [{"pitch": {"step": "C", "octave": 4}}]},
         {"duration": {"base": "eighth"}, "notes": [{"pitch": {"step": "D", "octave": 4}}]},
         {"id": "c", "duration": {"base": "eighth"},
          "notes": [{"pitch": {"step": "E", "octave": 4}, "ties": [{"target": "n4"}]}]}
       ]},
      {"duration": {"base": "quarter"}, "notes": [{"id": "n4", "pitch": {"step": "E", "octave": 4}}]},
      {"duration": {"base": "half"}, "rest": {}}
    ]}]
  }]}]
}"#;

#[test]
fn reads_tuplets_slurs_and_ties() {
    let score = parse_mnx(HELLO).expect("parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes.len(), 5);
    assert_eq!(notes[0].tuplet.as_ref().map(|t| t.actual_notes), Some(3));
    assert!(notes[0].slur_start && notes[2].slur_end);
    assert!(notes[2].tie_start && notes[3].tie_end);
    assert_eq!(score.settings.key_signature.fifths, 1);
}

#[test]
fn what_it_writes_reads_back_the_same() {
    let first = parse_mnx(HELLO).expect("parses");
    let written = serialize_mnx(&first).expect("writes");
    let second = parse_mnx(&written).expect("reads back");
    assert_eq!(serialize_mnx(&second).expect("writes again"), written);
}

#[test]
fn a_transposing_part_keeps_written_pitches() {
    let mut score = parse_mnx(HELLO).expect("parses");
    score.parts[0].staves[0].transpose_semitones = -2;
    let written = serialize_mnx(&score).expect("writes");
    let value: serde_json::Value = serde_json::from_str(&written).expect("json");
    assert_eq!(
        value["parts"][0]["transposition"]["interval"]["halfSteps"],
        2
    );
    // MNX holds the sounding pitch: a written C sounds B flat.
    let first = &value["parts"][0]["measures"][0]["sequences"][0]["content"][0]["content"][0];
    assert_eq!(first["notes"][0]["pitch"]["step"], "B");
    let back = parse_mnx(&written).expect("reads back");
    let staff = &back.parts[0].staves[0];
    assert_eq!(staff.transpose_semitones, -2);
    assert_eq!(
        staff.measures[0].voices[0][0].pitches,
        score.parts[0].staves[0].measures[0].voices[0][0].pitches
    );
}

#[test]
fn rejects_documents_that_are_not_mnx() {
    for input in ["", "[]", "{}", r#"{"mnx": {"version": 1}, "parts": []}"#] {
        assert!(parse_mnx(input).is_err(), "{input}");
    }
}
