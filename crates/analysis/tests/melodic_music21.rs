//! nPVI, melodic interval variability, Thomassen melodic accent, pitch span
//! and the enharmonic simplifier agree with music21 10.5.2 on every part of
//! 60 Bach chorales plus seeded random sequences
//! (`scripts/generate_music21_melodic_oracle.py`).

use acorde_analysis::{
    melodic_interval_variability, npvi, pitch_name, pitch_span, simplify_enharmonics,
    thomassen_melodic_accents,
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
    let mut pitch = Pitch::new(step, rest.trim_start_matches(['#', '-']).parse().unwrap());
    pitch.alter = sharps - flats;
    pitch
}

fn spelled(p: &Pitch) -> String {
    format!("{}{}", pitch_name(p), p.octave)
}

fn numbers(text: &str) -> Vec<f64> {
    text.split(',').map(|v| v.parse().unwrap()).collect()
}

fn close(got: Option<f64>, expected: &str) -> bool {
    match (got, expected) {
        (None, "-") => true,
        (Some(g), e) if e != "-" => (g - e.parse::<f64>().unwrap()).abs() < 1e-9,
        _ => false,
    }
}

#[test]
fn melodic_measures_match_music21() {
    let oracle = include_str!("fixtures/music21_melodic.tsv");
    let mut counts = [0; 3];
    let mut failures = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "D" => {
                let got = npvi(&numbers(f[1]));
                if !close(got, f[2]) {
                    failures.push(format!("nPVI {}: {got:?} != {}", f[1], f[2]));
                }
                counts[0] += 1;
            }
            "P" => {
                let ps = numbers(f[1]);
                let miv = melodic_interval_variability(&ps);
                let accents = thomassen_melodic_accents(&ps);
                let expected = numbers(f[3]);
                let accents_ok = accents.len() == expected.len()
                    && accents
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| (a - b).abs() < 1e-12);
                if !close(miv, f[2]) || !accents_ok {
                    failures.push(format!(
                        "{}: MIV {miv:?} != {}; accents {accents:?} != {}",
                        f[1], f[2], f[3]
                    ));
                }
                counts[1] += 1;
            }
            _ => {
                let pitches: Vec<Pitch> = f[1].split(' ').map(pitch).collect();
                let (low, high, _) = pitch_span(&pitches).unwrap();
                let mut got = vec![spelled(low), spelled(high)];
                for chord_rules in [false, true] {
                    got.push(
                        simplify_enharmonics(&pitches, chord_rules)
                            .map_or("!".to_string(), |best| {
                                best.iter().map(spelled).collect::<Vec<_>>().join(" ")
                            }),
                    );
                }
                if got.iter().map(String::as_str).ne(f[2..6].iter().copied()) {
                    failures.push(format!("{}: {got:?} != {:?}", f[1], &f[2..6]));
                }
                counts[2] += 1;
            }
        }
    }
    assert!(counts.iter().all(|&c| c > 1500), "{counts:?}");
    assert!(
        failures.is_empty(),
        "{} rows differ:\n{}",
        failures.len(),
        failures[..failures.len().min(25)].join("\n")
    );
}
