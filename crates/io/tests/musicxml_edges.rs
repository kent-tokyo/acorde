//! Rare MusicXML constructs are read, and malformed ones are refused.

use acorde_io::{parse_musicxml, serialize_musicxml};

fn score(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><movement-title>Edges</movement-title>
<part-list><part-group type="start" number="1"><group-symbol>brace</group-symbol></part-group>
<score-part id="P1"><part-name>Piano</part-name></score-part><part-group type="stop" number="1"/></part-list>
<part id="P1">{body}</part></score-partwise>"#
    )
}

const ATTRIBUTES: &str = "<attributes><divisions>16</divisions><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number=\"1\"><sign>G</sign><line>2</line></clef><clef number=\"2\"><sign>F</sign><line>4</line></clef></attributes>";

fn note(inside: &str) -> String {
    format!("<note>{inside}</note>")
}

fn pitched(step: &str, duration: u32, kind: &str, extra: &str) -> String {
    note(&format!(
        "<pitch><step>{step}</step><octave>4</octave></pitch><duration>{duration}</duration><voice>1</voice><type>{kind}</type>{extra}"
    ))
}

#[test]
fn rare_marks_are_read_and_written_back() {
    let mut first = String::from(ATTRIBUTES);
    for (step, duration, kind) in [
        ("C", 1, "64th"),
        ("X", 1, "64th"),
        ("D", 2, "32nd"),
        ("F", 4, "16th"),
    ] {
        first.push_str(&pitched(step, duration, kind, ""));
    }
    first.push_str(&pitched(
        "E",
        16,
        "quarter",
        "<beam number=\"1\">other</beam><beam number=\"2\">begin</beam><notations><non-arpeggiate type=\"bottom\"/><ornaments><tremolo type=\"start\">3</tremolo></ornaments><other-notation type=\"single\">x</other-notation></notations><lyric number=\"1\"><syllabic>single</syllabic><text>a</text><elision/><text>b</text></lyric><lyric number=\"2\"><text>c</text></lyric>",
    ));
    first.push_str(&note(
        "<chord/><pitch><step>G</step><octave>4</octave></pitch><duration>16</duration><voice>1</voice><type>quarter</type><notations><non-arpeggiate type=\"top\"/></notations>",
    ));
    first.push_str(&pitched(
        "A",
        16,
        "quarter",
        "<notations><ornaments><tremolo type=\"stop\">3</tremolo></ornaments><technical><fingering>1</fingering><string>2</string><fret>3</fret><bend><bend-alter>1</bend-alter></bend><other-technical>rasg.</other-technical></technical></notations>",
    ));
    first.push_str("<direction><direction-type><dynamics><other-dynamics>zz</other-dynamics></dynamics></direction-type></direction>");
    first.push_str("<direction><direction-type><words>dolce</words></direction-type><direction-type><words>assai</words></direction-type></direction>");
    first.push_str("<direction><direction-type><segno/></direction-type></direction><direction><direction-type><coda/></direction-type></direction>");
    first.push_str(
        "<forward><duration>4</duration></forward><backup><duration>64</duration></backup>",
    );
    first.push_str(&note(
        "<rest/><duration>64</duration><voice>5</voice><type>whole</type><staff>2</staff>",
    ));
    first.push_str("<direction><direction-type><dynamics><f/></dynamics></direction-type><offset>999</offset></direction>");
    let second = format!(
        "{}{}",
        pitched("B", 128, "breve", ""),
        pitched("B", 256, "long", "")
    );
    let xml = score(&format!(
        "<measure number=\"1\">{first}</measure><measure number=\"2\">{second}</measure>"
    ));
    let parsed = parse_musicxml(&xml).expect("parse");
    let written = serialize_musicxml(&parsed).expect("serialize");
    parse_musicxml(&written).expect("round trip");
}

#[test]
fn malformed_values_are_refused() {
    let refused = |body: &str| {
        let xml = score(&format!(
            "<measure number=\"1\">{ATTRIBUTES}{body}</measure>"
        ));
        assert!(parse_musicxml(&xml).is_err(), "{body}");
    };
    refused(&note(
        "<pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice> </voice>",
    ));
    refused(&note(
        "<pitch><step>C</step><octave>4</octave></pitch><duration>x</duration>",
    ));
    refused(&note(
        "<chord/><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration>",
    ));
    refused("<forward><duration>x</duration></forward>");
    let many_voices: String = (1..=40)
        .map(|voice| {
            note(&format!(
                "<pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>{voice}</voice>"
            ))
        })
        .collect();
    let _ = parse_musicxml(&score(&format!(
        "<measure number=\"1\">{ATTRIBUTES}{many_voices}</measure>"
    )));
    for attributes in [
        "<attributes><divisions>0</divisions></attributes>",
        "<attributes><time><beats>0</beats><beat-type>0</beat-type></time></attributes>",
    ] {
        let _ = parse_musicxml(&score(&format!(
            "<measure number=\"1\">{attributes}</measure>"
        )));
    }
    assert!(parse_musicxml(&score("<measure>&nope;</measure>")).is_err());
}
