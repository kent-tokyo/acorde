#![cfg(feature = "musicxml")]
//! Regressions for constructs from the unofficial MusicXML test suite (#508, #510).
//! The fixtures are self-authored reductions of those files.

use acorde_core::Score;
use acorde_io::{parse_musicxml, parse_musicxml_with_report, serialize_musicxml};

fn wrap(attributes: &str, notes: &str) -> String {
    format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>P</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>2</divisions>{attributes}</attributes>{notes}</measure></part></score-partwise>"
    )
}

fn note(step: &str, octave: u8, duration: u32, extra: &str) -> String {
    format!(
        "<note>{extra}<pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>{duration}</duration></note>"
    )
}

/// (staff, onset in beats, MIDI pitches) of every pitched event.
fn events(score: &Score) -> Vec<(usize, f64, Vec<i16>)> {
    let mut out = Vec::new();
    for (staff_index, staff) in score.parts[0].staves.iter().enumerate() {
        for measure in &staff.measures {
            for voice in &measure.voices {
                let mut onset = 0.0;
                for note in voice {
                    if !note.is_rest {
                        let pitches = note.pitches.iter().map(|pitch| pitch.to_midi()).collect();
                        out.push((staff_index, onset, pitches));
                    }
                    onset += note.beats();
                }
            }
        }
    }
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

#[test]
fn issue_508_chord_members_on_other_staves_keep_their_onset() {
    let staff = |n: u8| format!("<voice>1</voice><staff>{n}</staff>");
    let chord = |step: &str, octave: u8, n: u8| {
        format!(
            "<note><chord/><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration><voice>1</voice><staff>{n}</staff></note>"
        )
    };
    let head = |step: &str, octave: u8| {
        format!(
            "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration>{}</note>",
            staff(1)
        )
    };
    let mut notes = String::new();
    for _ in 0..2 {
        notes.push_str(&head("C", 5));
        notes.push_str(&chord("G", 4, 1));
        notes.push_str(&chord("E", 4, 2));
        notes.push_str(&chord("C", 4, 2));
        notes.push_str(&chord("G", 3, 3));
    }
    let xml = wrap(
        "<time><beats>2</beats><beat-type>4</beat-type></time><staves>3</staves>",
        &notes,
    );
    let report = parse_musicxml_with_report(&xml).expect("imports");
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "musicxml.chord-staff-mismatch")
    );
    let expected = vec![
        (0, 0.0, vec![72, 67]),
        (0, 1.0, vec![72, 67]),
        (1, 0.0, vec![64, 60]),
        (1, 1.0, vec![64, 60]),
        (2, 0.0, vec![55]),
        (2, 1.0, vec![55]),
    ];
    assert_eq!(events(&report.score), expected);
    let reparsed = parse_musicxml(&serialize_musicxml(&report.score).unwrap()).unwrap();
    assert_eq!(events(&reparsed), expected);
}

#[test]
fn issue_510_named_voices_import_and_join_their_chord() {
    let notes = [
        note("E", 5, 2, "").replace("</duration>", "</duration><voice>X</voice>"),
        note("C", 5, 2, "<chord/>").replace("</duration>", "</duration><voice>X</voice>"),
        note("A", 4, 2, "<chord/>").replace("</duration>", "</duration><voice>Y</voice>"),
        note("C", 5, 2, "").replace("</duration>", "</duration><voice>X</voice>"),
    ]
    .concat();
    let xml = wrap(
        "<time><beats>2</beats><beat-type>4</beat-type></time>",
        &notes,
    );
    let report = parse_musicxml_with_report(&xml).expect("named voices import");
    assert_eq!(
        events(&report.score),
        vec![(0, 0.0, vec![76, 72, 69]), (0, 1.0, vec![72])]
    );
    let named: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.code == "musicxml.named-voice")
        .filter_map(|d| d.preserved_value.as_deref())
        .collect();
    assert_eq!(named, ["X", "Y"]);
    assert!(
        !report
            .diagnostics
            .iter()
            .any(|d| d.code == "musicxml.invalid-numeric-value")
    );
    let reparsed = parse_musicxml(&serialize_musicxml(&report.score).unwrap()).unwrap();
    assert_eq!(events(&reparsed), events(&report.score));
}

