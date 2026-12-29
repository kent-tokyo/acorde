//! MuseData stage 2 records: clefs, meters, marks, grace and cue notes, chords and bars.
#![cfg(feature = "musedata")]

use acorde_core::{Articulation, Barline, Clef, Duration, Dynamic, TimeSymbol};
use acorde_io::{parse_musedata, parse_musedata_with_report};

/// A record with the note value, dot, ratio, staff and marks in their columns.
#[allow(clippy::too_many_arguments)]
fn record(
    pitch: &str,
    duration: u32,
    tie: &str,
    kind: &str,
    dot: &str,
    ratio: &str,
    staff: &str,
    marks: &str,
    lyric: &str,
) -> String {
    format!("{pitch:<5}{duration:>3}{tie:<8}{kind}{dot:<2}{ratio:<4}{staff:<8}{marks:<12}{lyric}")
}

fn simple(pitch: &str, duration: u32, kind: &str) -> String {
    record(pitch, duration, "", kind, "", "", "", "", "")
}

fn file(attributes: &str, body: &[String]) -> Vec<u8> {
    let mut lines = vec![
        "WK#:1       MV#:1".to_string(),
        "source".to_string(),
        "Work".to_string(),
        "Movement".to_string(),
        "Flute".to_string(),
        attributes.to_string(),
    ];
    lines.extend(body.iter().cloned());
    lines.push("/END".to_string());
    lines.join("\n").into_bytes()
}

#[test]
fn reads_marks_grace_cue_tuplets_and_lyrics() {
    let body = [
        "& a comment".to_string(),
        "ignored".to_string(),
        "& end".to_string(),
        "@ another comment".to_string(),
        record("C5", 6, "", "q", "", "", "", "(.>_AFpf", "do-|re"),
        record("D5", 6, "", "q", "", "", "", ")Emm", ""),
        record("E5", 2, "", "e", "", "3", "", "", ""),
        record("F5", 2, "", "e", "", "3", "", "", ""),
        record("G5", 2, "", "e", "", "3:2", "", "", ""),
        "gA5      5".to_string(),
        "cB5    6        q".to_string(),
        record("C5", 9, "", "q", ".", "", "", "z", ""),
        record("irest", 6, "", "q", "", "", "", "", ""),
        " gC5".to_string(),
        " Z5".to_string(),
        "*  direction".to_string(),
        "P  print".to_string(),
        "S  suggestion".to_string(),
        "qqq unknown".to_string(),
        "measure 2".to_string(),
        record("rest", 24, "", " ", "", "", "", "", ""),
        "mdouble".to_string(),
        record("Cq9", 6, "", "q", "", "", "", "", ""),
        record("C5", 0, "", "q", "", "", "", "", ""),
        record("C5", 5, "", "?", "", "", "", "", ""),
        format!("{:<16}{}", "mheavy4", "|:"),
        "D5   6        q".to_string(),
        format!("{:<16}{}", "mdotted", "|: :|"),
        "D5   6        q".to_string(),
        format!("{:<16}{}", "measure", "start-end1"),
        "D5   6        q".to_string(),
    ];
    let data = file("$  K:2   Q:6   T:4/4   C:4   C2:22", &body);
    let report = parse_musedata_with_report(&data).expect("parses");
    let staff = &report.score.parts[0].staves[0];
    let first = &staff.measures[0].voices[0];
    let c = &first[0];
    assert!(c.slur_start);
    for wanted in [
        Articulation::Staccato,
        Articulation::Accent,
        Articulation::Tenuto,
        Articulation::Marcato,
        Articulation::Fermata,
    ] {
        assert!(c.articulations.contains(&wanted), "{wanted:?}");
    }
    assert_eq!(c.lyric.as_ref().map(|l| l.syllabic.as_str()), Some("begin"));
    assert_eq!(c.additional_lyrics.len(), 1);
    assert!(first[1].slur_end);
    assert_eq!(first[1].dynamic, None);
    let triplets = first.iter().filter(|n| n.tuplet.is_some()).count();
    assert_eq!(triplets, 3);
    assert!(first.iter().any(|n| n.is_grace));
    assert!(first.iter().any(|n| n.is_cue));
    assert!(first.iter().any(|n| n.dot_count == 1));
    assert!(
        staff
            .measures
            .iter()
            .any(|m| m.barline_right == Barline::Double)
    );
    assert!(
        staff
            .measures
            .iter()
            .any(|m| m.barline_left == Barline::RepeatStart)
    );
    assert!(staff.measures.iter().any(|m| m.volta.is_some()));

    let got: Vec<_> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
    for wanted in [
        "musedata.unsupported-direction",
        "musedata.unsupported-record",
        "musedata.unsupported-notation",
        "musedata.invalid-pitch",
        "musedata.unsupported-duration",
    ] {
        assert!(got.contains(&wanted), "{wanted} in {got:?}");
    }
}

