use super::*;
use acorde_core::{
    Command, Duration, NotationSpanner, NotationSpannerKind, Note, NoteAddr, Pitch,
    RemoveSpannerCmd, Score, ScoreEngine, Step, TupletInfo,
};

#[test]
fn serialize_default_score_produces_xml() {
    let score = Score::default();
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<score-partwise"));
    assert!(xml.contains("</score-partwise>"));
    assert!(xml.contains("Untitled Score"));
}

#[test]
fn rest_note_serialized_correctly() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<rest/>"));
}

#[test]
fn typed_numbered_spanners_serialize_without_legacy_duplicates() {
    let mut score = Score::new("Spans", 120, 2, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    let start = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let end = NoteAddr {
        note: 1,
        ..start.clone()
    };
    score.spanners = vec![
        {
            let mut value = NotationSpanner::new(
                "slur-2".to_string(),
                NotationSpannerKind::Slur,
                start.clone(),
                end.clone(),
            );
            value.number = Some(2);
            value.line_type = Some("dashed".to_string());
            value.placement = Some("above".to_string());
            value
        },
        {
            let mut value = NotationSpanner::new(
                "gliss-3".to_string(),
                NotationSpannerKind::Glissando,
                start,
                end,
            );
            value.number = Some(3);
            value.line_type = Some("wavy".to_string());
            value.text = Some("gliss.".to_string());
            value.placement = Some("below".to_string());
            value
        },
        {
            let mut value = NotationSpanner::new(
                "slur-7".to_string(),
                NotationSpannerKind::Slur,
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 0,
                },
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 1,
                },
            );
            value.number = Some(7);
            value.placement = Some("below".to_string());
            value
        },
        {
            let mut value = NotationSpanner::new(
                "pedal-4".to_string(),
                NotationSpannerKind::Pedal,
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 0,
                },
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 1,
                },
            );
            value.number = Some(4);
            value.line_type = Some("yes".to_string());
            value.placement = Some("below".to_string());
            value
        },
        {
            let mut value = NotationSpanner::new(
                "ottava-5".to_string(),
                NotationSpannerKind::Ottava,
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 0,
                },
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 1,
                },
            );
            value.number = Some(5);
            value.placement = Some("above".to_string());
            value.ottava_size = Some(15);
            value.ottava_type = Some("down".to_string());
            value
        },
    ];

    let xml = serialize_musicxml(&score).expect("serializes typed spanners");
    assert_eq!(xml.matches("<slur number=\"2\"").count(), 2);
    assert_eq!(xml.matches("<slur number=\"7\"").count(), 2);
    assert_eq!(xml.matches("<glissando number=\"3\"").count(), 2);
    assert_eq!(xml.matches("<pedal type=").count(), 2);
    assert!(xml.contains("<octave-shift type=\"down\" size=\"15\" number=\"5\""));
    assert!(!xml.contains("<slur number=\"1\""));
    let reparsed = crate::parse_musicxml(&xml).expect("reparses typed spanners");
    assert_eq!(reparsed.spanners.len(), 5);
    assert!(
        reparsed
            .spanners
            .iter()
            .any(|spanner| spanner.kind == NotationSpannerKind::Slur && spanner.number == Some(2))
    );
    assert!(
        reparsed
            .spanners
            .iter()
            .any(|spanner| spanner.kind == NotationSpannerKind::Slur && spanner.number == Some(7))
    );
    assert!(reparsed.spanners.iter().any(|spanner| {
        spanner.kind == NotationSpannerKind::Glissando && spanner.number == Some(3)
    }));
    assert!(reparsed.spanners.iter().any(|spanner| {
        spanner.kind == NotationSpannerKind::Pedal && spanner.number == Some(4)
    }));
    assert!(reparsed.spanners.iter().any(|spanner| {
        spanner.kind == NotationSpannerKind::Ottava
            && spanner.number == Some(5)
            && spanner.ottava_type.as_deref() == Some("down")
    }));
}

#[test]
fn removing_a_typed_glissando_does_not_resurrect_legacy_endpoints() {
    let mut score = Score::new("Spans", 120, 2, 4, 0, 1);
    let mut start_note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    start_note.glissando_start = true;
    let mut end_note = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    end_note.glissando_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![start_note, end_note];
    let start = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    score.spanners.push({
        let mut value = NotationSpanner::new(
            "gliss-1",
            NotationSpannerKind::Glissando,
            start.clone(),
            NoteAddr { note: 1, ..start },
        );
        value.number = Some(1);
        value
    });
    let mut engine = ScoreEngine::new();
    engine.replace_score(score);
    engine
        .apply(Command::RemoveSpanner(RemoveSpannerCmd {
            id: "gliss-1".into(),
        }))
        .expect("remove typed glissando");
    let xml = serialize_musicxml(&engine.score).expect("serialize after removal");
    assert!(!xml.contains("<glissando"), "{xml}");
}

