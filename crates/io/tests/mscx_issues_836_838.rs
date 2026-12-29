//! MuseScore import: automatic beams (#838), moved chord symbols (#837), title frames (#836).

use acorde_core::BeamState;
use acorde_io::{DiagnosticSeverity, parse_mscx, parse_mscx_with_report, serialize_mscx};

fn mscx(meta: &str, before: &str, measure: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><museScore version="4.50"><Score>{meta}
<Part><Staff id="1"/><trackName>P</trackName></Part>
<Staff id="1">{before}<Measure><voice><TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>{measure}</voice></Measure></Staff>
</Score></museScore>"#
    )
}

fn eighth(mode: &str) -> String {
    format!(
        "<Chord><durationType>eighth</durationType>{mode}<Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>"
    )
}

fn beams(xml: &str) -> Vec<BeamState> {
    let score = parse_mscx(xml).expect("parses");
    score.parts[0].staves[0].measures[0].voices[0]
        .iter()
        .map(|note| note.beam)
        .collect()
}

#[test]
fn unmarked_eighths_are_beamed_and_exceptions_are_kept() {
    use BeamState::{Begin, Continue, End, None};
    let plain = eighth("").repeat(8);
    assert_eq!(
        beams(&mscx("", "", &plain)),
        [Begin, Continue, Continue, End].repeat(2)
    );

    let no = eighth("<BeamMode>no</BeamMode>");
    let mixed = [
        eighth("<BeamMode>begin</BeamMode>"),
        eighth("<BeamMode>end</BeamMode>"),
        eighth(""),
        eighth(""),
        no.clone(),
        no,
        eighth(""),
        eighth(""),
    ]
    .concat();
    let states = beams(&mscx("", "", &mixed));
    assert_eq!(states, [Begin, End, Begin, End, None, None, Begin, End]);

    // The flagged notes survive a round trip through MSCX.
    let score = parse_mscx(&mscx("", "", &mixed)).unwrap();
    assert_eq!(beams(&serialize_mscx(&score).unwrap()), states);
}

#[test]
fn a_moved_chord_symbol_is_info_and_a_degree_stays_a_warning() {
    let harmony = |extra: &str| {
        let xml = mscx(
            "",
            "",
            &format!(
                "<Harmony><root>13</root><name>7</name>{extra}</Harmony>{}",
                eighth("")
            ),
        );
        parse_mscx_with_report(&xml)
            .unwrap()
            .diagnostics
            .into_iter()
            .filter(|d| d.code.contains("armony"))
            .map(|d| (d.code, d.severity))
            .collect::<Vec<_>>()
    };
    let info = (
        "mscx.harmony-position".to_string(),
        DiagnosticSeverity::Info,
    );
    let warning = (
        "mscx.unsupported-element.Harmony".to_string(),
        DiagnosticSeverity::Warning,
    );
    assert_eq!(harmony(""), []);
    assert_eq!(
        harmony(r#"<offset x="0.18" y="-2.33"/><minDistance>1</minDistance>"#),
        std::slice::from_ref(&info)
    );
    assert_eq!(harmony("<degree></degree>"), std::slice::from_ref(&warning));
    assert_eq!(
        harmony(r#"<degree/><offset x="1" y="1"/>"#),
        [info, warning]
    );
}

#[test]
fn title_frame_texts_fill_the_metadata() {
    let xml = mscx(
        r#"<metaTag name="workTitle">Untitled score</metaTag>"#,
        r#"<VBox><height>10</height>
<Text><style>title</style><text><font size="16"/>Winter Song</text></Text>
<Text><style>subtitle</style><text>For voice</text></Text>
<Text><style>composer</style><text>A. Writer</text></Text>
<Text><style>poet</style><text>B. Poet</text></Text>
<Text><style>frame</style><text>Loose note</text></Text>
</VBox>"#,
        &eighth(""),
    );
    let report = parse_mscx_with_report(&xml).unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "mscx.unplaced-frame-text")
    );
    let score = parse_mscx(&xml).unwrap();
    for score in [
        &score,
        &parse_mscx(&serialize_mscx(&score).unwrap()).unwrap(),
    ] {
        assert_eq!(score.metadata.title, "Winter Song");
        assert_eq!(score.metadata.print_title, "Winter Song");
        assert_eq!(score.metadata.print_subtitle, "For voice");
        assert_eq!(score.metadata.composer, "A. Writer");
        assert_eq!(score.metadata.lyricist, "B. Poet");
        assert_eq!(score.texts.len(), 1);
        assert_eq!(score.texts[0].text, "Loose note");
    }
}
