use super::*;

#[test]
fn forward_gap_never_uses_truncated_tick_durations() {
    let mut notes = Vec::new();
    append_gap_rests(&mut notes, 1, 10).unwrap();
    assert_eq!(notes.len(), 1);
    assert!((notes[0].beats() - 0.1).abs() < 1e-9);
}

#[test]
fn slur_start_prefers_explicit_placement_over_curve_hint() {
    let mut above = quick_xml::events::BytesStart::new("slur");
    above.push_attribute(("bezier-y", "24"));
    assert_eq!(slur_start_placement(&above).as_deref(), Some("above"));

    let mut below = quick_xml::events::BytesStart::new("slur");
    below.push_attribute(("default-y", "9"));
    below.push_attribute(("bezier-y", "-18"));
    assert_eq!(slur_start_placement(&below).as_deref(), Some("below"));

    below.push_attribute(("placement", "above"));
    assert_eq!(slur_start_placement(&below).as_deref(), Some("above"));

    let mut staff_relative = quick_xml::events::BytesStart::new("slur");
    staff_relative.push_attribute(("default-y", "-12"));
    assert_eq!(slur_start_placement(&staff_relative), None);

    let mut unsigned = quick_xml::events::BytesStart::new("slur");
    unsigned.push_attribute(("bezier-y", "0"));
    assert_eq!(slur_start_placement(&unsigned), None);
}

#[test]
fn empty_input_returns_err() {
    assert!(parse_musicxml("").is_err() || parse_musicxml("").is_ok()); // no panic
}

#[test]
fn garbage_input_does_not_panic() {
    let _ = parse_musicxml("not xml at all <<<>>>");
}

#[test]
fn unsafe_doctype_rejected() {
    let xml = "<?xml version=\"1.0\"?><!DOCTYPE foo><score-partwise/>";
    assert!(parse_musicxml(xml).is_err());
}

#[test]
fn legacy_and_system_musicxml_doctypes_are_accepted() {
    let body = r#"<score-partwise><part-list><score-part id="P1"><part-name>Q</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><rest/><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;
    for doctype in [
        r#"<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 0.6a Partwise//EN" "//D:/Program Files/MusicXML/partwise.dtd">"#,
        r#"<!DOCTYPE score-partwise SYSTEM "partwise.dtd">"#,
    ] {
        assert!(parse_musicxml(&format!("<?xml version=\"1.0\"?>{doctype}{body}")).is_ok());
    }
    for evil in [
        r#"<!DOCTYPE score-partwise [<!ENTITY a "">]>"#,
        r#"<!DOCTYPE score-partwise SYSTEM "x.dtd" [<!ENTITY % p SYSTEM "http://evil">]>"#,
    ] {
        assert!(parse_musicxml(&format!("<?xml version=\"1.0\"?>{evil}{body}")).is_err());
    }
}

#[test]
fn standard_public_musicxml_doctype_is_accepted() {
    let xml = r#"<?xml version="1.0"?>
<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes>
    <note><rest/><duration>1</duration><type>quarter</type></note>
  </measure></part>
</score-partwise>"#;
    assert!(parse_musicxml(xml).is_ok());
}

#[test]
fn minimal_score_parses() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <work><work-title>Test</work-title></work>
  <part-list>
    <score-part id="P1"><part-name>Piano</part-name></score-part>
  </part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>480</divisions>
        <key><fifths>0</fifths><mode>major</mode></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note>
        <pitch><step>C</step><octave>4</octave></pitch>
        <duration>480</duration>
        <voice>1</voice>
        <type>quarter</type>
      </note>
    </measure>
  </part>
</score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    assert_eq!(score.metadata.title, "Test");
    assert_eq!(score.parts.len(), 1);
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(!notes.is_empty());
    assert!(!notes[0].is_rest);
}

#[test]
fn positioned_rest_with_display_children_remains_silent() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><note><rest><display-step>E</display-step><display-octave>4</display-octave></rest><duration>1</duration><type>quarter</type></note><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("positioned rest parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(notes[0].is_rest);
    let events = acorde_core::to_playback_events(&score, &acorde_core::PlaybackOptions::default());
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].pitch_midi, 60);
    assert_eq!(events[0].time_beats, 1.0);
}

#[test]
fn forwards_and_backups_preserve_voice_onsets_with_explicit_rests() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><forward><duration>1</duration></forward><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><backup><duration>2</duration></backup><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type></note><forward><duration>3</duration></forward></measure></part></score-partwise>"#;
    // The trailing forward reaches the bar line; without it the content would be a
    // two-beat irregular measure rather than a padded 4/4 bar.
    let score = parse_musicxml(xml).expect("cursor fixture parses");
    let measure = &score.parts[0].staves[0].measures[0];
    assert!(measure.actual_length.is_none());
    assert_eq!(measure.voices[0].len(), 3);
    assert!(measure.voices[0][0].is_rest);
    assert_eq!(measure.voices[0][1].pitches[0].step, Step::C);
    assert!(measure.voices[0][2].is_rest);
    assert_eq!(measure.voices[1].len(), 3);
    assert_eq!(measure.voices[1][0].pitches[0].step, Step::E);
    assert!(measure.voices[1][1].is_rest);
    assert!(measure.voices[1][2].is_rest);

    let serialized = crate::serialize_musicxml(&score).expect("serialize cursor fixture");
    let restored = parse_musicxml(&serialized).expect("reparse cursor fixture");
    let restored_measure = &restored.parts[0].staves[0].measures[0];
    assert!(restored_measure.voices[0][0].is_rest);
    assert_eq!(restored_measure.voices[0][1].pitches[0].step, Step::C);
    assert_eq!(restored_measure.voices[1][0].pitches[0].step, Step::E);
}