#[test]
fn typed_spanner_roundtrips_cross_measure_voice_and_staff_endpoints() {
    let mut score = Score::template(acorde_core::ScoreTemplate::Piano);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    score.parts[0].staves[1].measures[1].voices[1] =
        vec![Note::new(Pitch::new(Step::D, 3), Duration::Quarter)];
    score.spanners.push({
        let mut value = NotationSpanner::new(
            "cross-staff-gliss".to_string(),
            NotationSpannerKind::Glissando,
            NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 0,
            },
            NoteAddr {
                part: 0,
                staff: 1,
                measure: 1,
                voice: 1,
                note: 0,
            },
        );
        value.number = Some(9);
        value.line_type = Some("solid".to_string());
        value.text = Some("gliss.".to_string());
        value.placement = Some("above".to_string());
        value
    });

    let xml = serialize_musicxml(&score).expect("serializes cross-staff span");
    let reparsed = crate::parse_musicxml(&xml).expect("reparses cross-staff span");
    let span = reparsed
        .spanners
        .iter()
        .find(|span| span.number == Some(9))
        .expect("typed span");
    assert_eq!(span.start.measure, 0);
    assert_eq!(span.start.voice, 0);
    assert_eq!(span.start.staff, 0);
    assert_eq!(span.end.measure, 1);
    assert_eq!(span.end.voice, 1);
    assert_eq!(span.end.staff, 1);
}

#[test]
fn irregular_whole_rest_uses_valid_measure_rest_timing() {
    let mut score = Score::new("T", 120, 3, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![Note::rest(Duration::Whole)];

    let xml = serialize_musicxml(&score).expect("serializes");
    assert!(xml.contains("<rest measure=\"yes\"/>"));
    assert!(xml.contains("<duration>1440</duration>"));
    let restored = crate::parse_musicxml(&xml).expect("reparses");
    let rest = &restored.parts[0].staves[0].measures[0].voices[0][0];
    assert!(rest.is_rest);
    assert!(matches!(rest.duration, Duration::Whole));
    assert_eq!(rest.dot_count, 0);
}

#[test]
fn pitch_note_serialized_correctly() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::G, 4), Duration::Quarter)];
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<step>G</step>"));
    assert!(xml.contains("<octave>4</octave>"));
}

#[test]
fn corpus_schema_fixes_barline_ornament_degree_kind_and_unpitched() {
    let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Drums</part-name><score-instrument id="P1-I36"><instrument-name>Bass Drum</instrument-name></score-instrument><midi-instrument id="P1-I36"><midi-unpitched>36</midi-unpitched></midi-instrument></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><harmony><root><root-step>C</root-step></root><kind>minor-major</kind><degree><degree-value>9</degree-value><degree-alter>0</degree-alter><degree-type>add</degree-type></degree></harmony><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type><notations><ornaments><trill-mark/><wavy-line type="start"/></ornaments><articulations><breath-mark/></articulations></notations></note><barline location="right"><bar-style>light-heavy</bar-style><ending number="1" type="stop"/><repeat direction="backward"/></barline></measure></part></score-partwise>"#;
    let score = super::super::parser::parse_musicxml(xml).expect("parses");
    // MusicXML's 1-based key 36 is GM key 35.
    assert_eq!(
        score.parts[0].percussion_instruments[0].midi_unpitched,
        Some(35)
    );
    let out = serialize_musicxml(&score).expect("serializes");
    let ending = out.find("<ending number=\"1\" type=\"stop\"/>");
    let repeat = out.find("<repeat direction=\"backward\"/>");
    assert!(
        ending.is_some() && repeat.is_some() && ending < repeat,
        "{out}"
    );
    assert!(out.contains("<ornaments><wavy-line"));
    assert!(out.contains("<articulations>\n            <breath-mark/>"));
    assert!(out.contains("<kind>major-minor</kind>"));
    assert!(out.contains("<degree-alter>0</degree-alter>"));
    assert!(out.contains("<midi-instrument id=\"P1-I36\"><midi-unpitched>36</midi-unpitched>"));
    let restored = super::super::parser::parse_musicxml(&out).expect("reparses");
    assert_eq!(
        restored.parts[0].percussion_instruments[0].midi_unpitched,
        Some(35)
    );
}

