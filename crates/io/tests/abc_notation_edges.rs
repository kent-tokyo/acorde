//! ABC tuplet ratios, clefs, `middle=` placements, mid-tune key clefs and chord naturals
//! read as written, and clefs export so they read back the same.
#![cfg(feature = "abc")]

use acorde_core::{Clef, Score};

fn tune(body: &str) -> Score {
    acorde_io::parse_abc(&format!("X:1\nM:4/4\nL:1/8\nK:C\n{body}\n"))
        .unwrap_or_else(|error| panic!("{body}: {error}"))
}

#[test]
fn tuplets_without_a_ratio_take_the_standard_normal_count() {
    let score = tune("(2AB (4ABCD z2 | (3ABC (5ABCDE z2 |");
    let measures = &score.parts[0].staves[0].measures;
    let ratios: Vec<_> = measures
        .iter()
        .flat_map(|measure| &measure.voices[0])
        .filter_map(|note| note.tuplet.as_ref())
        .map(|tuplet| (tuplet.actual_notes, tuplet.normal_notes))
        .collect();
    let expected: Vec<_> = [(2, 3); 2]
        .into_iter()
        .chain([(4, 3); 4])
        .chain([(3, 2); 3])
        .chain([(5, 4); 5])
        .collect();
    assert_eq!(ratios, expected);
}

#[test]
fn clefs_named_in_key_fields_read_and_export_as_written() {
    for (name, clef) in [
        ("alto", Clef::Alto),
        ("tenor", Clef::Tenor),
        ("soprano", Clef::Soprano),
        ("mezzosoprano", Clef::MezzoSoprano),
        ("baritone", Clef::Baritone),
        ("clef=c4", Clef::Tenor),
        ("clef=f", Clef::Bass),
    ] {
        let abc = format!("X:1\nM:4/4\nL:1/4\nK:C {name}\nC D E F |\n");
        let score = acorde_io::parse_abc(&abc).unwrap();
        assert_eq!(score.parts[0].staves[0].clef, clef, "{name}");
        let exported = acorde_io::serialize_abc(&score).unwrap();
        let restored = acorde_io::parse_abc(&exported).unwrap();
        assert_eq!(restored.parts[0].staves[0].clef, clef, "{name}: {exported}");
    }
}

#[test]
fn a_key_field_inside_the_tune_changes_the_clef_of_that_bar() {
    let score = tune("C2 D2 E2 F2 |\nK:G clef=bass\nG,2 A,2 B,2 C2 |");
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(score.parts[0].staves[0].clef, Clef::Treble);
    assert_eq!(measures.last().unwrap().clef, Some(Clef::Bass));
    assert_eq!(measures.last().unwrap().key_sig.as_ref().unwrap().fifths, 1);
}

#[test]
fn middle_placements_need_an_explicit_clef_and_a_plain_pitch() {
    let parse = |key: &str| acorde_io::parse_abc(&format!("X:1\nL:1/4\nK:{key}\nC D E F |\n"));
    let score = parse("C clef=treble middle=d").unwrap();
    assert!(matches!(
        score.parts[0].staves[0].clef,
        Clef::AbcMiddle { .. }
    ));
    for (key, message) in [
        ("C treble middle=d", "requires an explicit clef="),
        ("C clef=treble middle=^d", "invalid ABC middle=^d"),
        ("C clef=treble middle=d,'x", "invalid ABC middle=d,'x"),
    ] {
        let error = parse(key).unwrap_err().to_string();
        assert!(error.contains(message), "{key}: {error}");
    }
    let low = parse("C clef=bass middle=D,").unwrap();
    let high = parse("C clef=bass middle=d'").unwrap();
    assert_ne!(low.parts[0].staves[0].clef, high.parts[0].staves[0].clef);
}

/// A natural in a chord holds to the bar line, like any ABC accidental.
#[test]
fn a_natural_inside_a_chord_cancels_the_key_accidental_for_the_bar() {
    let score = acorde_io::parse_abc("X:1\nL:1/4\nK:G\n[=FA] [FA] z2 | [FA] z3 |\n").unwrap();
    let measures = &score.parts[0].staves[0].measures;
    let first = |bar: usize, note: usize| measures[bar].voices[0][note].pitches[0].alter;
    assert_eq!([first(0, 0), first(0, 1), first(1, 0)], [0, 0, 1]);
}