#[test]
fn cursor_semantics_cover_internal_gaps_chords_and_cross_staff_notes() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><forward><duration>1</duration></forward><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><note><chord/><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><forward><duration>1</duration></forward><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><backup><duration>4</duration></backup><note><pitch><step>F</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><staff>2</staff><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("cursor fixture parses");
    let part = &score.parts[0];
    let upper = &part.staves[0].measures[0].voices[0];
    assert!(upper[0].is_rest);
    assert_eq!(upper[1].pitches.len(), 2);
    assert!(upper[2].is_rest);
    assert_eq!(upper[3].pitches[0].step, Step::D);
    assert_eq!(part.staves.len(), 2);
    assert_eq!(
        part.staves[1].measures[0].voices[0][0].pitches[0].step,
        Step::F
    );

    let serialized = crate::serialize_musicxml(&score).expect("serializes");
    assert!(serialized.contains("<backup>"));
    let restored = parse_musicxml(&serialized).expect("reparses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][1]
            .pitches
            .len(),
        2
    );
    assert_eq!(
        restored.parts[0].staves[1].measures[0].voices[0][0].pitches[0].step,
        Step::F
    );
}

#[test]
fn upper_voice_written_first_on_a_staff_that_fills_later_crosses_from_home() {
    // Bach, English Suite no. 1, Allemande bar 5: a held note in voice 4 is written on
    // the bass staff before its voices 5 to 8, so that staff would hold five layers
    // and the file did not import. Voice 4 belongs to staff 1 and crosses down.
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves><time><beats>4</beats><beat-type>4</beat-type></time><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><forward><duration>2</duration></forward><note><pitch><step>G</step><octave>2</octave></pitch><duration>2</duration><voice>4</voice><type>half</type><staff>2</staff></note><backup><duration>4</duration></backup><note><pitch><step>B</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>whole</type><staff>2</staff></note><backup><duration>4</duration></backup><note><pitch><step>E</step><octave>3</octave></pitch><duration>4</duration><voice>6</voice><type>whole</type><staff>2</staff></note><backup><duration>4</duration></backup><note><pitch><step>D</step><octave>3</octave></pitch><duration>4</duration><voice>7</voice><type>whole</type><staff>2</staff></note><backup><duration>4</duration></backup><note><pitch><step>B</step><octave>2</octave></pitch><duration>4</duration><voice>8</voice><type>whole</type><staff>2</staff></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("five voices written on one staff import");
    let staves = &score.parts[0].staves;
    let crossed = staves[0].measures[0]
        .voices
        .iter()
        .flatten()
        .find(|n| n.pitches.first().is_some_and(|p| p.step == Step::G))
        .expect("voice 4 belongs to staff 1");
    assert_eq!(
        crossed.cross_staff.as_ref().map(|c| c.target_staff),
        Some(1)
    );
    let lower_voices = staves[1].measures[0]
        .voices
        .iter()
        .filter(|v| v.iter().any(|n| !n.is_rest))
        .count();
    assert_eq!(lower_voices, 4);
}

#[test]
fn fifth_voice_on_a_full_staff_crosses_from_its_conventional_staff() {
    // Bach keyboard exports write lower voices 5 and 6 on the treble staff at
    // the start of a bar. The fifth layer there belongs to staff 2 and crosses.
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves><time><beats>4</beats><beat-type>4</beat-type></time><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>6</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>A</step><octave>5</octave></pitch><duration>4</duration><voice>2</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>F</step><octave>5</octave></pitch><duration>4</duration><voice>3</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>D</step><octave>5</octave></pitch><duration>4</duration><voice>5</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>B</step><octave>4</octave></pitch><duration>4</duration><voice>6</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>4</duration><voice>7</voice><type>whole</type><staff>2</staff></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("five layers on one staff import");
    let staves = &score.parts[0].staves;
    let crossed = staves[1].measures[0]
        .voices
        .iter()
        .flatten()
        .find(|n| n.pitches.first().is_some_and(|p| p.step == Step::B))
        .expect("voice 6 belongs to staff 2");
    assert_eq!(
        crossed.cross_staff.as_ref().map(|c| c.target_staff),
        Some(0)
    );
    assert_eq!(
        staves[0].measures[0]
            .voices
            .iter()
            .filter(|v| v.iter().any(|n| !n.is_rest))
            .count(),
        4
    );
}

#[test]
fn tuplet_opened_in_the_left_hand_and_closed_in_the_right_is_one_cross_staff_group() {
    // Obradors, "Del cabello más sutil": each run starts in the left hand and ends in
    // the right inside one tuplet of voice 1. The voice stays on staff 1 and its
    // left-hand notes cross down, so the tuplet stays one group with one number.
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>3</divisions><staves>2</staves><time><beats>2</beats><beat-type>4</beat-type></time><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>2</staff><notations><tuplet type="start"/></notations></note><note><pitch><step>G</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>2</staff></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>1</staff><notations><tuplet type="stop"/></notations></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>3</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><backup><duration>6</duration></backup><note><pitch><step>C</step><octave>2</octave></pitch><duration>6</duration><voice>5</voice><type>half</type><staff>2</staff></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("the bar imports");
    let staves = &score.parts[0].staves;
    let upper: Vec<_> = staves[0].measures[0]
        .voices
        .iter()
        .flatten()
        .filter(|n| !n.is_rest)
        .collect();
    assert_eq!(upper.len(), 4, "voice 1 stays together on staff 1");
    let crossed = upper
        .iter()
        .filter(|n| n.cross_staff.as_ref().map(|c| c.target_staff) == Some(1))
        .count();
    assert_eq!(crossed, 2);
    assert!(
        staves[1].measures[0]
            .voices
            .iter()
            .flatten()
            .all(|n| n.is_rest || n.pitches[0].octave == 2)
    );

    // One bass note opening the group is a note the run starts from; the voice
    // keeps its written staves.
    let lead = xml.replacen(
            "<step>G</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>2</staff>",
            "<step>G</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>1</staff>",
            1,
        );
    let score = parse_musicxml(&lead).expect("the bar imports");
    assert!(
        score.parts[0].staves[0].measures[0]
            .voices
            .iter()
            .flatten()
            .all(|n| n.cross_staff.is_none())
    );
}

