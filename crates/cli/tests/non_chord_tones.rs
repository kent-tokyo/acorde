use acorde_analysis::{NonChordToneKind, classify_non_chord_tones};

fn kinds(music: &str) -> Vec<NonChordToneKind> {
    let abc = format!("X:1\nM:4/4\nL:1/4\nK:C\n{music}\n");
    let score = acorde_io::parse_abc(&abc).unwrap();
    classify_non_chord_tones(&score, 0, 0)
        .into_iter()
        .map(|tone| tone.kind)
        .collect()
}

#[test]
fn each_kind_is_named_by_its_approach_and_resolution() {
    use NonChordToneKind::{
        Anticipation, Appoggiatura, Escape, Neighbor, Other, Passing, Suspension,
    };
    assert_eq!(kinds("\"C\" CDEG |]"), [Passing]);
    assert_eq!(kinds("\"C\" EFEG |]"), [Neighbor]);
    assert_eq!(kinds("\"F\" AF \"C\" FE |]"), [Suspension]);
    assert_eq!(kinds("\"C\" GA \"F\" A2 |]"), [Anticipation]);
    assert_eq!(kinds("\"C\" CAGE |]"), [Appoggiatura]);
    assert_eq!(kinds("\"C\" EFCE |]"), [Escape]);
    assert_eq!(kinds("\"C\" F4 |]"), [Other]);
}

#[test]
fn chord_tones_and_notes_without_a_chord_are_not_listed() {
    assert_eq!(kinds("\"C\" CEGc |]"), []);
    assert_eq!(kinds("CDEF |]"), []);
}