#[test]
fn note_children_follow_musicxml_schema_order() {
    let mut score = Score::new("order", 120, 4, 4, 0, 1);
    score.parts[0].id = "0f8e-uuid-like".into();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [Step::C, Step::D, Step::E] {
        let mut note = Note::new(Pitch::new(step, 5), Duration::Eighth);
        note.tuplet = Some(TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        });
        voice.push(note);
    }
    voice[0].beam = BeamState::Begin;
    voice[1].beam = BeamState::Continue;
    voice[2].beam = BeamState::End;
    let mut chord = Note::new(Pitch::new(Step::C, 4), Duration::Half);
    chord.pitches.push(Pitch::new(Step::E, 4));
    chord.dot_count = 1;
    chord.tie_start = true;
    voice.push(chord);
    let xml = serialize_musicxml(&score).expect("serializes");
    assert!(xml.contains("<score-part id=\"P-0f8e-uuid-like\">"));
    assert!(xml.contains("<part id=\"P-0f8e-uuid-like\">"));
    let first = &xml[xml.find("<note").unwrap()..];
    let first = &first[..first.find("</note>").unwrap()];
    let order = [
        "<pitch>",
        "<duration>",
        "<voice>",
        "<type>",
        "<time-modification>",
        "<staff>",
        "<beam number=\"1\">begin</beam>",
        "<tuplet type=\"start\" bracket=\"yes\"/>",
    ];
    let positions = order
        .iter()
        .map(|tag| {
            first
                .find(tag)
                .unwrap_or_else(|| panic!("{tag} missing in {first}"))
        })
        .collect::<Vec<_>>();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "{first}"
    );
    // Chord members repeat the chord's dots and ties.
    let member = &xml[xml.find("<chord/>").unwrap()..];
    let member = &member[..member.find("</note>").unwrap()];
    assert!(member.contains("<dot/>"));
    assert!(member.contains("<tie type=\"start\"/>"));
    assert!(member.contains("<tied type=\"start\"/>"));
}

#[test]
fn auto_beaming_is_opt_in_for_display_exports() {
    let mut score = Score::new("beams", 120, 4, 4, 0, 1);
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [Step::C, Step::D, Step::E, Step::F] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Eighth));
    }
    let interchange = serialize_musicxml(&score).expect("interchange export");
    assert!(!interchange.contains("<beam "));
    let display = serialize_musicxml_with_auto_beams(&score).expect("display export");
    assert!(display.contains("<beam number=\"1\">begin</beam>"));
    assert!(display.contains("<beam number=\"1\">end</beam>"));

    score.parts[0].staves[0].measures[0].voices[0][1].explicit_unbeamed = true;
    let protected = serialize_musicxml_with_auto_beams(&score).expect("protected display export");
    assert!(!protected.contains("<beam "));
}

#[test]
fn time_modification_tuplet_serializes_and_parses() {
    let mut score = Score::new("T", 120, 2, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Eighth);
    note.tuplet = Some(TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let xml = serialize_musicxml(&score).expect("MusicXML tuplet serialize");
    assert!(xml.contains("<actual-notes>3</actual-notes>"));
    let restored =
        super::super::parser::parse_musicxml(&xml).expect("serialized MusicXML tuplet parse");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].tuplet,
        score.parts[0].staves[0].measures[0].voices[0][0].tuplet
    );
}

fn score_with_note(
    articulations: Vec<acorde_core::Articulation>,
    arpeggiate: Option<bool>,
) -> Score {
    let mut score = Score::new("T", 120, 2, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Half);
    note.articulations = articulations;
    note.arpeggiate = arpeggiate;
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    score
}

#[test]
fn mordent_serialized_in_ornaments() {
    use acorde_core::Articulation;
    let score = score_with_note(vec![Articulation::Mordent], None);
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<ornaments>"), "expected <ornaments> block");
    assert!(xml.contains("<mordent/>"), "expected <mordent/>");
}

#[test]
fn turn_serialized_in_ornaments() {
    use acorde_core::Articulation;
    let score = score_with_note(vec![Articulation::Turn], None);
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<turn/>"));
}

#[test]
fn tremolo_serialized_in_ornaments() {
    use acorde_core::Articulation;
    let score = score_with_note(vec![Articulation::Tremolo(3)], None);
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<tremolo>3</tremolo>"));
}

#[test]
fn breath_mark_serialized() {
    use acorde_core::Articulation;
    let score = score_with_note(vec![Articulation::BreathMark], None);
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<breath-mark/>"));
}

#[test]
fn caesura_serialized() {
    use acorde_core::Articulation;
    let score = score_with_note(vec![Articulation::Caesura], None);
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<caesura/>"));
}

#[test]
fn arpeggiate_up_serialized() {
    let score = score_with_note(vec![], Some(true));
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<arpeggiate direction=\"up\"/>"));
}

#[test]
fn arpeggiate_down_serialized() {
    let score = score_with_note(vec![], Some(false));
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<arpeggiate direction=\"down\"/>"));
}

