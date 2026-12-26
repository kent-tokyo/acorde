//! Hairpins written between note boundaries, or around full-measure rests, keep their place.
#![cfg(feature = "musicxml")]

use acorde_io::{parse_musicxml, serialize_musicxml};

fn score(time: &str, body: &str) -> String {
    format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>24</divisions>{time}<clef><sign>G</sign><line>2</line></clef></attributes>{body}</measure></part></score-partwise>"#
    )
}

fn note(duration: u32, kind: &str) -> String {
    format!(
        "<note><pitch><step>C</step><octave>5</octave></pitch><duration>{duration}</duration><voice>1</voice><type>{kind}</type></note>"
    )
}

fn wedge(kind: &str, offset: Option<i32>) -> String {
    let offset = offset.map_or_else(String::new, |value| format!("<offset>{value}</offset>"));
    format!(
        "<direction><direction-type><wedge type=\"{kind}\"/></direction-type>{offset}</direction>"
    )
}

#[test]
fn hairpin_start_offset_survives_roundtrip() {
    let body = [
        note(24, "quarter"),
        wedge("diminuendo", Some(-1)),
        note(24, "quarter"),
        wedge("stop", Some(-1)),
    ]
    .concat();
    let xml = score(
        "<time><beats>2</beats><beat-type>4</beat-type></time>",
        &body,
    );
    let parsed = parse_musicxml(&xml).unwrap();
    assert_eq!(parsed.spanners[0].start_offset, Some(-20));
    assert_eq!(parsed.spanners[0].end_offset, Some(-20));
    let written = serialize_musicxml(&parsed).unwrap();
    assert_eq!(
        written.matches("<offset>-20</offset>").count(),
        2,
        "{written}"
    );
    let again = parse_musicxml(&written).unwrap();
    assert_eq!(again.spanners[0].start_offset, Some(-20));
    assert_eq!(again.spanners[0].end_offset, Some(-20));
}

#[test]
fn hairpin_over_a_full_measure_rest_stops_at_the_bar_end() {
    let body = [
        wedge("diminuendo", None),
        "<note><rest measure=\"yes\"/><duration>24</duration><voice>1</voice></note>".to_string(),
        wedge("stop", None),
        "<backup><duration>24</duration></backup>".to_string(),
        "<note><pitch><step>G</step><octave>4</octave></pitch><duration>24</duration><voice>2</voice><type>quarter</type></note>".to_string(),
    ]
    .concat();
    let xml = score(
        "<time><beats>2</beats><beat-type>8</beat-type></time>",
        &body,
    );
    let parsed = parse_musicxml(&xml).unwrap();
    assert!(
        parsed.spanners.iter().all(|s| s.end_offset.is_none()),
        "{:?}",
        parsed.spanners
    );
}
