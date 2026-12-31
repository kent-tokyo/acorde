//! MusicXML written the unusual way: named voices, chord members that carry their own marks,
//! part groups of every symbol, metronome beat dots and transposing staves.
#![cfg(feature = "musicxml")]

use acorde_io::{parse_musicxml, parse_musicxml_with_report, serialize_musicxml};

fn wrap(part_list: &str, measures: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0">
<part-list>{part_list}</part-list>
<part id="P1">{measures}</part></score-partwise>"#
    )
}

const PART: &str = r#"<score-part id="P1"><part-name>P</part-name></score-part>"#;

#[test]
fn chord_members_named_voices_and_odd_directions_are_read() {
    let xml = wrap(
        PART,
        r#"<measure number="1">
<attributes><divisions>2</divisions><key><fifths>0</fifths></key>
<time><beats>4</beats><beat-type>4</beat-type></time>
<clef><sign>G</sign><line>2</line></clef>
<transpose><diatonic>-1</diatonic><chromatic>-2</chromatic><octave-change>-1</octave-change></transpose>
<staff-details><staff-lines>5</staff-lines><staff-size>75</staff-size></staff-details>
</attributes>
<direction placement="above"><direction-type><metronome><beat-unit>quarter</beat-unit>
<beat-unit-dot/><per-minute>72</per-minute></metronome></direction-type></direction>
<direction><direction-type><words>espressivo</words></direction-type><offset>2</offset><staff>7</staff></direction>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration>
<voice>alto</voice><type>quarter</type>
<notations><non-arpeggiate type="bottom"/><slur type="start" number="1"/></notations>
<lyric number="1"><syllabic>single</syllabic><text>la</text></lyric></note>
<note><chord/><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration>
<voice>alto</voice><type>quarter</type>
<notations><non-arpeggiate type="top"/><slur type="stop" number="1"/></notations>
<lyric number="1"><syllabic>single</syllabic><text>la</text></lyric>
<lyric number="2"><syllabic>single</syllabic><text>lo</text></lyric></note>
<note><chord/><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration>
<voice>alto</voice><type>quarter</type>
<notations><non-arpeggiate type="top" number="2"/></notations></note>
<note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>soprano</voice>
<type>16th</type></note>
<note><rest/><duration>2</duration><voice>bass</voice><type>quarter</type></note>
<barline location="right"><bar-style>light-heavy</bar-style></barline>
</measure>"#,
    );
    let report = parse_musicxml_with_report(&xml).unwrap();
    let serialized = serialize_musicxml(&report.score).unwrap();
    assert!(serialized.contains("<lyric"));
    assert!(parse_musicxml(&serialized).is_ok());
    let codes = serde_json::to_string(&report.diagnostics).unwrap();
    assert!(codes.contains("direction-staff-out-of-range"), "{codes}");
}

#[test]
fn every_part_group_symbol_is_read_and_bad_ones_are_refused() {
    for symbol in ["brace", "bracket", "line", "square", "none"] {
        let part_list = format!(
            r#"<part-group type="start" number="1"><group-symbol>{symbol}</group-symbol>
<group-barline>yes</group-barline></part-group>{PART}<part-group type="stop" number="1"/>"#
        );
        let score = parse_musicxml(&wrap(&part_list, r#"<measure number="1"/>"#)).unwrap();
        assert!(serialize_musicxml(&score).is_ok(), "{symbol}");
    }
    let bad = wrap(
        PART,
        r#"<measure number="1"><attributes><part-symbol>zigzag</part-symbol></attributes></measure>"#,
    );
    assert!(parse_musicxml(&bad).is_err());
}

#[test]
fn many_named_voices_are_limited() {
    let notes: String = (0..5000)
        .map(|i| {
            format!(
                "<note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration>\
                 <voice>v{i}</voice><type>quarter</type></note>"
            )
        })
        .collect();
    let xml = wrap(PART, &format!(r#"<measure number="1">{notes}</measure>"#));
    // Either the parser refuses the flood of voice names or it folds them into four voices.
    if let Ok(score) = parse_musicxml(&xml) {
        assert!(score.parts[0].staves[0].measures[0].voices.len() <= 4);
    }
}