#[test]
fn issue_510_composite_and_multiple_time_signatures_keep_measure_length() {
    // 3+2/8 and 3/8 + 2/8 + 3/4 both import as one meter of the same length.
    for (time, expected, eighths) in [
        (
            "<time><beats>3+2</beats><beat-type>8</beat-type></time>",
            (5, 8),
            5,
        ),
        (
            "<time><beats>3</beats><beat-type>8</beat-type><beats>2</beats><beat-type>8</beat-type><beats>3</beats><beat-type>4</beat-type></time>",
            (11, 8),
            11,
        ),
    ] {
        let notes = note("C", 4, 1, "").repeat(eighths);
        let xml = wrap(time, &notes);
        let report = parse_musicxml_with_report(&xml).expect("composite meter imports");
        let measure = &report.score.parts[0].staves[0].measures[0];
        let meter = measure
            .time_sig
            .clone()
            .unwrap_or(report.score.settings.time_signature.clone());
        assert_eq!((meter.numerator, meter.denominator), expected, "{time}");
        assert_eq!(measure.voices[0].len(), eighths);
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "musicxml.composite-time-signature")
        );
    }
}

fn tuplet_note(kind: &str, duration: u32, actual: u8, normal: u8) -> String {
    bracketed_tuplet_note(kind, duration, actual, normal, &[])
}

fn bracketed_tuplet_note(
    kind: &str,
    duration: u32,
    actual: u8,
    normal: u8,
    brackets: &[(&str, u8)],
) -> String {
    let notations: String = brackets
        .iter()
        .map(|(kind, number)| format!("<tuplet type=\"{kind}\" number=\"{number}\"/>"))
        .collect();
    format!(
        "<note><pitch><step>B</step><octave>4</octave></pitch><duration>{duration}</duration><voice>1</voice><type>{kind}</type><time-modification><actual-notes>{actual}</actual-notes><normal-notes>{normal}</normal-notes></time-modification><notations>{notations}</notations></note>"
    )
}

fn voice_beats(score: &Score) -> Vec<f64> {
    score.parts[0].staves[0].measures[0].voices[0]
        .iter()
        .map(|note| note.beats())
        .collect()
}

fn assert_beats(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!((a - e).abs() < 1e-12, "note {index}: {a} != {e}");
    }
}

#[test]
fn issue_509_nested_tuplet_keeps_the_duration_it_sounds() {
    // A 5:2 group of sixteenths inside a 3:2 group writes only the combined 15:4 ratio,
    // which disagrees with its <duration> (4 of 30 divisions = 2/15 of a quarter).
    let inner = |first: &[(&str, u8)], last: &[(&str, u8)]| {
        let mut group = bracketed_tuplet_note("16th", 4, 15, 4, first);
        group.push_str(&tuplet_note("16th", 4, 15, 4).repeat(3));
        group.push_str(&bracketed_tuplet_note("16th", 4, 15, 4, last));
        group
    };
    let outer = tuplet_note("eighth", 10, 3, 2).repeat(2);
    let first = inner(&[("start", 1), ("start", 2)], &[("stop", 2)]);
    let second = inner(&[("start", 2)], &[("stop", 1), ("stop", 2)]);
    let xml = format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>P</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>30</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>{first}{outer}{second}</measure></part></score-partwise>"
    );
    let score = parse_musicxml(&xml).expect("imports");
    let mut expected = vec![2.0 / 15.0; 5];
    expected.extend([1.0 / 3.0; 2]);
    expected.extend([2.0 / 15.0; 5]);
    assert_beats(&voice_beats(&score), &expected);
    // The sounding ratio comes from <duration>; its number already matches the written one.
    let first = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(
        first
            .tuplet
            .as_ref()
            .map(|t| (t.actual_notes, t.normal_notes)),
        Some((15, 8))
    );
    assert_eq!(
        first.tuplet_display.as_ref().map(|d| d.number),
        Some(acorde_core::TupletNumberDisplay::Actual)
    );
    let reparsed = parse_musicxml(&serialize_musicxml(&score).unwrap()).unwrap();
    assert_beats(&voice_beats(&reparsed), &expected);
}

