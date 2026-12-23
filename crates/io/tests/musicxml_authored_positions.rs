//! Positions and attributes that MusicXML authors and a round trip must keep.

use acorde_io::musicxml::{parse_musicxml, serialize_musicxml};

fn round_trip(measures: &str, time: &str) -> String {
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions>{time}</attributes>{measures}</measure></part></score-partwise>"#
    );
    serialize_musicxml(&parse_musicxml(&xml).unwrap()).unwrap()
}

const FOUR_FOUR: &str = "<time><beats>4</beats><beat-type>4</beat-type></time>";

#[test]
fn keeps_a_pitched_rest_and_an_inverted_fermata() {
    let out = round_trip(
        r#"<note><rest><display-step>G</display-step><display-octave>4</display-octave></rest><duration>2</duration><type>half</type></note><note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><type>half</type><notations><fermata type="inverted"/></notations></note>"#,
        FOUR_FOUR,
    );
    assert!(out.contains("<display-step>G</display-step><display-octave>4</display-octave>"));
    assert!(out.contains(r#"<fermata type="inverted"/>"#));
}

#[test]
fn a_hidden_full_measure_rest_in_a_long_bar_stays_one_rest() {
    let out = round_trip(
        r#"<note print-object="no"><rest measure="yes"/><duration>6</duration></note>"#,
        "<time><beats>6</beats><beat-type>4</beat-type></time>",
    );
    assert_eq!(out.matches("<rest").count(), 1, "{out}");
    assert!(out.contains("<duration>2880</duration>"));
}

#[test]
fn keeps_a_clef_change_no_voice_has_an_onset_for() {
    let out = round_trip(
        r#"<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note><backup><duration>3</duration></backup><attributes><clef><sign>F</sign><line>4</line></clef></attributes>"#,
        FOUR_FOUR,
    );
    assert!(out.contains("<sign>F</sign>"), "{out}");
    assert!(
        out.contains("<duration>1440</duration>\n      </backup>"),
        "{out}"
    );
}

#[test]
fn keeps_authored_time_signatures() {
    for time in [
        "<time><beats>3+2</beats><beat-type>8</beat-type></time>",
        r#"<time symbol="single-number"><beats>3</beats><beat-type>8</beat-type></time>"#,
        "<time><senza-misura/></time>",
    ] {
        let out = round_trip("", time);
        let squeezed: String = out.split_whitespace().collect::<Vec<_>>().join("");
        let expected: String = time.split_whitespace().collect::<Vec<_>>().join("");
        assert!(squeezed.contains(&expected), "{out}");
    }
}

#[test]
fn keeps_barline_styles_and_a_discontinued_ending() {
    let out = round_trip(
        r#"<barline location="left"><ending number="2" type="start"/></barline><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note><barline location="right"><bar-style>heavy</bar-style><ending number="2" type="discontinue"/></barline>"#,
        FOUR_FOUR,
    );
    assert!(out.contains("<bar-style>heavy</bar-style>"), "{out}");
    assert!(out.contains(r#"type="discontinue""#), "{out}");
}

#[test]
fn a_part_without_divisions_takes_them_from_its_note_types() {
    let out = round_trip(
        r#"<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note>"#,
        FOUR_FOUR,
    )
    .replace("<divisions>1</divisions>", "");
    let xml = out.replace("<divisions>480</divisions>", "");
    let xml = xml.replace("<duration>1920</duration>", "<duration>4</duration>");
    let again = serialize_musicxml(&parse_musicxml(&xml).unwrap()).unwrap();
    assert!(again.contains("<duration>1920</duration>"), "{again}");
}
