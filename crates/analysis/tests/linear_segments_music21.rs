//! Passing- and neighbour-tone tests agree with music21 10.5.2's
//! `voiceLeading.ThreeNoteLinearSegment` on every run of three notes in the
//! parts of 60 Bach chorales and on seeded random runs
//! (`scripts/generate_music21_linear_segment_oracle.py`). `!` marks a test
//! on which music21 raises; Acorde answers `None` there.

use acorde_analysis::ThreeNoteLinearSegment;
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

fn flag(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "1",
        Some(false) => "0",
        None => "!",
    }
}

#[test]
fn passing_and_neighbor_tones_match_music21() {
    let oracle = include_str!("fixtures/music21_linear_segments.tsv");
    let mut rows = 0;
    let mut mismatches = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let (names, expected) = line.split_once('\t').unwrap();
        let notes: Vec<Pitch> = names.split(' ').map(pitch).collect();
        let segment =
            ThreeNoteLinearSegment::new(notes[0].clone(), notes[1].clone(), notes[2].clone());
        let actual = [
            segment.could_be_passing_tone(),
            segment.could_be_diatonic_passing_tone(),
            segment.could_be_chromatic_passing_tone(),
            segment.could_be_neighbor_tone(),
            segment.could_be_diatonic_neighbor_tone(),
            segment.could_be_chromatic_neighbor_tone(),
        ]
        .map(flag)
        .join("\t");
        rows += 1;
        if actual != expected {
            mismatches.push(format!("{names}: music21 {expected} / Acorde {actual}"));
        }
    }
    assert!(rows > 8_000, "{rows} rows");
    assert!(
        mismatches.is_empty(),
        "{} of {rows} runs differ:\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