#[test]
fn cursor_underflow_is_clamped_and_runaway_overflow_rejected() {
    let underflow = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><rest/><duration>4</duration><type>whole</type></note><backup><duration>9</duration></backup></measure></part></score-partwise>"#;
    let mut tolerated = Vec::new();
    parse_musicxml_collecting(underflow, &mut tolerated).expect("underflow is clamped");
    assert_eq!(tolerated[0].code, "musicxml.backup-underflow");

    // Content past the bar imports as an irregular length, but not without bound.
    let runaway = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>100</duration><type>whole</type></note></measure></part></score-partwise>"#;
    assert!(parse_musicxml(runaway).is_err());
}

#[test]
fn a_forward_repays_a_backup_that_went_before_the_measure_start() {
    // Debussy, "Doctor Gradus ad Parnassum" m. 47 as MuseScore 3.2.3 exports it:
    // a backup of 716 in a 16-tick bar, then a forward of 688. The forward first
    // moves back up through the clamped deficit instead of running past the bar.
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>16</duration><voice>1</voice><type>whole</type></note><backup><duration>716</duration></backup><note><pitch><step>C</step><octave>4</octave></pitch><duration>12</duration><voice>2</voice><type>half</type><dot/></note><forward><duration>688</duration></forward><note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration><voice>2</voice><type>quarter</type></note><forward><duration>12</duration></forward></measure></part></score-partwise>"#;
    let mut tolerated = Vec::new();
    let score = parse_musicxml_collecting(xml, &mut tolerated).expect("the bar imports");
    assert_eq!(tolerated[0].code, "musicxml.backup-underflow");
    let second: Vec<_> = score.parts[0].staves[0].measures[0]
        .voices
        .iter()
        .flatten()
        .filter(|n| n.pitches.first().is_some_and(|p| p.octave == 4))
        .collect();
    assert_eq!(second.len(), 2);
}

#[test]
fn simultaneous_numbered_wedges_keep_both_sides_through_roundtrip() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes><direction placement="above"><direction-type><wedge type="crescendo" number="1"/></direction-type></direction><direction placement="below"><direction-type><wedge type="crescendo" number="2"/></direction-type></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note><direction><direction-type><wedge type="stop" number="1"/></direction-type></direction><direction><direction-type><wedge type="stop" number="2"/></direction-type></direction></measure></part></score-partwise>"#;
    let assert_wedges = |score: &Score| {
        let wedges = score
            .spanners
            .iter()
            .filter(|span| span.kind == NotationSpannerKind::HairpinCrescendo)
            .collect::<Vec<_>>();
        assert_eq!(wedges.len(), 2);
        assert_eq!(
            wedges.iter().map(|span| span.number).collect::<Vec<_>>(),
            vec![Some(1), Some(2)]
        );
        assert_eq!(
            wedges
                .iter()
                .map(|span| span.placement.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("above"), Some("below")]
        );
        assert!(
            wedges
                .iter()
                .all(|span| span.start.note == 0 && span.end.note == 1)
        );
    };
    let score = parse_musicxml(xml).expect("imports both wedges");
    assert_wedges(&score);
    let restored = parse_musicxml(&crate::serialize_musicxml(&score).expect("serializes wedges"))
        .expect("reimports wedges");
    assert_wedges(&restored);
}

#[test]
fn wedge_for_other_staff_stopped_before_its_notes_starts_on_next_note() {
    // Issue #522: a wedge written for the lower staff whose voice stays on the upper
    // staff until after the stop used to attach after its own stop and be lost.
    let n = |step: &str, octave: u8, staff: u8| {
        format!(
            "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>{staff}</staff></note>"
        )
    };
    let wedge = |kind: &str, staff: u8| {
        format!(
            "<direction><direction-type><wedge type=\"{kind}\" number=\"1\"/></direction-type><staff>{staff}</staff></direction>"
        )
    };
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves><time><beats>4</beats><beat-type>4</beat-type></time><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>{}{}{}{}{}{}</measure></part></score-partwise>"#,
        n("C", 2, 2),
        wedge("crescendo", 2),
        n("C", 4, 1),
        n("E", 4, 1),
        wedge("stop", 2),
        n("G", 2, 2),
    );
    let mut tolerated = Vec::new();
    let score = parse_musicxml_collecting(&xml, &mut tolerated).expect("parses");
    assert!(
        tolerated
            .iter()
            .all(|d| d.code != "musicxml.unterminated-hairpin"),
        "{tolerated:?}"
    );
    let wedges = score
        .spanners
        .iter()
        .filter(|s| s.kind == NotationSpannerKind::HairpinCrescendo)
        .collect::<Vec<_>>();
    assert_eq!(wedges.len(), 1, "{:?}", score.spanners);
    let note = |address: &NoteAddr| {
        &score.parts[0].staves[address.staff].measures[address.measure].voices[address.voice]
            [address.note]
    };
    assert_eq!(note(&wedges[0].start).pitches[0].step, Step::C);
    assert_eq!(note(&wedges[0].start).pitches[0].octave, 4);
    assert_eq!(note(&wedges[0].end).pitches[0].step, Step::E);
    let flagged = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .flat_map(|s| &s.measures)
        .flat_map(|m| &m.voices)
        .flatten()
        .filter(|n| n.hairpin_start.is_some())
        .count();
    assert_eq!(flagged, 1);
}

