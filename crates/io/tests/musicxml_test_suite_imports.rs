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
