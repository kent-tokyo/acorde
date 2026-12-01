//! Roman numerals of arbitrary spelled chords, their harmonic functions and
//! the key-dependent voice-leading opening and closing tests agree with
//! music21 10.5.2 (`scripts/generate_music21_roman_oracle.py`).

use acorde_analysis::{
    RomanNumeralLabel, SpelledChord, SpelledKey, SpelledQuartet, pitch_name,
    roman_numeral_from_chord,
};
use acorde_core::{Pitch, Step};

fn pitch(text: &str) -> Pitch {
    let mut chars = text.chars();
    let step = match chars.next().unwrap() {
        'C' => Step::C,
        'D' => Step::D,
        'E' => Step::E,
        'F' => Step::F,
        'G' => Step::G,
        'A' => Step::A,
        'B' => Step::B,
        other => panic!("step {other}"),
    };
    let rest: String = chars.collect();
    let sharps = rest.chars().filter(|c| *c == '#').count() as i8;
    let flats = rest.chars().filter(|c| *c == '-').count() as i8;
    let octave = rest.trim_start_matches(['#', '-']);
    let mut pitch = Pitch::new(
        step,
        if octave.is_empty() {
            4
        } else {
            octave.parse().unwrap()
        },
    );
    pitch.alter = sharps - flats;
    pitch
}

fn key(text: &str) -> Option<SpelledKey> {
    let (tonic, mode) = text.split_once(' ')?;
    Some(SpelledKey {
        tonic: pitch(tonic),
        minor: mode == "minor",
    })
}

fn describe(label: Option<RomanNumeralLabel>) -> Vec<String> {
    let Some(rn) = label else {
        return vec!["none".to_string()];
    };
    let label =
        |f: Option<acorde_analysis::HarmonicFunction>| f.map_or("-", |f| f.label()).to_string();
    vec![
        rn.figure.clone(),
        rn.roman_numeral.clone(),
        rn.scale_degree.to_string(),
        format!(
            "{} {}",
            pitch_name(&rn.key.tonic),
            if rn.key.minor { "minor" } else { "major" }
        ),
        rn.functionality_score().to_string(),
        label(rn.harmonic_function(false)),
        label(rn.harmonic_function(true)),
    ]
}

#[test]
fn roman_numerals_match_music21() {
    let oracle = include_str!("fixtures/music21_roman.tsv");
    let (mut chords, mut quartets, mut music21_errors) = (0, 0, 0);
    let mut failures = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] == "Q" {
            let p: Vec<Pitch> = f[1].split(' ').map(pitch).collect();
            let q = SpelledQuartet::new(p[0].clone(), p[1].clone(), p[2].clone(), p[3].clone())
                .with_key(key(f[2]).unwrap());
            let flag = |b: Option<bool>| if b.unwrap() { "1" } else { "0" };
            let got = [flag(q.opens_incorrectly()), flag(q.closes_incorrectly())];
            if got[..] != f[3..5] {
                failures.push(format!("Q {} [{}]: {got:?} != {:?}", f[1], f[2], &f[3..5]));
            }
            quartets += 1;
            continue;
        }
        chords += 1;
        if f[3].starts_with('!') {
            // music21 raises on triple accidentals and intervals beyond
            // quadruply augmented; there is no answer to compare.
            music21_errors += 1;
            continue;
        }
        let chord = SpelledChord::new(f[1].split(' ').map(pitch).collect());
        let k = key(f[2]);
        for (secondary, expected) in [(false, &f[3..10]), (true, &f[10..17])] {
            let got = describe(roman_numeral_from_chord(&chord, k.as_ref(), secondary));
            if got.iter().map(String::as_str).ne(expected.iter().copied()) {
                failures.push(format!(
                    "{} [{}] secondary={secondary}: {got:?}\n   expected {expected:?}",
                    f[1], f[2]
                ));
            }
        }
    }
    assert!(
        chords > 8000 && quartets > 6000,
        "{chords} chords, {quartets} quartets"
    );
    assert_eq!(music21_errors, 141);
    assert!(
        failures.is_empty(),
        "{} rows differ:\n{}",
        failures.len(),
        failures[..failures.len().min(30)].join("\n")
    );
}