#[test]
fn reads_dynamics_and_every_note_type() {
    let kinds = [
        ("b", Duration::Breve),
        ("w", Duration::Whole),
        ("h", Duration::Half),
        ("q", Duration::Quarter),
        ("e", Duration::Eighth),
        ("s", Duration::Sixteenth),
        ("t", Duration::ThirtySecond),
        ("x", Duration::SixtyFourth),
        ("y", Duration::HundredTwentyEighth),
    ];
    let dynamics = [
        ("pp", Dynamic::Pp),
        ("p", Dynamic::P),
        ("mp", Dynamic::Mp),
        ("mf", Dynamic::Mf),
        ("f", Dynamic::F),
        ("ff", Dynamic::Ff),
    ];
    let mut body: Vec<String> = kinds.iter().map(|(k, _)| simple("C4", 1, k)).collect();
    body.extend(
        dynamics
            .iter()
            .map(|(m, _)| record("C4", 1, "", "q", "", "", "", m, "")),
    );
    body.push("gC4    3".to_string());
    body.push("gC4    4".to_string());
    body.push("gC4    7".to_string());
    body.push("gC4    8".to_string());
    let score = parse_musedata(&file("$  Q:4   T:1/1", &body)).expect("parses");
    let measure = &score.parts[0].staves[0].measures[0];
    assert_eq!(measure.time_symbol, Some(TimeSymbol::Common));
    let notes = &measure.voices[0];
    for (index, (_, duration)) in kinds.iter().enumerate() {
        assert_eq!(&notes[index].duration, duration);
    }
    for (index, (_, dynamic)) in dynamics.iter().enumerate() {
        assert_eq!(notes[kinds.len() + index].dynamic.as_ref(), Some(dynamic));
    }
    let graces: Vec<_> = notes
        .iter()
        .filter(|n| n.is_grace)
        .map(|n| n.duration.clone())
        .collect();
    assert_eq!(
        graces,
        [
            Duration::SixtyFourth,
            Duration::ThirtySecond,
            Duration::Quarter,
            Duration::Half
        ]
    );
}

#[test]
fn reads_clefs_meters_and_keeps_voices_apart() {
    for (code, clef) in [
        (4, Clef::Treble),
        (22, Clef::Bass),
        (13, Clef::Alto),
        (34, Clef::Treble8vb),
    ] {
        let data = file(
            &format!("$  Q:1   T:0/0   C:{code}"),
            &[simple("C4", 4, "w")],
        );
        let score = parse_musedata(&data).expect("parses");
        let staff = &score.parts[0].staves[0];
        assert_eq!(staff.clef, clef, "code {code}");
        assert_eq!(staff.measures[0].time_symbol, Some(TimeSymbol::Cut));
    }
    // Five voices on one staff, then a second staff appearing late.
    let mut body = vec![simple("C4", 4, "w")];
    for pitch in ["D4", "E4", "F4", "G4"] {
        body.push("back  4".to_string());
        body.push(simple(pitch, 4, "w"));
    }
    body.push("measure 2".to_string());
    body.push(record("C3", 4, "", "w", "", "", "2", "", ""));
    body.push("forward 4".to_string());
    let report = parse_musedata_with_report(&file("$  Q:1   T:4/4", &body)).expect("parses");
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "musedata.too-many-voices")
    );
    let staves: usize = report.score.parts.iter().map(|p| p.staves.len()).sum();
    assert_eq!(staves, 2);
}

#[test]
fn reports_bad_attributes() {
    let body = [simple("C4", 4, "w")];
    let report =
        parse_musedata_with_report(&file("$  Q:1 T:5/3 C:99 K:99", &body)).expect("parses");
    let got: Vec<_> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(got.contains(&"musedata.unsupported-time"), "{got:?}");
    assert!(got.contains(&"musedata.unsupported-clef"), "{got:?}");
    assert!(parse_musedata(b"\xff\xfe nothing").is_err());
}
