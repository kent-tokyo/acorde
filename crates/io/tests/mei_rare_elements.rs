//! MEI constructs that few encoders write: score-level meters and keys, multi-pass endings,
//! plist-anchored arpeggios, control marks and bracket-only tuplets.
#![cfg(feature = "mei")]

use acorde_io::{parse_mei, serialize_mei};

fn mei(score_def: &str, measures: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<mei xmlns="http://www.music-encoding.org/ns/mei" meiversion="5.0"><music><body><mdiv><score>
<scoreDef meter.count="4" meter.unit="4" ppq="480">{score_def}<staffGrp>
<staffDef n="1" lines="5" clef.shape="G" clef.line="2"/></staffGrp></scoreDef>
<section>{measures}</section></score></mdiv></body></music></mei>"#
    )
}

fn measure(n: u32, layer: &str, controls: &str) -> String {
    format!(
        r#"<measure n="{n}"><staff n="1"><layer n="1">{layer}</layer></staff>{controls}</measure>"#
    )
}

const NOTES: &str = r#"<note xml:id="a" pname="c" oct="4" dur="4"/>
<note xml:id="b" pname="e" oct="4" dur="4"/>
<note xml:id="c" pname="g" oct="4" dur="4"/>
<note xml:id="d" pname="c" oct="5" dur="4"/>"#;

#[test]
fn endings_arpeggios_control_marks_and_score_meters_are_read() {
    let controls = r##"<arpeg startid="#a" order="down"/><arpeg plist="#b #c" order="up"/>
<arpeg plist="#c" order="nonarp"/>
<fermata startid="#a" form="inv"/><trill startid="#b"/><mordent startid="#c"/>
<turn startid="#d"/><breath startid="#d"/><caesura startid="#d"/>"##;
    let tuplet = r#"<tuplet><note pname="c" oct="4" dur="8" dur.ppq="160"/>
<note pname="d" oct="4" dur="8" dur.ppq="160"/><note pname="e" oct="4" dur="8" dur.ppq="160"/>
</tuplet><note pname="c" oct="4" dur="2"/><note pname="c" oct="4" dur="4"/>"#;
    let body = [
        measure(1, NOTES, controls),
        format!(r#"<ending n="1, 2">{}</ending>"#, measure(2, NOTES, "")),
        format!(r#"<ending n="3">{}</ending>"#, measure(3, NOTES, "")),
        r#"<scoreDef meter.count="3" meter.unit="4" key.sig="2s"/>"#.to_string(),
        measure(4, tuplet, ""),
    ]
    .concat();
    let score = parse_mei(&mei(r#"<meterSig count="4" unit="4"/>"#, &body)).unwrap();
    let written = serialize_mei(&score).unwrap();
    assert!(written.contains("<ending"), "{written}");
    assert!(parse_mei(&written).is_ok(), "{written}");
}

#[test]
fn a_tuplet_missing_one_of_its_numbers_is_refused() {
    let layer = r#"<tuplet num="3"><note pname="c" oct="4" dur="8"/></tuplet>"#;
    assert!(parse_mei(&mei("", &measure(1, layer, ""))).is_err());
}
