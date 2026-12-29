//! CapXML import: signs, barlines, endings, slurs, tuplets, lyrics and loss reports.
#![cfg(feature = "capella")]

use acorde_core::{Articulation, Barline, Clef, TimeSymbol, TupletBoundary};
use acorde_io::{ImportReport, parse_capx_with_report};
use std::io::{Cursor, Write};

fn archive(entry: &str, bytes: &[u8]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file(entry, zip::write::SimpleFileOptions::default())
        .expect("entry");
    writer.write_all(bytes).expect("write");
    writer.finish().expect("zip").into_inner()
}

fn read(layout: &str, systems: &str) -> ImportReport {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><score><layout><staves>{layout}</staves></layout>
<systems>{systems}</systems></score>"#
    );
    parse_capx_with_report(&archive("score.xml", xml.as_bytes())).expect("parses")
}

fn system(staff: &str, objects: &str) -> String {
    format!(
        r#"<system><staves><staff layout="{staff}"><voices><voice><noteObjects>{objects}</noteObjects></voice></voices></staff></staves></system>"#
    )
}

fn chord(base: &str, pitch: &str, inner: &str) -> String {
    format!(
        r#"<chord><duration base="{base}"/><heads><head pitch="{pitch}"/></heads>{inner}</chord>"#
    )
}