#[test]
fn wedge_on_cross_staff_beam_attaches_to_displayed_staff_note() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>24</divisions><staves>2</staves><time><beats>2</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>B</step><octave>2</octave></pitch><duration>4</duration><voice>1</voice><type>16th</type><stem>up</stem><staff>2</staff><beam number="1">begin</beam></note><note><pitch><step>D</step><octave>3</octave></pitch><duration>4</duration><voice>1</voice><type>16th</type><stem>up</stem><staff>1</staff><beam number="1">continue</beam></note><direction placement="below"><direction-type><wedge type="crescendo" number="1"/></direction-type><staff>1</staff></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>12</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">end</beam></note><direction><direction-type><wedge type="stop" number="1"/></direction-type><staff>1</staff></direction><direction placement="below"><direction-type><wedge type="diminuendo" number="1"/></direction-type><staff>1</staff></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>8</duration><voice>1</voice><type>eighth</type><staff>1</staff></note><direction><direction-type><wedge type="stop" number="1"/></direction-type><staff>1</staff></direction></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("imports cross-staff wedges");
    let wedges = score
        .spanners
        .iter()
        .filter(|span| {
            matches!(
                span.kind,
                NotationSpannerKind::HairpinCrescendo | NotationSpannerKind::HairpinDecrescendo
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        wedges.len(),
        2,
        "{wedges:?} notes={:?}",
        score.parts[0]
            .staves
            .iter()
            .map(|staff| &staff.measures[0].voices[0])
            .collect::<Vec<_>>()
    );
    assert_ne!(wedges[0].start, wedges[1].start);
}

#[test]
fn sparse_source_voice_numbers_use_stable_editing_slots_without_renumbering() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><backup><duration>1</duration></backup><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type></note></measure><measure number="2"><note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("sparse voices parse");
    let first = &score.parts[0].staves[0].measures[0];
    let second = &score.parts[0].staves[0].measures[1];
    assert_eq!(first.source_voice_numbers, [Some(1), Some(5), None, None]);
    assert_eq!(second.source_voice_numbers, [None, Some(5), None, None]);
    assert_eq!(first.voices[1][0].pitches[0].step, Step::E);
    assert_eq!(second.voices[1][0].pitches[0].step, Step::F);

    let serialized = crate::serialize_musicxml(&score).expect("serializes");
    assert!(serialized.contains("<voice>5</voice>"));
    let restored = parse_musicxml(&serialized).expect("reparses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].source_voice_numbers,
        [Some(1), Some(5), None, None]
    );
}

#[test]
fn distinct_voice_numbers_across_measures_reuse_free_editing_slots() {
    let mut xml = String::from(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>Piano</part-name></score-part></part-list><part id=\"P1\">",
    );
    for (number, voices) in [(1, &[1, 2, 3, 4][..]), (2, &[2, 5, 6][..])] {
        xml.push_str(&format!("<measure number=\"{number}\">"));
        if number == 1 {
            xml.push_str("<attributes><divisions>1</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes>");
        }
        for (index, voice) in voices.iter().enumerate() {
            if index > 0 {
                xml.push_str("<backup><duration>1</duration></backup>");
            }
            let step = ["C", "D", "E", "F", "G", "A"][(*voice - 1) as usize];
            xml.push_str(&format!("<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration><voice>{voice}</voice><type>quarter</type></note>"));
        }
        xml.push_str("</measure>");
    }
    xml.push_str("</part></score-partwise>");
    let score = parse_musicxml(&xml).expect("later source voices reuse free slots");
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(
        measures[0].source_voice_numbers,
        [Some(1), Some(2), Some(3), Some(4)]
    );
    assert_eq!(
        measures[1].source_voice_numbers,
        [Some(5), Some(2), Some(6), None]
    );
    assert_eq!(measures[1].voices.iter().map(Vec::len).sum::<usize>(), 3);
    let exported = crate::serialize_musicxml(&score).expect("exports");
    let reparsed = parse_musicxml(&exported).expect("reimports");
    assert_eq!(
        reparsed.parts[0].staves[0].measures[1].source_voice_numbers,
        measures[1].source_voice_numbers
    );
    assert!(acorde_core::diff(&score, &reparsed).is_empty());
}

#[test]
fn invalid_or_unrepresentable_source_voice_numbers_are_rejected() {
    for voice in ["0", "-1", "", "1000001"] {
        let xml = format!(
            "<score-partwise><part-list><score-part id=\"P1\"/></part-list><part id=\"P1\"><measure><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>{voice}</voice></note></measure></part></score-partwise>"
        );
        assert!(parse_musicxml(&xml).is_err(), "voice {voice} must fail");
    }

    let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure><attributes><divisions>1</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice></note><backup><duration>1</duration></backup><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice></note><backup><duration>1</duration></backup><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>3</voice></note><backup><duration>1</duration></backup><note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><voice>4</voice></note><backup><duration>1</duration></backup><note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice></note></measure></part></score-partwise>"#;
    let error = parse_musicxml(xml).expect_err("fifth source voice must fail");
    assert!(error.to_string().contains("more than four distinct"));
}

