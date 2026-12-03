//! Roman numeral figures realized in a key agree with music21 10.5.2's
//! `RomanNumeral(figure, key)` (`scripts/generate_music21_roman_figure_oracle.py`):
//! pitches with octaves, root, scale degree, numeral and secondary key, and
//! Acorde refuses exactly the figures music21 cannot read.

use acorde_analysis::{SpelledKey, pitch_name, roman_numeral_chord};

#[test]
fn roman_numeral_figures_match_music21() {
    let oracle = include_str!("fixtures/music21_roman_figures.tsv");
    let mut rows = 0;
    let mut mismatches = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with("# music21")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let (figure, key_text) = (fields[0], fields[1]);
        let key = SpelledKey::parse(key_text).expect("oracle key");
        let expected: Vec<String> = if fields[2].starts_with('!') {
            vec!["!".to_string()]
        } else {
            fields[2..].iter().map(|s| s.to_string()).collect()
        };
        let name = |p: &acorde_core::Pitch| format!("{}{}", pitch_name(p), p.octave);
        let actual: Vec<String> = match roman_numeral_chord(figure, &key) {
            Err(_) => vec!["!".to_string()],
            Ok(rn) => vec![
                rn.pitches.iter().map(name).collect::<Vec<_>>().join(" "),
                name(&rn.root),
                rn.scale_degree.to_string(),
                rn.roman_numeral.clone(),
                rn.secondary_key.map_or("-".to_string(), |k| {
                    let n = k.name();
                    // music21 prints the tonic name in its own case.
                    let (tonic, mode) = n.split_once(' ').unwrap();
                    let mut chars = tonic.chars();
                    let first = chars.next().unwrap().to_ascii_uppercase();
                    format!("{first}{} {mode}", chars.as_str())
                }),
            ],
        };
        rows += 1;
        if actual != expected {
            mismatches.push(format!(
                "{figure} in {key_text}: music21 {expected:?}, Acorde {actual:?}"
            ));
        }
    }
    assert!(rows > 15_000, "{rows} rows");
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
