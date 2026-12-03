//! Measure-level marks written after the first bar, and tablature on a part's second staff,
//! survive a MusicXML round trip.
#![cfg(feature = "musicxml")]

use acorde_core::{Clef, Score};

#[test]
fn later_measure_marks_and_second_staff_tablature_round_trip() {
    let mut score = Score::new("Marks", 120, 4, 4, 0, 4);
    let mut tab_staff = score.parts[0].staves[0].clone();
    tab_staff.clef = Clef::Treble8vb;
    tab_staff.tablature = Some(
        serde_json::from_value(serde_json::json!({
            "lines": 6, "tuning_midi": [64, 59, 55, 50, 45, 40], "capo": 2
        }))
        .unwrap(),
    );
    score.parts[0].staves.push(tab_staff);
    for staff in &mut score.parts[0].staves {
        staff.measures[1].multi_rest_count = Some(2);
        staff.measures[2].rehearsal = Some("B & C".into());
        staff.measures[3].tempo_text = Some("Più mosso".into());
    }
    let xml = acorde_io::serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<multiple-rest>2</multiple-rest>"), "{xml}");
    assert!(xml.contains("<rehearsal>B &amp; C</rehearsal>"), "{xml}");
    let restored = acorde_io::parse_musicxml(&xml).unwrap();
    let staves = &restored.parts[0].staves;
    assert_eq!(staves.len(), 2);
    let measures = &staves[0].measures;
    assert_eq!(measures[1].multi_rest_count, Some(2));
    assert_eq!(measures[2].rehearsal.as_deref(), Some("B & C"));
    // Without a metronome value MusicXML has only plain words, which read back as the
    // bar's expression text: the words survive, their tempo role does not.
    assert_eq!(measures[3].expression_text.as_deref(), Some("Più mosso"));
    let tab = staves[1]
        .tablature
        .as_ref()
        .expect("second staff keeps its tablature");
    assert_eq!(
        serde_json::to_value(tab).unwrap(),
        serde_json::to_value(score.parts[0].staves[1].tablature.as_ref().unwrap()).unwrap()
    );
}

#[test]
fn words_keep_the_spaces_around_escaped_characters() {
    // An OpenScore song (Kinkel, "Rette Vater", v40 print holdout) writes MuseScore's
    // italic markup as escaped text: "passage &lt;i&gt;piano&lt;/i&gt; and". The
    // references arrive as separate events, and trimming each lost the spaces.
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
      <direction placement="above"><direction-type><words>play this passage &lt;i&gt;piano&lt;/i&gt; and &amp; more </words></direction-type></direction>
      <note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note>
    </measure>
  </part>
</score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    assert_eq!(
        score.parts[0].staves[0].measures[0]
            .expression_text
            .as_deref(),
        Some("play this passage <i>piano</i> and & more")
    );
}