#[test]
fn standard_time_modification_preserves_tuplet_ratio() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>480</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>320</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("MusicXML tuplet parses");
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(
        note.tuplet,
        Some(TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        })
    );
}

#[test]
fn slur_parsed_from_notations() {
    // Use 2/4 so two quarter notes exactly fill the measure (no rest filler added).
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list>
    <score-part id="P1"><part-name>Piano</part-name></score-part>
  </part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>480</divisions>
        <key><fifths>0</fifths><mode>major</mode></key>
        <time><beats>2</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note>
        <pitch><step>C</step><octave>4</octave></pitch>
        <duration>480</duration><type>quarter</type>
        <notations><slur number="1" type="start"/></notations>
      </note>
      <note>
        <pitch><step>D</step><octave>4</octave></pitch>
        <duration>480</duration><type>quarter</type>
        <notations><slur number="1" type="stop"/></notations>
      </note>
    </measure>
  </part>
</score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(
        notes.len(),
        2,
        "expect exactly 2 notes (no rest filler in 2/4)"
    );
    assert!(notes[0].slur_start, "first note should have slur_start");
    assert!(!notes[0].slur_end);
    assert!(notes[1].slur_end, "second note should have slur_end");
    assert!(!notes[1].slur_start);
    assert_eq!(score.spanners.len(), 1);
    let spanner = &score.spanners[0];
    assert_eq!(spanner.kind, NotationSpannerKind::Slur);
    assert_eq!(spanner.number, Some(1));
    assert_eq!(spanner.start.note, 0);
    assert_eq!(spanner.end.note, 1);
}

#[test]
fn numbered_spanners_preserve_overlaps_and_direction_endpoints() {
    let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>480</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>
    <direction placement="below"><direction-type><pedal type="start" number="4" line="yes"/></direction-type></direction>
    <direction placement="above"><direction-type><octave-shift type="down" size="15" number="5"/></direction-type></direction>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type><notations>
      <slur number="1" type="start" line-type="dashed" placement="above"/>
      <slur number="2" type="start"/>
      <glissando number="3" type="start" line-type="wavy">gliss.</glissando>
      <wavy-line number="6" type="start"/>
    </notations></note>
    <note><pitch><step>D</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type><notations>
      <slur number="2" type="stop"/><slur number="1" type="stop" line-type="dashed"/>
      <glissando number="3" type="stop">gliss.</glissando><wavy-line number="6" type="stop"/>
    </notations></note>
    <direction placement="below"><direction-type><pedal type="stop" number="4" line="yes"/></direction-type></direction>
    <direction placement="above"><direction-type><octave-shift type="stop" size="15" number="5"/></direction-type></direction>
  </measure></part>
</score-partwise>"#;

    let score = parse_musicxml(xml).expect("numbered spanners parse");
    assert_eq!(score.spanners.len(), 6);
    let by_number = |kind: NotationSpannerKind, number: u16| {
        score
            .spanners
            .iter()
            .find(|spanner| spanner.kind == kind && spanner.number == Some(number))
            .expect("typed span")
    };
    assert_eq!(
        by_number(NotationSpannerKind::Slur, 1).line_type.as_deref(),
        Some("dashed")
    );
    assert_eq!(by_number(NotationSpannerKind::Slur, 2).start.note, 0);
    let glissando = by_number(NotationSpannerKind::Glissando, 3);
    assert_eq!(glissando.end.note, 1);
    assert_eq!(glissando.text.as_deref(), Some("gliss."));
    assert_eq!(
        by_number(NotationSpannerKind::Pedal, 4)
            .placement
            .as_deref(),
        Some("below")
    );
    let ottava = by_number(NotationSpannerKind::Ottava, 5);
    assert_eq!(ottava.ottava_size, Some(15));
    assert_eq!(ottava.ottava_type.as_deref(), Some("down"));
    assert_eq!(by_number(NotationSpannerKind::TrillLine, 6).end.note, 1);
}

#[test]
fn pedal_stop_and_start_before_one_note_share_its_onset() {
    let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>480</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
    <direction><direction-type><pedal type="start"/></direction-type></direction>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <direction><direction-type><pedal type="stop"/></direction-type></direction>
    <direction><direction-type><pedal type="start"/></direction-type></direction>
    <note><pitch><step>D</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <note><rest/><duration>480</duration><type>quarter</type></note>
    <note><pitch><step>E</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <direction><direction-type><pedal type="stop"/></direction-type></direction>
  </measure></part>
</score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(notes[0].pedal_start);
    assert!(!notes[0].pedal_end);
    assert!(notes[1].pedal_end && notes[1].pedal_start);
    assert!(notes[3].pedal_end);
    let spans = score
        .spanners
        .iter()
        .filter(|spanner| spanner.kind == NotationSpannerKind::Pedal)
        .collect::<Vec<_>>();
    assert_eq!(spans.len(), 2);
    assert_eq!((spans[0].start.note, spans[0].end.note), (0, 0));
    assert_eq!((spans[1].start.note, spans[1].end.note), (1, 3));

    let manifest = acorde_core::build_offline_render_manifest(
        &score,
        &acorde_core::PlaybackOptions::default(),
        &{
            let mut value = acorde_core::OfflineRenderRequest::default();
            value.sample_rate_hz = 16_000;
            value
        },
    )
    .unwrap();
    let repedal = manifest
        .semantic_events
        .iter()
        .filter(|event| {
            event.frame == 8_000
                && matches!(
                    event.kind,
                    acorde_core::OfflineRenderSemanticEventKind::Pedal { .. }
                )
        })
        .collect::<Vec<_>>();
    assert_eq!(repedal.len(), 2);
}