#[test]
fn reads_every_sign_and_mark() {
    let objects = [
        r#"<clefSign clef="treble"/><keySign fifths="2"/><timeSign time="C"/>"#.to_string(),
        r#"<barline type="repBegin"/>"#.to_string(),
        chord(
            "1/4",
            "C5",
            r#"<articulation type="staccato"/><stem dir="up"/>
<drawObjects><drawObj><slur/><basic noteRange="1"/></drawObj></drawObjects>
<lyric><verse i="0" hyphen="true">Hal</verse><verse i="1">oh</verse></lyric>"#,
        ),
        chord(
            "1/4",
            "D5",
            r#"<articulation type="tenuto"/><lyric><verse i="0" extender="true">lo</verse></lyric>"#,
        ),
        chord("1/4", "E5", r#"<articulation type="accent"/>"#),
        r#"<chord><duration base="1/4" dots="1"/><heads>
<head pitch="C5"><alter step="1"/><tie begin="true"/></head><head pitch="E5"/></heads></chord>"#
            .to_string(),
        r#"<barline type="double"><drawObjects><drawObj><volta firstNumber="1" lastNumber="2"/></drawObj></drawObjects></barline>"#.to_string(),
        r#"<chord><duration base="1/8" noDuration="true"/><heads><head pitch="F5"/></heads></chord>"#
            .to_string(),
        chord("1/2", "F5", ""),
        r#"<barline type="dashed"/>"#.to_string(),
        chord("1/1", "G5", ""),
        r#"<barline type="repEndBegin"/>"#.to_string(),
        chord("2/1", "A5", ""),
        r#"<barline type="end"/>"#.to_string(),
    ]
    .concat();
    let layout = r#"<staffLayout description="v"><instrument name="Violin" abbrev="Vl."/><sound instr="40"/></staffLayout>"#;
    let report = read(layout, &system("v", &objects));
    let part = &report.score.parts[0];
    assert_eq!(part.name, "Violin");
    assert_eq!(part.short_name, "Vl.");
    assert_eq!(part.midi_program, 40);
    let measures = &part.staves[0].measures;
    assert_eq!(measures[0].time_symbol, Some(TimeSymbol::Common));
    assert!(
        measures
            .iter()
            .any(|m| m.barline_left == Barline::RepeatStart)
    );
    let bars: Vec<_> = measures.iter().map(|m| m.barline_right.clone()).collect();
    for wanted in [Barline::Double, Barline::Dashed, Barline::Final] {
        assert!(bars.contains(&wanted), "{wanted:?} in {bars:?}");
    }
    assert!(measures.iter().any(|m| m.volta.is_some()));
    let notes: Vec<_> = measures.iter().flat_map(|m| &m.voices[0]).collect();
    assert!(notes[0].slur_start);
    assert_eq!(notes[0].stem_up, Some(true));
    assert!(notes[0].articulations.contains(&Articulation::Staccato));
    assert!(notes[1].slur_end);
    assert_eq!(
        notes[0].lyric.as_ref().map(|l| l.syllabic.as_str()),
        Some("begin")
    );
    assert_eq!(
        notes[1].lyric.as_ref().map(|l| l.syllabic.as_str()),
        Some("end")
    );
    assert!(notes[1].lyric.as_ref().is_some_and(|l| l.extend));
    assert_eq!(notes[0].additional_lyrics.len(), 1);
    assert!(notes[2].articulations.contains(&Articulation::Accent));
    assert_eq!(notes[3].pitch_tie_starts, [true, false]);
    assert!(notes.iter().any(|n| n.is_grace));
}

#[test]
fn reads_clef_names_meters_and_systems() {
    let clefs = [
        ("treble", Clef::Treble),
        ("bass", Clef::Bass),
        ("alto", Clef::Alto),
        ("tenor", Clef::Tenor),
        ("p3", Clef::Percussion),
        ("G2+", Clef::Treble8va),
        ("F4-", Clef::Bass8vb),
    ];
    for (name, clef) in clefs {
        let objects = format!(r#"<clefSign clef="{name}"/>{}"#, chord("1/1", "C5", ""));
        let report = read("", &system("x", &objects));
        assert_eq!(report.score.parts[0].staves[0].clef, clef, "{name}");
    }
    let first = format!(r#"<timeSign time="allaBreve"/>{}"#, chord("1/1", "C5", ""));
    let second = format!(r#"<timeSign time="3/4"/>{}"#, chord("1/2", "D5", ""));
    let report = read(
        "",
        &(system("x", &first) + &system("x", &second) + "<system/>"),
    );
    let measures = &report.score.parts[0].staves[0].measures;
    assert_eq!(measures[0].time_symbol, Some(TimeSymbol::Cut));
    assert!(measures.len() >= 2);
}

#[test]
fn groups_tuplets_of_several_shapes() {
    let tuplet = |attrs: &str| {
        format!(
            r#"<chord><duration base="1/8"><tuplet {attrs}/></duration><heads><head pitch="C5"/></heads></chord>"#
        )
    };
    let objects = [
        tuplet(r#"count="5""#),
        tuplet(r#"count="5""#),
        tuplet(r#"count="5""#),
        tuplet(r#"count="5""#),
        tuplet(r#"count="5""#),
        tuplet(r#"count="2" tripartite="true" prolong="true""#),
        tuplet(r#"count="2" tripartite="true" prolong="true""#),
        tuplet(r#"count="4" prolong="true""#),
        tuplet(r#"count="1""#),
        chord("1/8", "D5", ""),
    ]
    .concat();
    let report = read("", &system("x", &objects));
    let notes: Vec<_> = report.score.parts[0].staves[0]
        .measures
        .iter()
        .flat_map(|m| &m.voices[0])
        .collect();
    assert_eq!(
        notes[0]
            .tuplet
            .as_ref()
            .map(|t| (t.actual_notes, t.normal_notes)),
        Some((5, 4))
    );
    assert_eq!(notes[4].tuplet_boundary, Some(TupletBoundary::Stop));
    assert_eq!(
        notes[5]
            .tuplet
            .as_ref()
            .map(|t| (t.actual_notes, t.normal_notes)),
        Some((2, 3))
    );
    assert!(notes[8].tuplet.is_none());
}

#[test]
fn reports_what_it_leaves_out() {
    let objects = [
        r#"<clefSign clef="Q"/><timeSign time="4/3"/><timeSign time="infinite"/><keySign fifths="99"/><text/>"#
            .to_string(),
        r#"<chord><heads><head pitch="C5"/></heads></chord>"#.to_string(),
        chord("1/3", "C5", ""),
        chord("1/4", "H9", ""),
        chord("1/4", "C5", r#"<articulation type="trill"/><drawObjects><drawObj><text/></drawObj></drawObjects>"#),
    ]
    .concat();
    let report = read("", &system("x", &objects));
    let got: Vec<_> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
    for wanted in [
        "capella.unsupported-clef",
        "capella.unsupported-time",
        "capella.unsupported-object",
        "capella.unsupported-duration",
        "capella.invalid-pitch",
        "capella.unsupported-articulation",
        "capella.unsupported-drawing",
    ] {
        assert!(got.contains(&wanted), "{wanted} in {got:?}");
    }
}

#[test]
fn refuses_other_archives_and_roots() {
    assert!(parse_capx_with_report(&archive("other.xml", b"<score/>")).is_err());
    assert!(parse_capx_with_report(&archive("score.xml", b"<nope/>")).is_err());
    assert!(parse_capx_with_report(&archive("score.xml", b"<score/>")).is_err());
    let latin = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><score><systems/></score>";
    assert!(parse_capx_with_report(&archive("score.xml", latin)).is_err());
}
