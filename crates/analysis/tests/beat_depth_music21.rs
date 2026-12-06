//! Metrical beat depth agrees with music21 10.5.2 (`labelBeatDepth`'s
//! `subdivideNestedHierarchy(depth=3)` and `getBeatDepth`) for every n/d
//! time signature with n up to 18 and d up to 32, at every multiple of 1/24
//! and 1/20 quarter in the bar (`scripts/generate_music21_beat_depth_oracle.py`).

use acorde_analysis::beat_depth;

#[test]
fn beat_depths_match_music21() {
    let oracle = include_str!("fixtures/music21_beat_depth.tsv");
    let mut rows = 0;
    let mut mismatches = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let (numerator, denominator) = fields[0].split_once('/').unwrap();
        let offset = match fields[1].split_once('/') {
            Some((a, b)) => a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap(),
            None => fields[1].parse().unwrap(),
        };
        let actual = beat_depth(
            numerator.parse().unwrap(),
            denominator.parse().unwrap(),
            offset,
        )
        .map_or("!".to_string(), |d| d.to_string());
        rows += 1;
        if actual != fields[2] {
            mismatches.push(format!("{line}: Acorde {actual}"));
        }
    }
    assert!(rows > 50_000, "{rows} rows");
    assert!(
        mismatches.is_empty(),
        "{} of {rows} offsets differ:\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
