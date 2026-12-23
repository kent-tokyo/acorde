//! Marks a round trip used to drop or rewrite.

use acorde_io::{parse_musicxml, serialize_musicxml};

fn score(measure: &str) -> String {
    format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>P</part-name></score-part>\
         </part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions>\
         <time><beats>4</beats><beat-type>4</beat-type></time>\
         <clef><sign>G</sign><line>2</line></clef></attributes>{measure}</measure></part></score-partwise>"
    )
}

fn note(notations: &str) -> String {
    format!(
        "<note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration>\
         <type>half</type><notations>{notations}</notations></note>"
    )
}

fn round_trip(xml: &str) -> String {
    let score = parse_musicxml(xml).expect("parse");
    let out = serialize_musicxml(&score).expect("serialize");
    parse_musicxml(&out).expect("reparse");
    out
}

#[test]
fn a_slide_keeps_its_stop() {
    let out = round_trip(&score(&format!(
        "{}{}",
        note("<slide type=\"start\">gliss.</slide>"),
        note("<slide type=\"stop\"/>")
    )));
    assert_eq!(out.matches("<slide type=\"start\"").count(), 1);
    assert_eq!(out.matches("<slide type=\"stop\"").count(), 1);
    assert!(!out.contains("<technical>"));
}

#[test]
fn articulations_keep_their_forms() {
    let out = round_trip(&score(&format!(
        "{}{}",
        note("<articulations><detached-legato/></articulations>"),
        note("<articulations><strong-accent type=\"down\"/></articulations>")
    )));
    assert!(out.contains("<detached-legato/>"));
    assert!(out.contains("<strong-accent type=\"down\"/>"));
}

#[test]
fn a_trill_line_on_one_note_keeps_both_ends() {
    let out = round_trip(&score(&format!(
        "{}{}",
        note(
            "<ornaments><wavy-line type=\"start\" number=\"1\"/>\
             <wavy-line type=\"stop\" number=\"1\"/></ornaments>"
        ),
        note("")
    )));
    assert_eq!(out.matches("<wavy-line").count(), 2);
}

#[test]
fn separate_words_and_other_dynamics_stay_separate() {
    let out = round_trip(&score(&format!(
        "<direction><direction-type><words>William</words><words>(1564)</words></direction-type>\
         </direction><direction><direction-type><dynamics><other-dynamics>dolce</other-dynamics>\
         </dynamics></direction-type></direction>{}{}",
        note(""),
        note("")
    )));
    assert!(out.contains(">William</words>"), "{out}");
    assert!(out.contains(">(1564)</words>"), "{out}");
    assert!(
        out.contains("<other-dynamics>dolce</other-dynamics>"),
        "{out}"
    );
}

#[test]
fn tab_percussion_and_repeated_clefs_are_written_back() {
    let tab = score(&note("")).replace(
        "<sign>G</sign><line>2</line>",
        "<sign>TAB</sign><line>5</line>",
    );
    assert!(round_trip(&tab).contains("<sign>TAB</sign>"));
    let percussion = score(&note("")).replace(
        "<sign>G</sign><line>2</line>",
        "<sign>percussion</sign><line>2</line>",
    );
    assert!(round_trip(&percussion).contains("<line>2</line>"));
    let repeated = score(&format!(
        "{}<attributes><clef><sign>G</sign><line>2</line></clef></attributes>{}",
        note(""),
        note("")
    ));
    assert_eq!(round_trip(&repeated).matches("<sign>G</sign>").count(), 2);
}
