//! Exhaustive agreement with music21 10.5.2 on all 4,095 non-empty
//! pitch-class sets. Regenerate the oracle with
//! `scripts/generate_music21_set_class_oracle.py`.

use acorde_analysis::PitchClassSet;

fn list(values: &[u8]) -> String {
    values
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn every_pitch_class_set_matches_music21() {
    let oracle = include_str!("fixtures/music21_set_classes.tsv");
    let mut rows = 0;
    for line in oracle.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('\t').collect();
        let set = PitchClassSet::from_mask(fields[0].parse().unwrap());
        let class = set.set_class().unwrap();
        let vector: String = set.interval_vector().iter().map(u8::to_string).collect();
        let got = [
            list(&set.normal_order()),
            list(&set.prime_form()),
            class.forte_name(),
            vector,
            u8::from(class.z_related).to_string(),
        ];
        assert_eq!(&got[..], &fields[1..6], "mask {}", fields[0]);
        rows += 1;
    }
    assert_eq!(rows, 4095);
}
