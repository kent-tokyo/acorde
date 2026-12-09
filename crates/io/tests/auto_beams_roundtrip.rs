//! Beams written by `Score::apply_auto_beams` are ordinary authored beams: plain MusicXML
//! export writes them, and they survive a round trip unchanged (#648).
#![cfg(feature = "musicxml")]

use acorde_core::{BeamState, Duration, Note, Pitch, Score, Step};
use acorde_io::{parse_musicxml, serialize_musicxml, serialize_musicxml_with_auto_beams};

fn beams(score: &Score) -> Vec<BeamState> {
    score.parts[0].staves[0].measures[0].voices[0]
        .iter()
        .map(|note| note.beam)
        .collect()
}

#[test]
fn applied_beams_export_and_round_trip() {
    let mut score = Score::new("composed", 120, 3, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = (0..6)
        .map(|_| Note::new(Pitch::new(Step::A, 4), Duration::Eighth))
        .collect();
    // Interchange export of the unmarked score keeps it unmarked.
    assert!(!serialize_musicxml(&score).unwrap().contains("<beam "));
    let display = serialize_musicxml_with_auto_beams(&score).unwrap();

    assert_eq!(score.apply_auto_beams(), 3);
    let xml = serialize_musicxml(&score).unwrap();
    assert_eq!(xml.matches("<beam number=\"1\">begin</beam>").count(), 3);
    // The display export of the unmarked score and the plain export of the applied score
    // agree on every beam element.
    let beam_lines = |xml: &str| {
        xml.lines()
            .filter(|line| line.contains("<beam "))
            .map(str::trim)
            .map(String::from)
            .collect::<Vec<_>>()
    };
    assert_eq!(beam_lines(&xml), beam_lines(&display));

    let reparsed = parse_musicxml(&xml).unwrap();
    assert_eq!(beams(&reparsed), beams(&score));
}