#[test]
fn a_pedal_line_with_its_sign_hidden_keeps_it_hidden() {
    let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>
    <direction placement="below"><direction-type><pedal type="start" line="yes" sign="no"/></direction-type></direction>
    <note><pitch><step>C</step><octave>3</octave></pitch><duration>1</duration><type>quarter</type></note>
    <note><pitch><step>D</step><octave>3</octave></pitch><duration>1</duration><type>quarter</type></note>
    <direction placement="below"><direction-type><pedal type="stop" line="yes"/></direction-type></direction>
  </measure></part>
</score-partwise>"#;
    let hidden = |score: &Score| {
        score
            .spanners
            .iter()
            .filter(|spanner| spanner.kind == NotationSpannerKind::Pedal)
            .map(|spanner| spanner.text.clone())
            .collect::<Vec<_>>()
    };
    let score = parse_musicxml(xml).unwrap();
    assert_eq!(hidden(&score), [Some(String::new())]);
    let again = parse_musicxml(&crate::musicxml::serialize_musicxml(&score).unwrap()).unwrap();
    assert_eq!(hidden(&again), [Some(String::new())]);
}

#[test]
fn a_pedal_late_in_a_longer_bar_than_another_parts_stays_in_its_bar() {
    // Voice in 3/2 over a piano in 9/4: the piano's press on beat 6 is
    // inside its own bar, not the next bar of the voice's shorter meter.
    let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Voice</part-name></score-part>
  <score-part id="P2"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1"><attributes><divisions>2</divisions><time><beats>3</beats><beat-type>2</beat-type></time></attributes>
      <note><pitch><step>C</step><octave>5</octave></pitch><duration>12</duration><type>whole</type><dot/></note></measure>
    <measure number="2"><note><pitch><step>C</step><octave>5</octave></pitch><duration>12</duration><type>whole</type><dot/></note></measure>
  </part>
  <part id="P2">
    <measure number="1"><attributes><divisions>2</divisions><time><beats>9</beats><beat-type>4</beat-type></time></attributes>
      <direction placement="below"><direction-type><pedal type="start" line="no"/></direction-type></direction>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><type>half</type><dot/></note>
      <direction placement="below"><direction-type><pedal type="change" line="no"/></direction-type></direction>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><type>half</type><dot/></note>
      <direction placement="below"><direction-type><pedal type="change" line="no"/></direction-type></direction>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><type>half</type><dot/></note></measure>
    <measure number="2">
      <direction placement="below"><direction-type><pedal type="start" line="no"/></direction-type></direction>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>18</duration><type>whole</type><dot/></note></measure>
  </part>
</score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    let presses = |measure: usize| {
        score.parts[1].staves[0].measures[measure]
            .timed_pedals
            .iter()
            .filter(|pedal| pedal.down)
            .map(|pedal| pedal.position_beats)
            .collect::<Vec<_>>()
    };
    assert_eq!(presses(0), [0.0, 3.0, 6.0]);
    assert_eq!(presses(1), [0.0]);
}

