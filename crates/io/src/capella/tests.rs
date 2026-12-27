use super::*;
use acorde_core::Barline;
use std::io::Write;

fn capx(objects: &str) -> Vec<u8> {
    let xml = format!(
        r#"<?xml version="1.0" encoding="ISO-8859-1"?>
<score xmlns="http://www.capella.de/CapXML/1.0">
<layout><staves><staffLayout description="Flute"><sound instr="73"/></staffLayout></staves></layout>
<systems><system><staves><staff layout="Flute" defaultTime="3/4"><voices><voice>
<noteObjects>{objects}</noteObjects></voice></voices></staff></staves></system></systems></score>"#
    );
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("score.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(xml.as_bytes()).unwrap();
    writer.finish().unwrap().into_inner()
}

fn chord(base: &str, pitch: &str, extra: &str) -> String {
    format!(
        r#"<chord><duration base="{base}">{extra}</duration><heads><head pitch="{pitch}"/></heads></chord>"#
    )
}

#[test]
fn notes_are_split_into_bars_by_meter_and_bar_lines() {
    let objects = [
        r#"<clefSign clef="G2-"/><keySign fifths="-1"/>"#.to_string(),
        chord("1/4", "C5", ""),
        r#"<barline type="single"/>"#.to_string(),
        chord("1/2", "D5", ""),
        chord("1/4", "E5", ""),
        r#"<barline type="repEnd"/>"#.to_string(),
        chord("1/8", "F5", r#"<tuplet count="3"/>"#),
        chord("1/8", "G5", r#"<tuplet count="3"/>"#),
        chord("1/8", "A5", r#"<tuplet count="3"/>"#),
        r#"<rest><duration base="1/2"/></rest>"#.to_string(),
    ]
    .concat();
    let score = parse_capx(&capx(&objects)).unwrap();
    let part = &score.parts[0];
    assert_eq!((part.name.as_str(), part.midi_program), ("Flute", 73));
    let measures = &part.staves[0].measures;
    assert_eq!(part.staves[0].clef, Clef::Treble8vb);
    assert_eq!(measures.len(), 3);
    assert!(measures[0].actual_length.is_some(), "pickup");
    assert_eq!(measures[1].barline_right, Barline::RepeatEnd);
    assert_eq!(measures[0].voices[0][0].pitches[0].octave, 4);
    let triplet = &measures[2].voices[0];
    assert_eq!(triplet.len(), 4);
    assert_eq!(triplet[0].tuplet_boundary, Some(TupletBoundary::Start));
    assert_eq!(triplet[2].tuplet_boundary, Some(TupletBoundary::Stop));
    assert!(measures[2].actual_length.is_none());
}

#[test]
fn rejects_what_is_not_a_capella_file() {
    assert!(parse_capx(b"not a zip").is_err());
    assert!(matches!(parse_capx(&capx("")), Err(Error::Empty)));
}
