//! Key-profile correlations agree with music21 10.5.2's
//! `KeyWeightKeyAnalysis._getDifference` for every profile, mode and tonic.
//! Score-level agreement is checked by `scripts/compare_music21_key_profiles.py`.

use acorde_analysis::{KeyMode, KeyProfile, correlate_key_profile};

#[test]
fn correlations_match_music21() {
    let oracle = include_str!("fixtures/music21_key_correlations.tsv");
    let mut checked = 0;
    for line in oracle.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('\t').collect();
        let profile = match fields[0] {
            "krumhansl-kessler" => KeyProfile::KrumhanslKessler,
            "aarden-essen" => KeyProfile::AardenEssen,
            "simple-weights" => KeyProfile::SimpleWeights,
            "bellman-budge" => KeyProfile::BellmanBudge,
            "temperley-kostka-payne" => KeyProfile::TemperleyKostkaPayne,
            other => panic!("unknown profile {other}"),
        };
        let values: Vec<f64> = fields[1].split(',').map(|v| v.parse().unwrap()).collect();
        let distribution: [f64; 12] = values.try_into().unwrap();
        let mode = if fields[2] == "minor" {
            KeyMode::Minor
        } else {
            KeyMode::Major
        };
        let keys = correlate_key_profile(&distribution, profile);
        for (tonic, expected) in fields[3].split(',').enumerate() {
            let expected: f64 = expected.parse().unwrap();
            let got = keys
                .iter()
                .find(|k| usize::from(k.tonic) == tonic && k.mode == mode)
                .unwrap()
                .correlation;
            assert!((got - expected).abs() < 1e-12, "{line}: tonic {tonic}");
            checked += 1;
        }
    }
    assert_eq!(checked, 5 * 4 * 2 * 12);
}