#[test]
fn glissando_cross_staff_roundtrip() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::with_microtone(Step::C, 4, 0, 50), Duration::Quarter);
    note.glissando_start = true;
    note.tab_position = Some(acorde_core::TabPosition { string: 2, fret: 3 });
    note.cross_staff = Some(acorde_core::CrossStaff {
        target_staff: 1,
        target_voice: Some(0),
    });
    score.parts[0]
        .staves
        .push(acorde_core::Staff::new(acorde_core::Clef::Bass));
    // The voice sounds on its own staff first, then crosses: a voice written wholly on the
    // other staff imports as that staff's own notes instead.
    let home = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
    score.parts[0].staves[0].measures[0].voices[0] = vec![home, note];
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<staff>2</staff>"));
    assert!(xml.contains("<glissando number=\"1\" type=\"start\">"));
    let parsed = crate::musicxml::parser::parse_musicxml(&xml).unwrap();
    let parsed_note = &parsed.parts[0].staves[0].measures[0].voices[0][1];
    assert!(parsed_note.glissando_start);
    assert_eq!(
        parsed_note.cross_staff.as_ref().map(|c| c.target_staff),
        Some(1)
    );
    assert_eq!(parsed_note.pitches[0].microtone_cents, 50);
    assert_eq!(parsed_note.tab_position.as_ref().map(|p| p.fret), Some(3));
}

#[test]
fn harp_pedals_serialize_and_reparse() {
    let mut score = Score::new("Harp", 120, 4, 4, 0, 1);
    let mut diagram = acorde_core::HarpPedalDiagram::default();
    diagram.positions[0] = acorde_core::HarpPedalPosition::Flat;
    diagram.positions[6] = acorde_core::HarpPedalPosition::Sharp;
    diagram.placement = Some("below".into());
    score.parts[0].staves[0].measures[0]
        .harp_pedal_diagrams
        .push(diagram);

    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<harp-pedals>"));
    assert!(xml.contains("<pedal-step>D</pedal-step><pedal-alter>-1</pedal-alter>"));
    let parsed = crate::musicxml::parser::parse_musicxml(&xml).unwrap();
    let diagram = &parsed.parts[0].staves[0].measures[0].harp_pedal_diagrams[0];
    assert_eq!(diagram.positions[0], acorde_core::HarpPedalPosition::Flat);
    assert_eq!(diagram.positions[6], acorde_core::HarpPedalPosition::Sharp);
}

#[test]
fn three_beat_hidden_gap_keeps_its_length() {
    // A cross-staff voice leaves a three-beat gap on its home staff, held as a 4:3 whole rest.
    let mut score = Score::new("Gap", 120, 4, 4, 0, 1);
    let mut gap = Note::rest(Duration::Whole);
    gap.hidden = true;
    gap.tuplet = Some(TupletInfo {
        actual_notes: 4,
        normal_notes: 3,
    });
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![gap, Note::new(Pitch::new(Step::A, 3), Duration::Quarter)];
    let xml = serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<duration>1440</duration>"), "{xml}");
    assert!(!xml.contains("<duration>1920</duration>"), "{xml}");
}

#[test]
fn pedal_change_and_resume_keep_their_types() {
    let note = |step: &str| {
        format!(
            "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>"
        )
    };
    let pedal = |kind: &str| {
        format!(
            "<direction><direction-type><pedal type=\"{kind}\" line=\"yes\"/></direction-type></direction>"
        )
    };
    let xml = format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>P</part-name></score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>{}{}{}{}{}{}{}{}</measure></part></score-partwise>",
        pedal("resume"),
        note("C"),
        note("D"),
        pedal("change"),
        note("E"),
        note("F"),
        pedal("stop"),
        "",
    );
    let score = super::super::parser::parse_musicxml(&xml).unwrap();
    let out = serialize_musicxml(&score).unwrap();
    let types: Vec<&str> = out
        .split("<pedal type=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert_eq!(types, ["resume", "change", "stop"], "{out}");
}

#[test]
fn septuplets_are_written_with_exact_durations() {
    use acorde_core::{Duration, Note, Pitch, Score, Step, TupletInfo};
    let mut score = Score::new("T", 120, 1, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Sixteenth);
    note.tuplet = Some(TupletInfo {
        actual_notes: 7,
        normal_notes: 4,
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![note; 7];
    let xml = crate::serialize_musicxml(&score).unwrap();
    assert!(xml.contains("<divisions>3360</divisions>"), "{xml}");
    assert_eq!(xml.matches("<duration>480</duration>").count(), 7, "{xml}");
    let restored = crate::parse_musicxml(&xml).unwrap();
    let beats: f64 = restored.parts[0].staves[0].measures[0].voices[0]
        .iter()
        .map(Note::beats)
        .sum();
    assert!((beats - 1.0).abs() < 1e-9);
}