#[test]
fn nested_tuplet_with_rounded_dotted_duration_prints_its_written_number() {
    // Ravel, "Oiseaux tristes" m. 13: a double-dotted 32nd inside two 3:2 brackets writes
    // one 3:2 level, and its rounded <duration> implies 105:47. The group still reads "3".
    let note = |duration: u32, brackets: &str| {
        format!(
            "<note><pitch><step>B</step><octave>4</octave></pitch><duration>{duration}</duration><voice>1</voice><type>32nd</type><dot/><dot/><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><notations>{brackets}</notations></note>"
        )
    };
    let first = note(
        47,
        "<tuplet type=\"start\" number=\"1\"/><tuplet type=\"start\" number=\"2\"/>",
    );
    let second = note(
        47,
        "<tuplet type=\"stop\" number=\"2\"/><tuplet type=\"stop\" number=\"1\"/>",
    );
    let xml = format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>P</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>480</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>{first}{second}</measure></part></score-partwise>"
    );
    let score = parse_musicxml(&xml).expect("imports");
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(
        note.tuplet
            .as_ref()
            .map(|t| (t.actual_notes, t.normal_notes)),
        Some((105, 47))
    );
    assert_eq!(
        note.tuplet_display.as_ref().map(|d| d.number),
        Some(acorde_core::TupletNumberDisplay::Written(3))
    );
    let reparsed = parse_musicxml(&serialize_musicxml(&score).unwrap()).unwrap();
    assert_eq!(
        reparsed.parts[0].staves[0].measures[0].voices[0][0]
            .tuplet_display
            .as_ref()
            .map(|d| d.number),
        Some(acorde_core::TupletNumberDisplay::Written(3))
    );
}

#[test]
fn authored_tuplet_actual_number_is_printed_and_round_trips() {
    // <tuplet-actual><tuplet-number> prints a number other than the ratio's.
    let notes: String = (0..3)
        .map(|index| {
            let tuplet = match index {
                0 => "<tuplet type=\"start\"><tuplet-actual><tuplet-number>6</tuplet-number></tuplet-actual></tuplet>",
                2 => "<tuplet type=\"stop\"/>",
                _ => "",
            };
            format!(
                "<note><pitch><step>B</step><octave>4</octave></pitch><duration>160</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><notations>{tuplet}</notations></note>"
            )
        })
        .collect();
    let xml = format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>P</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>240</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes>{notes}</measure></part></score-partwise>"
    );
    let score = parse_musicxml(&xml).expect("imports");
    let number = |score: &acorde_core::Score| {
        score.parts[0].staves[0].measures[0].voices[0][0]
            .tuplet_display
            .as_ref()
            .map(|d| d.number)
    };
    assert_eq!(
        number(&score),
        Some(acorde_core::TupletNumberDisplay::Written(6))
    );
    let reparsed = parse_musicxml(&serialize_musicxml(&score).unwrap()).unwrap();
    assert_eq!(
        number(&reparsed),
        Some(acorde_core::TupletNumberDisplay::Written(6))
    );
}

#[test]
fn issue_509_single_tuplet_level_keeps_its_written_ratio() {
    // Outside nested brackets the written ratio stays, even if <duration> disagrees.
    let xml = wrap(
        "<time><beats>2</beats><beat-type>4</beat-type></time>",
        &tuplet_note("eighth", 2, 3, 2),
    );
    let score = parse_musicxml(&xml).expect("imports");
    let tuplet = score.parts[0].staves[0].measures[0].voices[0][0]
        .tuplet
        .clone()
        .expect("tuplet");
    assert_eq!((tuplet.actual_notes, tuplet.normal_notes), (3, 2));
}

#[test]
fn issue_509_unusual_tuplet_ratio_survives_rounded_export_divisions() {
    // 17 eighths in the time of 3 last 3/34 of a quarter, which 480 divisions round.
    let notes = tuplet_note("eighth", 36, 17, 3).repeat(17);
    let xml = format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>P</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>408</divisions><time><beats>3</beats><beat-type>8</beat-type></time></attributes>{notes}</measure></part></score-partwise>"
    );
    let score = parse_musicxml(&xml).expect("imports");
    let expected = vec![3.0 / 34.0; 17];
    assert_beats(&voice_beats(&score), &expected);
    let reparsed = parse_musicxml(&serialize_musicxml(&score).unwrap()).unwrap();
    assert_beats(&voice_beats(&reparsed), &expected);
}

fn codes(xml: &str) -> Vec<(String, Option<String>)> {
    parse_musicxml_with_report(xml)
        .expect("imports")
        .diagnostics
        .into_iter()
        .map(|d| (d.code, d.preserved_value))
        .collect()
}

