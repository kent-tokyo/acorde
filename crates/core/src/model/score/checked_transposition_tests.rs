use super::*;

fn one_note() -> Score {
    let mut score = Score::new("Transpose", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    score
}

/// Transposition that would need an instrument-aware rewrite is refused, not approximated.
#[test]
fn transposition_refuses_what_it_cannot_rewrite() {
    type Edit = fn(&mut Score);
    let cases: [(Edit, &str); 4] = [
        (
            |score| {
                score.parts[0].staves[0].tablature = Some(TablatureConfig {
                    lines: 6,
                    tuning_midi: vec![64, 59, 55, 50, 45, 40],
                    capo: 0,
                });
            },
            "tablature/pedal remapping",
        ),
        (
            |score| {
                score.parts[0].staves[0].measures[0].voices[0][0].tab_position =
                    Some(TabPosition { string: 2, fret: 1 });
            },
            "fret remapping",
        ),
        (
            |score| {
                score.parts[0].staves[0].measures[0].voices[0][0].chord_symbol = Some(
                    serde_json::from_value(
                        serde_json::json!({"root": "H", "kind": "major", "bass": null}),
                    )
                    .unwrap(),
                );
            },
            "chord root or slash bass",
        ),
        (
            |score| {
                score.parts[0].staves[0].measures[0].voices[0][0].pitches[0] =
                    Pitch::new(Step::G, 9);
            },
            "MIDI range",
        ),
    ];
    for (edit, reason) in cases {
        let mut score = one_note();
        edit(&mut score);
        let error = transpose_checked(&score, 2).expect_err(reason);
        assert!(error.to_string().contains(reason), "{reason}: {error}");
        assert!(transpose_checked(&score, 0).is_ok(), "{reason}: unison");
    }
}

#[test]
fn regional_transposition_refuses_an_empty_or_partial_concert_range() {
    let score = one_note();
    for (start, end, target, reason) in [
        (
            1,
            1,
            RegionalTranspositionTarget::Written,
            "invalid measure range",
        ),
        (
            0,
            3,
            RegionalTranspositionTarget::Written,
            "invalid measure range",
        ),
        (1, 2, RegionalTranspositionTarget::Concert, "concert"),
    ] {
        let error =
            transpose_staff_region_checked(&score, 0, 0, start, end, 2, target).expect_err(reason);
        assert!(
            error.to_string().to_lowercase().contains(reason),
            "{reason}: {error}"
        );
    }
    assert!(matches!(
        transpose_staff_region_checked(&score, 3, 0, 0, 1, 2, RegionalTranspositionTarget::Written),
        Err(Error::PartNotFound(3))
    ));
}
