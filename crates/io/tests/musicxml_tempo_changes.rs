//! Successive metronome marks inside one bar (the #617 material, a reduction of Debussy's
//! "Les collines d'Anacapri") keep each tempo at its position and with its decimal through
//! import, playback and MusicXML re-export.

use acorde_core::{PlaybackOptions, Score, TempoChange};

const NOTE: &str = r#"<note><pitch><step>E</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type></note>"#;

fn mark(bpm: u32, decimal: &str) -> String {
    let words = if decimal.is_empty() {
        String::new()
    } else {
        format!(r#"<direction-type><words font-weight="bold">{decimal}</words></direction-type>"#)
    };
    format!(
        r#"<direction placement="above"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome></direction-type>{words}<sound tempo="{bpm}{decimal}"/></direction>"#
    )
}

/// Two bars of 2/4 eighths; the first carries one metronome mark before each eighth.
fn score_xml(marks: [(u32, &str); 4]) -> String {
    let bar: String = marks
        .iter()
        .map(|(bpm, decimal)| format!("{}{NOTE}", mark(*bpm, decimal)))
        .collect();
    format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name></part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{bar}</measure><measure number="2">{NOTE}{NOTE}{NOTE}{NOTE}</measure></part></score-partwise>"#
    )
}

const ACCELERANDO: [(u32, &str); 4] = [(46, ".7"), (53, ".3"), (60, ""), (66, ".7")];
const STEADY: [(u32, &str); 4] = [(60, ""), (60, ""), (60, ""), (60, "")];

/// Onset of every eighth, in seconds.
fn onsets(score: &Score) -> Vec<f64> {
    acorde_core::to_playback_events(score, &PlaybackOptions::default())
        .into_iter()
        .filter(|event| !event.is_metronome)
        .map(|event| event.time_secs)
        .collect()
}

fn roundtrip(score: &Score) -> (String, Score) {
    let xml = acorde_io::serialize_musicxml(score).unwrap();
    let again = acorde_io::parse_musicxml(&xml).unwrap();
    (xml, again)
}

fn assert_close(actual: f64, expected: f64, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "{what}: {actual:.6} s, expected {expected:.6} s"
    );
}

fn written_tempi(xml: &str) -> Vec<&str> {
    xml.match_indices(r#"<sound tempo=""#)
        .map(|(at, prefix)| {
            let rest = &xml[at + prefix.len()..];
            &rest[..rest.find('"').unwrap()]
        })
        .collect()
}

#[test]
fn successive_metronome_marks_play_each_tempo_from_its_own_eighth() {
    let score = acorde_io::parse_musicxml(&score_xml(ACCELERANDO)).unwrap();
    let bar = &score.parts[0].staves[0].measures[0];
    assert_eq!(bar.tempo, Some(47));
    assert_eq!(
        bar.tempo_changes,
        [
            TempoChange::new(0.0, 46.7),
            TempoChange::new(0.5, 53.3),
            TempoChange::new(1.0, 60.0),
            TempoChange::new(1.5, 66.7),
        ]
    );

    // Each eighth lasts half a beat at its own mark; bar 2 continues at 66.7.
    let eighth = |bpm: f64| 0.5 * 60.0 / bpm;
    let mut expected = vec![0.0];
    for bpm in [46.7, 53.3, 60.0, 66.7, 66.7, 66.7, 66.7] {
        expected.push(expected.last().unwrap() + eighth(bpm));
    }
    let bar_two = expected[4];
    // Rounded as reported against the #617 material: 2.155 s, not 1.791 s at 67 BPM.
    assert!((bar_two - 2.155).abs() < 5e-4, "{bar_two}");

    let played = onsets(&score);
    assert_eq!(played.len(), 8);
    for (index, (actual, expected)) in played.iter().zip(&expected).enumerate() {
        assert_close(*actual, *expected, &format!("eighth {index}"));
    }
    let position =
        acorde_core::compute_playback_position(&score, &PlaybackOptions::default(), bar_two - 1e-6)
            .unwrap();
    assert_eq!(position.measure_index, 0);
    let position =
        acorde_core::compute_playback_position(&score, &PlaybackOptions::default(), bar_two + 1e-6)
            .unwrap();
    assert_eq!(position.measure_index, 1);

    // Re-export keeps all four playback tempi, with their decimals, at their eighths.
    let (xml, again) = roundtrip(&score);
    assert_eq!(written_tempi(&xml), ["46.7", "53.3", "60", "66.7"], "{xml}");
    let bar_again = &again.parts[0].staves[0].measures[0];
    assert_eq!(bar_again.tempo, Some(47));
    assert_eq!(bar_again.tempo_changes, bar.tempo_changes);
    for (index, (actual, expected)) in onsets(&again).iter().zip(&expected).enumerate() {
        assert_close(*actual, *expected, &format!("re-imported eighth {index}"));
    }
    // The printed range from #617 survives as well.
    assert_eq!(
        bar_again
            .texts
            .iter()
            .filter_map(|text| text.metronome.as_ref().map(|mark| mark.per_minute))
            .collect::<Vec<_>>(),
        [53, 60, 66]
    );
}

#[test]
fn a_steady_sixty_still_starts_bar_two_after_two_seconds() {
    let score = acorde_io::parse_musicxml(&score_xml(STEADY)).unwrap();
    assert_close(onsets(&score)[4], 2.0, "bar 2");
    let (xml, again) = roundtrip(&score);
    assert!(
        written_tempi(&xml).iter().all(|tempo| *tempo == "60"),
        "{xml}"
    );
    assert_close(onsets(&again)[4], 2.0, "re-imported bar 2");
}

#[test]
fn editing_the_bar_tempo_overrides_a_stale_source_decimal() {
    let mut score = acorde_io::parse_musicxml(&score_xml(ACCELERANDO)).unwrap();
    score.parts[0].staves[0].measures[0].tempo = Some(120);
    // The first eighth now plays at the edited 120, the later marks still step in.
    assert_close(onsets(&score)[1], 0.25, "first eighth at 120");
    let (xml, _) = roundtrip(&score);
    assert_eq!(written_tempi(&xml), ["120", "53.3", "60", "66.7"], "{xml}");
}

#[test]
fn a_later_tempo_without_a_mark_keeps_its_place_through_export() {
    // A bare `<sound tempo>` halfway through bar 1 (no visible text).
    let bare =
        r#"<direction><direction-type><words/></direction-type><sound tempo="120"/></direction>"#;
    let xml = score_xml(STEADY);
    let marks: Vec<_> = xml.match_indices(&mark(60, "")).map(|(at, _)| at).collect();
    let len = mark(60, "").len();
    let xml = format!(
        "{}{}{}{}{}",
        &xml[..marks[1]],
        &xml[marks[1] + len..marks[2]],
        bare,
        &xml[marks[2] + len..marks[3]],
        &xml[marks[3] + len..]
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let bar = &score.parts[0].staves[0].measures[0];
    assert_eq!(bar.tempo, Some(60));
    assert_eq!(bar.tempo_changes, [TempoChange::new(1.0, 120.0)]);
    // 1 beat at 60, then 1 beat at 120.
    assert_close(onsets(&score)[4], 1.5, "bar 2");
    let (_, again) = roundtrip(&score);
    assert_eq!(
        again.parts[0].staves[0].measures[0].tempo_changes,
        bar.tempo_changes
    );
    assert_close(onsets(&again)[4], 1.5, "re-imported bar 2");
}
