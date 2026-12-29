use acorde_io::{parse_musicxml, serialize_musicxml};

/// `<other-dynamics>` after a hairpin's stop in the same bar is written back (#742).
#[test]
fn other_dynamics_after_a_wedge_stop_survive_a_roundtrip() {
    let note = "<note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>";
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes><direction><direction-type><wedge type="crescendo"/></direction-type></direction>{note}<direction><direction-type><wedge type="stop"/></direction-type></direction><direction><direction-type><dynamics><other-dynamics>dolce</other-dynamics></dynamics></direction-type></direction>{note}</measure></part></score-partwise>"#
    );
    let written = serialize_musicxml(&parse_musicxml(&xml).unwrap()).unwrap();
    assert!(
        written.contains("<other-dynamics>dolce</other-dynamics>"),
        "{written}"
    );
    assert_eq!(written.matches("<wedge ").count(), 2, "{written}");
}
