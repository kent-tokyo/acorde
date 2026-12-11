//! DCML harmony tables read as music21 10.5.2's
//! `TsvHandler(path, dcml_version=2)` reads them
//! (`scripts/generate_music21_dcml_tsv_oracle.py`): a table of generated
//! labels (keys, numerals, forms, figured bass, added and replaced tones,
//! relative roots) gives music21's beat, figure, key and pitches, no chord,
//! or a refusal where music21 raises.

use acorde_analysis::{DcmlReading, read_dcml_harmonies};

#[test]
fn dcml_labels_read_as_music21_reads_them() {
    let table = include_str!("fixtures/music21_dcml_harmonies.tsv");
    let rows = read_dcml_harmonies(table).expect("DCML table");
    let expected: Vec<Vec<&str>> = table
        .lines()
        .skip(1)
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(rows.len(), expected.len());
    assert!(rows.len() > 10_000);
    let mut mismatches = Vec::new();
    for (row, fields) in rows.iter().zip(&expected) {
        let n = fields.len();
        let (beat, figure, key, pitches) =
            (fields[n - 4], fields[n - 3], fields[n - 2], fields[n - 1]);
        let volta = (!fields[4].is_empty()).then(|| fields[4].parse::<u32>().unwrap());
        let actual = match (&row.reading, row.music21_names()) {
            (DcmlReading::NoChord, _) => ("@none".to_string(), String::new(), String::new()),
            (_, Some((figure, key, pitches))) => (figure, key, pitches.join(" ")),
            _ => ("!".to_string(), String::new(), String::new()),
        };
        let same = row.measure_number.to_string() == fields[1]
            && row.volta == volta
            && (row.beat - beat.parse::<f64>().unwrap()).abs() < 1e-9
            && actual == (figure.to_string(), key.to_string(), pitches.to_string());
        if !same {
            mismatches.push(format!("{fields:?}: {actual:?} beat {}", row.beat));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} of {} rows differ from music21:\n{}",
        mismatches.len(),
        rows.len(),
        mismatches[..mismatches.len().min(20)].join("\n")
    );
}
