//! A MusicXML <key> without a staff number applies to every staff of the part.

const TWO_STAVES: &str = r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>2</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>whole</type><staff>2</staff></note></measure><measure number="2"><attributes><key><fifths>-1</fifths></key><clef number="2"><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>D</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>whole</type><staff>2</staff></note></measure><measure number="3"><note><pitch><step>E</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration><voice>5</voice><type>whole</type><staff>2</staff></note></measure></part></score-partwise>"#;

#[test]
fn a_key_change_reaches_the_lower_staff() {
    // Grieg, Lyric Pieces op. 12 no. 6: the lower staff kept D major after the part changed
    // to one flat, and drew the score's last key in its first bar.
    let score = acorde_io::parse_musicxml(TWO_STAVES).unwrap();
    for staff in &score.parts[0].staves {
        let keys: Vec<Option<i8>> = staff
            .measures
            .iter()
            .map(|m| m.key_sig.as_ref().map(|k| k.fifths))
            .collect();
        assert_eq!(keys, vec![Some(2), Some(-1), None]);
    }
}