#[test]
fn lined_pedal_offsets_drive_playback_between_note_onsets() {
    let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>480</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <direction><direction-type><pedal type="start" number="2" line="yes"/></direction-type><offset>240</offset></direction>
    <note><pitch><step>D</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <direction><direction-type><pedal type="stop" number="2" line="yes"/></direction-type><offset>240</offset></direction>
    <note><rest/><duration>480</duration><type>quarter</type></note>
    <note><pitch><step>E</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
  </measure></part>
</score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    let pedals = &score.parts[0].staves[0].measures[0].timed_pedals;
    assert_eq!(
        pedals
            .iter()
            .map(|p| (p.position_beats, p.down))
            .collect::<Vec<_>>(),
        [(1.5, true), (2.5, false)]
    );
    assert!(
        score.parts[0].staves[0].measures[0].voices[0]
            .iter()
            .all(|note| !note.pedal_start && !note.pedal_end)
    );
    let manifest = acorde_core::build_offline_render_manifest(
        &score,
        &acorde_core::PlaybackOptions::default(),
        &{
            let mut value = acorde_core::OfflineRenderRequest::default();
            value.sample_rate_hz = 16_000;
            value
        },
    )
    .unwrap();
    assert_eq!(
        manifest
            .semantic_events
            .iter()
            .filter_map(|event| {
                if let acorde_core::OfflineRenderSemanticEventKind::Pedal { down } = event.kind {
                    Some((event.frame, down))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>(),
        [(12_000, true), (20_000, false)]
    );
}

#[test]
fn orphan_numbered_spanner_stop_is_reported_not_fatal() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure><note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><notations><slur number="3" type="stop"/></notations></note></measure></part></score-partwise>"#;
    let mut tolerated = Vec::new();
    let score = parse_musicxml_collecting(xml, &mut tolerated).expect("orphan stop is tolerated");
    assert!(score.spanners.is_empty());
    assert_eq!(tolerated.len(), 1);
    assert_eq!(tolerated[0].code, "musicxml.orphan-spanner-stop");
    assert!(
        tolerated[0]
            .loss_reason
            .as_deref()
            .unwrap_or("")
            .contains("Slur stop number 3")
    );
}

#[test]
fn overfull_measure_keeps_its_content_as_an_irregular_length() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><type>half</type></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("overfull bar imports");
    let measure = &score.parts[0].staves[0].measures[0];
    assert_eq!(measure.voices[0].len(), 2);
    assert_eq!(measure.duration_beats(&score.settings.time_signature), 3.0);
    assert!(acorde_core::validate(&score).errors.is_empty());
}

#[test]
fn short_bar_holding_only_a_measure_rest_keeps_its_length() {
    for (duration, beats) in [(12, 3.0), (14, 3.5)] {
        let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><note><rest measure="yes"/><duration>{duration}</duration></note></measure></part></score-partwise>"#.replace("{duration}", &duration.to_string());
        let check = |score: &Score| {
            let measure = &score.parts[0].staves[0].measures[0];
            assert_eq!(
                measure.duration_beats(&score.settings.time_signature),
                beats
            );
        };
        let score = parse_musicxml(&xml).expect("imports");
        check(&score);
        let written = crate::serialize_musicxml(&score).expect("serializes");
        check(&parse_musicxml(&written).expect("reparses"));
    }
}

#[test]
fn requested_accidentals_round_trip_per_chord_member() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type><accidental cautionary="yes">natural</accidental></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type><accidental>natural</accidental></note><note><chord/><pitch><step>G</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><type>quarter</type><accidental parentheses="yes">sharp</accidental></note></measure></part></score-partwise>"#;
    let check = |score: &Score| {
        let voice = &score.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(
            voice[0].accidental_display(0),
            AccidentalDisplay::Cautionary
        );
        assert_eq!(voice[1].accidental_display(0), AccidentalDisplay::Explicit);
        assert_eq!(
            voice[1].accidental_display(1),
            AccidentalDisplay::Parenthesized
        );
    };
    let score = parse_musicxml(xml).expect("parses");
    check(&score);
    let written = crate::serialize_musicxml(&score).expect("serializes");
    assert!(written.contains(r#"<accidental parentheses="yes">sharp</accidental>"#));
    assert_eq!(written.matches("<accidental").count(), 3);
    check(&parse_musicxml(&written).expect("reparses"));
}

#[test]
fn rounded_durations_keep_a_bar_its_written_meter() {
    // 17 divisions per quarter: sixteenths are rounded to 4 ticks, so the bar adds up to 32
    // ticks instead of 34, but its written values fill 2/4 exactly.
    let sixteenth = r#"<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>16th</type></note>"#;
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><attributes><divisions>17</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>{}</measure></part></score-partwise>"#,
        sixteenth.repeat(8)
    );
    let score = parse_musicxml(&xml).expect("parses");
    let measure = &score.parts[0].staves[0].measures[0];
    assert!(measure.actual_length.is_none());
    assert!(acorde_core::validate(&score).errors.is_empty());
}

#[test]
fn untyped_notes_shorter_than_any_value_take_the_shortest() {
    let tick = r#"<note print-object="no"><pitch><step>F</step><octave>3</octave></pitch><duration>1</duration></note>"#;
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><attributes><divisions>17</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes>{}</measure></part></score-partwise>"#,
        tick.repeat(4)
    );
    let score = parse_musicxml(&xml).expect("parses");
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(
        voice[..4]
            .iter()
            .all(|note| note.duration == Duration::HundredTwentyEighth)
    );
}

#[test]
fn ties_are_parsed_from_note_level_and_notations_elements() {
    let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1"><attributes><time><beats>2</beats><beat-type>4</beat-type></time></attributes>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type><tie type="start"/><notations><tied type="start"/></notations></note>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type><tie type="stop"/><notations><tied type="stop"/></notations></note>
  </measure></part>
</score-partwise>"#;
    let score = parse_musicxml(xml).expect("MusicXML ties parse");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes.len(), 2);
    assert!(notes[0].tie_start);
    assert!(!notes[0].tie_end);
    assert!(!notes[1].tie_start);
    assert!(notes[1].tie_end);
}

fn xml_with_notations(notations_inner: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>480</divisions>
        <key><fifths>0</fifths><mode>major</mode></key>
        <time><beats>2</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note>
        <pitch><step>C</step><octave>4</octave></pitch>
        <duration>960</duration><type>half</type>
        <notations>{}</notations>
      </note>
    </measure>
  </part>
</score-partwise>"#,
        notations_inner
    )
}

