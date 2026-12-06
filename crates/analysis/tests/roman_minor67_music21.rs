//! Minor-key sixth and seventh degrees of Roman numerals agree with music21
//! 10.5.2's `RomanNumeral(figure, key, sixthMinor=…, seventhMinor=…)` under
//! every `Minor67Default` (`scripts/generate_music21_minor67_oracle.py`).
//! The 16 rows whose pitches music21 spells with quadruple sharps are
//! refused by Acorde.

use acorde_analysis::{Minor67Default, SpelledKey, pitch_name, roman_numeral_chord_with};

fn rule(text: &str) -> Minor67Default {
    match text {
        "quality" => Minor67Default::Quality,
        "cautionary" => Minor67Default::Cautionary,
        "flat" => Minor67Default::Flat,
        "sharp" => Minor67Default::Sharp,
        other => panic!("unknown setting {other}"),
    }
}

#[test]
fn minor_sixth_and_seventh_settings_match_music21() {
    let oracle = include_str!("fixtures/music21_minor67.tsv");
    let mut rows = 0;
    let mut mismatches = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with("# music21")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let key = SpelledKey::parse(fields[1]).expect("oracle key");
        let expected = if fields[4].starts_with('!') {
            "!".to_string()
        } else {
            fields[4].to_string()
        };
        let actual =
            match roman_numeral_chord_with(fields[0], &key, rule(fields[2]), rule(fields[3])) {
                Err(_) => "!".to_string(),
                Ok(rn) => rn
                    .pitches
                    .iter()
                    .map(|p| format!("{}{}", pitch_name(p), p.octave))
                    .collect::<Vec<_>>()
                    .join(" "),
            };
        rows += 1;
        // Acorde, like its other Roman numeral readings, refuses pitches
        // beyond triple sharps or flats; music21 still spells them.
        let beyond_triple = expected.contains("####") || expected.contains("----");
        if actual != expected && !(beyond_triple && actual == "!") {
            mismatches.push(format!("{line}: Acorde {actual}"));
        }
    }
    assert!(rows > 20_000, "{rows} rows");
    assert!(
        mismatches.is_empty(),
        "{} of {rows} rows differ:\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
