//! Humdrum `**kern` and compressed MusicXML export, read back by acorde.
#![cfg(all(feature = "humdrum", feature = "musicxml", feature = "lilypond"))]

use acorde_core::Score;
use acorde_io::{
    parse_kern, parse_musicxml, parse_mxl, serialize_kern, serialize_lilypond, serialize_mxl,
    serialize_mxl_with_report,
};

const FIXTURES: [&str; 3] = [
    include_str!("../../../tests/fixtures/simple.musicxml"),
    include_str!("../../../tests/fixtures/multivoice.musicxml"),
    include_str!("../../../tests/fixtures/multipart.musicxml"),
];

/// Pitches and lengths of every sounding note, part by part.
fn notes(score: &Score) -> Vec<Vec<(i16, u32)>> {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| {
            staff
                .measures
                .iter()
                .flat_map(|measure| measure.voices.iter().flatten())
                .filter(|note| !note.is_rest)
                .flat_map(|note| {
                    let ticks = note.duration.to_ticks(note.dot_count);
                    note.pitches.iter().map(move |p| (p.to_midi(), ticks))
                })
                .collect()
        })
        .collect()
}

#[test]
fn kern_keeps_pitches_and_durations() {
    for xml in FIXTURES {
        let score = parse_musicxml(xml).expect("fixture parses");
        let kern = serialize_kern(&score).expect("writes");
        let back = parse_kern(&kern).unwrap_or_else(|e| panic!("reads back: {e}\n{kern}"));
        assert_eq!(notes(&back), notes(&score), "{kern}");
    }
}

#[test]
fn mxl_round_trips_and_is_deterministic() {
    for xml in FIXTURES {
        let score = parse_musicxml(xml).expect("fixture parses");
        let data = serialize_mxl(&score).expect("writes");
        assert_eq!(data, serialize_mxl(&score).expect("writes again"));
        let back = parse_mxl(&data).expect("reads back");
        assert_eq!(notes(&back), notes(&score));
        let report = serialize_mxl_with_report(&score).expect("report");
        assert_eq!(report.format, "mxl");
    }
}

#[test]
fn every_fixture_writes_lilypond_with_balanced_braces() {
    for xml in FIXTURES {
        let score = parse_musicxml(xml).expect("fixture parses");
        let text = serialize_lilypond(&score).expect("writes");
        assert_eq!(text.matches('{').count(), text.matches('}').count());
        assert_eq!(text.matches("<<").count(), text.matches(">>").count());
    }
}