#[test]
fn issue_511_values_outside_the_model_are_named_in_diagnostics() {
    let marked = |notations: &str| {
        format!(
            "<note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><type>quarter</type><notations>{notations}</notations></note>"
        )
    };
    let notes = [
        marked("<articulations><detached-legato/><spiccato/><stress/><unstress/><soft-accent/></articulations>"),
        marked("<technical><harmonic><artificial/><touching-pitch/></harmonic></technical>"),
        "<direction><direction-type><dynamics><ppppp/></dynamics></direction-type></direction>".to_string(),
        "<direction><direction-type><dynamics><ffffff/></dynamics></direction-type></direction>".to_string(),
        "<direction><direction-type><dynamics><rf/></dynamics></direction-type></direction>".to_string(),
        "<note><unpitched/><duration>2</duration><type>quarter</type></note>".to_string(),
    ]
    .concat();
    let xml = wrap(
        "<time><beats>3</beats><beat-type>4</beat-type></time>",
        &notes,
    );
    let found = codes(&xml);
    for element in [
        "detached-legato",
        "spiccato",
        "stress",
        "unstress",
        "soft-accent",
        "artificial",
        "touching-pitch",
    ] {
        let code = format!("musicxml.unsupported-element.{element}");
        assert!(found.iter().any(|(c, _)| *c == code), "missing {code}");
    }
    for dynamic in ["ppppp", "ffffff", "rf"] {
        assert!(
            found.iter().any(|(c, v)| c == "musicxml.approximated-dynamic"
                && v.as_deref() == Some(dynamic)),
            "missing {dynamic}"
        );
    }
    assert!(
        found
            .iter()
            .any(|(c, _)| c == "musicxml.unpitched-default-position")
    );
    let score = parse_musicxml(&xml).unwrap();
    let unpitched = &score.parts[0].staves[0].measures[0].voices[0][2];
    assert!(unpitched.is_unpitched, "<unpitched/> stays unpitched");
}

#[test]
fn issue_511_maxima_and_mid_measure_key_changes_are_reported() {
    let maxima = wrap(
        "<time><beats>4</beats><beat-type>4</beat-type></time>",
        "<note><pitch><step>C</step><octave>5</octave></pitch><duration>64</duration><type>maxima</type></note>",
    );
    assert!(
        codes(&maxima)
            .iter()
            .any(|(c, v)| c == "musicxml.unsupported-note-type" && v.as_deref() == Some("maxima"))
    );
    let key = |mode: &str| {
        format!("<attributes><key><fifths>2</fifths><mode>{mode}</mode></key></attributes>")
    };
    let notes = format!(
        "{}{}{}",
        note("D", 4, 2, ""),
        key("dorian"),
        note("E", 4, 2, "")
    );
    let xml = wrap(
        "<key><fifths>2</fifths><mode>major</mode></key><time><beats>2</beats><beat-type>4</beat-type></time>",
        &notes,
    );
    let found = codes(&xml);
    assert_eq!(
        found
            .iter()
            .filter(|(c, _)| c == "musicxml.mid-measure-key")
            .count(),
        1
    );
}

#[test]
fn a_round_trip_adds_no_tempo_of_its_own() {
    let body = |sound: &str| {
        format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes>{sound}<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#
        )
    };
    let round_trip =
        |sound: &str| serialize_musicxml(&parse_musicxml(&body(sound)).unwrap()).unwrap();
    assert!(!round_trip("").contains("tempo="));
    assert!(round_trip(r#"<sound tempo="120"/>"#).contains(r#"<sound tempo="120"/>"#));
    assert!(round_trip(r#"<sound tempo="90"/>"#).contains(r#"<sound tempo="90"/>"#));
    // With children, as scores with a swing setting write it.
    assert!(
        round_trip(r#"<sound tempo="120"><swing><straight/></swing></sound>"#)
            .contains(r#"<sound tempo="120"/>"#)
    );
}

#[test]
fn a_long_bar_in_one_part_does_not_move_another_parts_dynamic() {
    // Part 2's first bar is longer than part 1's, so bar starts differ per part.
    let note = r#"<note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>"#;
    let attributes = r#"<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>"#;
    let pp =
        r#"<direction><direction-type><dynamics><pp/></dynamics></direction-type></direction>"#;
    let long = note.repeat(3);
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name></score-part><score-part id="P2"><part-name>B</part-name></score-part></part-list><part id="P1"><measure number="1">{attributes}{note}{note}{note}{note}</measure><measure number="2">{pp}{note}{note}{note}{note}</measure></part><part id="P2"><measure number="1">{attributes}{long}</measure><measure number="2">{note}</measure></part></score-partwise>"#
    );
    let score = parse_musicxml(&xml).unwrap();
    let measures = &score.parts[0].staves[0].measures;
    assert!(
        measures[0].voices[0]
            .iter()
            .all(|note| note.dynamic.is_none())
    );
    assert!(measures[1].voices[0][0].dynamic.is_some());
}
