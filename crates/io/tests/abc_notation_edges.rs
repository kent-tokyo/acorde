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

fn parse(text: &str) -> Score {
    acorde_io::parse_abc(text).unwrap_or_else(|error| panic!("{text}: {error}"))
}

#[test]
fn spelled_out_key_modes_and_flat_minor_keys_read_their_signature() {
    for (key, fifths, mode) in [
        ("A minor", 0, "minor"),
        ("Amin", 0, "minor"),
        ("Em", 1, "minor"),
        ("Bbm", -5, "minor"),
        ("Eb major", -3, "major"),
        ("Gbmaj", -6, "major"),
        ("Cb", -7, "major"),
        ("C#", 7, "major"),
    ] {
        let score = parse(&format!("X:1\nM:4/4\nL:1/4\nK:{key}\nCDEF|\n"));
        let signature = &score.settings.key_signature;
        assert_eq!(
            (signature.fifths, signature.mode.as_str()),
            (fifths, mode),
            "K:{key}"
        );
    }
}

#[test]
fn body_meter_lines_and_inline_unit_lengths_apply_from_where_they_appear() {
    let score = parse("X:1\nM:4/4\nL:1/4\nK:C\nCDEF|\nM:3/4\nCDE|[L:1/8]CDEFGA|\n");
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(measures.len(), 3);
    assert!(
        measures[0]
            .time_sig
            .as_ref()
            .is_none_or(|meter| (meter.numerator, meter.denominator) == (4, 4))
    );
    let meter = measures[1].time_sig.as_ref().expect("body M: starts bar 2");
    assert_eq!((meter.numerator, meter.denominator), (3, 4));
    // After [L:1/8] six letters fill the 3/4 bar as eighths.
    let third: Vec<_> = measures[2].voices[0].iter().map(|n| n.beats()).collect();
    assert_eq!(third, [0.5; 6]);
}

#[test]
fn voice_names_and_short_names_label_their_parts() {
    let score = parse(
        "X:1\nM:4/4\nL:1/4\nV:1 name=\"Melody\" snm=\"Mel.\"\nV:2 nm=\"Bass\" subname=\"B.\" clef=bass\nK:C\n[V:1] CDEF|\n[V:2] C,D,E,F,|\n",
    );
    let labels: Vec<_> = score
        .parts
        .iter()
        .map(|part| (part.name.as_str(), part.short_name.as_str()))
        .collect();
    assert_eq!(labels, [("Melody", "Mel."), ("Bass", "B.")]);
    assert_eq!(score.parts[1].staves[0].clef, Clef::Bass);
}

#[test]
fn more_than_thirty_two_voices_are_refused() {
    let voices: String = (1..=33).map(|n| format!("V:{n}\nC4|\n")).collect();
    let error = acorde_io::parse_abc(&format!("X:1\nM:4/4\nL:1/4\nK:C\n{voices}"))
        .expect_err("33 voices exceed the limit");
    assert!(error.to_string().contains("too many ABC voices"), "{error}");
}

#[test]
fn chord_members_take_octave_marks_and_a_short_final_bar_keeps_its_length() {
    let score = parse("X:1\nM:4/4\nL:1/4\nK:C\n[c'e'g''] [C,,G,]|C|\n");
    let measures = &score.parts[0].staves[0].measures;
    let midi: Vec<Vec<i16>> = measures[0].voices[0]
        .iter()
        .filter(|n| !n.is_rest)
        .map(|n| n.pitches.iter().map(|p| p.to_midi()).collect())
        .collect();
    assert_eq!(midi, [vec![84, 88, 103], vec![36, 55]]);
    // The one-note final bar is a written short bar, not padded with rests.
    let last = &measures[1];
    assert_eq!(last.voices[0].len(), 1);
    assert_eq!(
        last.actual_length.and_then(|length| length.beats()),
        Some(1.0)
    );
}

#[test]
fn an_ending_abc_cannot_close_where_written_is_reported_and_one_it_can_is_not() {
    let volta = |kind: &str| {
        serde_json::from_value::<acorde_core::VoltaBracket>(
            serde_json::json!({"number": 1, "kind": kind}),
        )
        .unwrap()
    };
    let volta_reports = |edit: &dyn Fn(&mut Score)| {
        let mut score = tune("C8|D8|E8|F8|");
        edit(&mut score);
        acorde_io::serialize_abc_with_report(&score)
            .unwrap()
            .diagnostics
            .into_iter()
            .filter_map(|d| d.source_location)
            .filter(|path| path.ends_with("/volta"))
            .collect::<Vec<_>>()
    };
    // A one-bar ending in bar 2 closed by a plain barline: ABC would run it on.
    assert_eq!(
        volta_reports(&|score| {
            score.parts[0].staves[0].measures[1].volta = Some(volta("begin_end"))
        }),
        ["/score/part/1/staff/1/measure/2/volta"]
    );
    // The same ending closed by a repeat barline reads back as written.
    assert!(
        volta_reports(&|score| {
            let bar = &mut score.parts[0].staves[0].measures[1];
            bar.volta = Some(volta("begin_end"));
            bar.barline_right = acorde_core::Barline::RepeatEnd;
        })
        .is_empty()
    );
}