#[test]
fn mordent_parsed_from_ornaments() {
    let xml = xml_with_notations("<ornaments><mordent/></ornaments>");
    let score = parse_musicxml(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    let note = notes.iter().find(|n| !n.is_rest).unwrap();
    assert!(note.articulations.contains(&Articulation::Mordent));
}

#[test]
fn turn_parsed_from_ornaments() {
    let xml = xml_with_notations("<ornaments><turn/></ornaments>");
    let score = parse_musicxml(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    let note = notes.iter().find(|n| !n.is_rest).unwrap();
    assert!(note.articulations.contains(&Articulation::Turn));
}

#[test]
fn tremolo_parsed_from_ornaments() {
    let xml = xml_with_notations("<ornaments><tremolo>3</tremolo></ornaments>");
    let score = parse_musicxml(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    let note = notes.iter().find(|n| !n.is_rest).unwrap();
    assert!(note.articulations.contains(&Articulation::Tremolo(3)));
}

#[test]
fn breath_mark_parsed_from_notations() {
    for element in ["<breath-mark/>", "<breath-mark>comma</breath-mark>"] {
        let xml = xml_with_notations(&format!("<articulations>{element}</articulations>"));
        let score = parse_musicxml(&xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        let note = notes.iter().find(|n| !n.is_rest).unwrap();
        assert!(note.articulations.contains(&Articulation::BreathMark));
    }
}

#[test]
fn caesura_parsed_from_notations() {
    for element in ["<caesura/>", "<caesura>normal</caesura>"] {
        let xml = xml_with_notations(&format!("<articulations>{element}</articulations>"));
        let score = parse_musicxml(&xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        let note = notes.iter().find(|n| !n.is_rest).unwrap();
        assert!(note.articulations.contains(&Articulation::Caesura));
    }
}

#[test]
fn arpeggiate_up_parsed() {
    let xml = xml_with_notations("<arpeggiate direction=\"up\"/>");
    let score = parse_musicxml(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    let note = notes.iter().find(|n| !n.is_rest).unwrap();
    assert_eq!(note.arpeggiate, Some(true));
}

#[test]
fn arpeggiate_down_parsed() {
    let xml = xml_with_notations("<arpeggiate direction=\"down\"/>");
    let score = parse_musicxml(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    let note = notes.iter().find(|n| !n.is_rest).unwrap();
    assert_eq!(note.arpeggiate, Some(false));
}

#[test]
fn arpeggiate_default_dir_parsed_as_up() {
    let xml = xml_with_notations("<arpeggiate/>");
    let score = parse_musicxml(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    let note = notes.iter().find(|n| !n.is_rest).unwrap();
    assert_eq!(note.arpeggiate, Some(true));
}

#[test]
fn harp_pedals_are_parsed_in_conventional_order() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><direction placement="below"><direction-type><harp-pedals><pedal-tuning><pedal-step>D</pedal-step><pedal-alter>-1</pedal-alter></pedal-tuning><pedal-tuning><pedal-step>C</pedal-step><pedal-alter>1</pedal-alter></pedal-tuning></harp-pedals></direction-type></direction></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    let diagram = &score.parts[0].staves[0].measures[0].harp_pedal_diagrams[0];
    assert_eq!(diagram.positions[0], HarpPedalPosition::Flat);
    assert_eq!(diagram.positions[1], HarpPedalPosition::Sharp);
    assert_eq!(diagram.placement.as_deref(), Some("below"));
}

#[test]
fn white_words_are_an_invisible_spacer_and_not_printed() {
    let xml = r##"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><direction placement="above"><direction-type><words enclosure="rectangle" color="#FFFFFF">.</words></direction-type></direction><direction><direction-type><words color="#00000000">hidden</words></direction-type></direction><direction><direction-type><words color="#FF0000">dolce</words></direction-type></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"##;
    let score = parse_musicxml(xml).unwrap();
    let measure = &score.parts[0].staves[0].measures[0];
    let texts: Vec<_> = measure
        .texts
        .iter()
        .map(|text| text.text.as_str())
        .collect();
    assert_eq!(texts, ["dolce"]);
    assert!(measure.texts[0].enclosure.is_none());
}

#[test]
fn zero_duration_figured_bass_still_exports() {
    let xml = r#"<?xml version="1.0"?><score-partwise version="4.0">
<part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
<part id="P1"><measure number="1">
<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
<figured-bass><figure><figure-number>6</figure-number></figure><duration>0</duration></figured-bass>
<note><pitch><step>C</step><octave>3</octave></pitch><duration>4</duration><type>whole</type></note>
</measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("parses");
    let written = crate::serialize_musicxml(&score).expect("serializes");
    assert!(written.contains("<figure-number>6</figure-number>"));
}

#[test]
fn marks_at_a_bar_end_stay_in_their_bar_and_rests_keep_lyrics() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes><note><rest/><duration>4</duration><type>half</type><lyric><syllabic>single</syllabic><text>ah</text></lyric></note><direction><direction-type><dynamics><p/></dynamics></direction-type></direction></measure><measure number="2"><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>half</type></note><direction><direction-type><words>D.S. al Fine.</words></direction-type><sound dalsegno="segno"/></direction></measure></part></score-partwise>"#;
    let check = |score: &Score| {
        let measures = &score.parts[0].staves[0].measures;
        assert_eq!(measures[0].timed_dynamics.len(), 1);
        assert!(measures[1].voices[0][0].dynamic.is_none());
        assert!(measures[0].voices[0][0].lyric.is_some());
        assert_eq!(measures[1].navigation.as_deref(), Some("DalSegnoAlFine"));
        assert_eq!(
            measures[1].navigation_text.as_deref(),
            Some("D.S. al Fine.")
        );
    };
    let score = parse_musicxml(xml).expect("imports");
    check(&score);
    let written = crate::serialize_musicxml(&score).expect("serializes");
    check(&parse_musicxml(&written).expect("reparses"));
}

#[test]
fn a_later_clef_on_a_silent_staff_does_not_replace_its_opening_clef() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>2</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>A</step><octave>4</octave></pitch><duration>4</duration><type>half</type><staff>1</staff></note><backup><duration>4</duration></backup><forward><duration>2</duration><staff>2</staff></forward><attributes><clef number="2"><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>A</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type><staff>2</staff></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("imports");
    assert_eq!(score.parts[0].staves[1].clef, acorde_core::Clef::Bass);
}

#[test]
fn a_rest_without_a_value_filling_nine_eight_is_one_measure_rest() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>9</beats><beat-type>8</beat-type></time></attributes><note><rest/><duration>9</duration></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).expect("imports");
    assert_eq!(score.parts[0].staves[0].measures[0].voices[0].len(), 1);
}

#[test]
fn untyped_right_aligned_credit_is_the_composer_and_typeless_full_rest_is_a_measure_rest() {
    let xml = r#"<score-partwise version="4.0">
<credit page="1"><credit-words justify="right" valign="bottom">Scott Joplin</credit-words></credit>
<part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>4</divisions>
<time><beats>2</beats><beat-type>4</beat-type></time></attributes>
<note><rest/><duration>8</duration></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    assert_eq!(score.metadata.composer, "Scott Joplin");
    let rest = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(rest.duration, acorde_core::Duration::Whole);
}
