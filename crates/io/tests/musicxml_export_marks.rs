//! MusicXML export writes navigation marks and unpositioned figured bass so that they read
//! back as the same marks.
#![cfg(feature = "musicxml")]

use acorde_core::{Duration, FiguredBassFigure, Note, Pitch, Score, Step};

fn one_bar() -> Score {
    let mut score = Score::new("marks", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    score
}

#[test]
fn every_navigation_mark_exports_as_words_or_a_symbol_that_reads_back() {
    for (navigation, written) in [
        ("Segno", "<segno/>"),
        ("Coda", "<coda/>"),
        ("Fine", "<words>Fine</words>"),
        ("DaCapo", "<words>D.C.</words>"),
        ("DaCapoAlFine", "<words>D.C. al Fine</words>"),
        ("DaCapoAlCoda", "<words>D.C. al Coda</words>"),
        ("DalSegno", "<words>D.S.</words>"),
        ("DalSegnoAlFine", "<words>D.S. al Fine</words>"),
        ("DalSegnoAlCoda", "<words>D.S. al Coda</words>"),
        ("ToCoda", "<words>To Coda</words>"),
    ] {
        let mut score = one_bar();
        score.parts[0].staves[0].measures[0].navigation = Some(navigation.into());
        let xml = acorde_io::serialize_musicxml(&score).unwrap();
        assert!(xml.contains(written), "{navigation}: {xml}");
        let reread = acorde_io::parse_musicxml(&xml).unwrap();
        assert_eq!(
            reread.parts[0].staves[0].measures[0].navigation.as_deref(),
            Some(navigation)
        );
    }
}

#[test]
fn unpositioned_figured_bass_keeps_prefix_alteration_and_suffix() {
    let figure = |number: &str, prefix: Option<&str>, alter: Option<&str>, suffix: Option<&str>| {
        serde_json::from_value::<FiguredBassFigure>(serde_json::json!({
            "number": number,
            "prefix": prefix,
            "alter": alter,
            "suffix": suffix,
            "extender": false,
        }))
        .unwrap()
    };
    let mut score = one_bar();
    score.parts[0].staves[0].measures[0].figured_bass = vec![
        figure("6", Some("sharp"), None, None),
        figure("4", None, Some("flat"), Some("slash")),
    ];
    let xml = acorde_io::serialize_musicxml(&score).unwrap();
    for element in [
        "<prefix>sharp</prefix>",
        "<figure-alter>flat</figure-alter>",
        "<suffix>slash</suffix>",
    ] {
        assert!(xml.contains(element), "{element}: {xml}");
    }
    let reread = acorde_io::parse_musicxml(&xml).unwrap();
    let figures = &reread.parts[0].staves[0].measures[0].figured_bass;
    assert_eq!(
        serde_json::to_value(figures).unwrap(),
        serde_json::to_value(&score.parts[0].staves[0].measures[0].figured_bass).unwrap()
    );
}
