//! Pickups and other bars that do not follow the meter keep their length through MEI.
#![cfg(feature = "mei")]

use acorde_core::{Duration, MeasureLength, Note, Pitch, Score, Step, to_playback_events};
use acorde_io::{parse_mei, serialize_mei, serialize_mei_with_report};

fn note(duration: Duration) -> Note {
    Note::new(Pitch::new(Step::C, 4), duration)
}

/// When each note sounds, in millionths of a quarter note, in time order.
fn onsets(score: &Score) -> Vec<(i64, u8)> {
    let mut onsets: Vec<_> = to_playback_events(score, &Default::default())
        .iter()
        .map(|event| ((event.time_beats * 1e6).round() as i64, event.pitch_midi))
        .collect();
    onsets.sort_unstable();
    onsets
}

/// Two bars of 3/4: the first lasts `beats` and holds `voice`, the second has one note.
fn score(beats: f64, voice: Vec<Note>) -> Score {
    let mut score = Score::new("pickup", 120, 3, 4, 0, 2);
    let bars = &mut score.parts[0].staves[0].measures;
    bars[0].actual_length = MeasureLength::from_beats(beats);
    bars[0].voices[0] = voice;
    bars[1].voices[0] = vec![note(Duration::Half)];
    score
}

fn losses(score: &Score) -> Vec<acorde_io::Diagnostic> {
    serialize_mei_with_report(score).unwrap().diagnostics
}

fn lengths(score: &Score) -> Vec<Option<f64>> {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .flat_map(|staff| &staff.measures)
        .map(|bar| bar.actual_length.and_then(|length| length.beats()))
        .collect()
}

#[test]
fn irregular_bars_round_trip() {
    for (beats, voice) in [
        (1.0, vec![note(Duration::Quarter)]),
        // Longer than the meter.
        (4.0, vec![note(Duration::Half), note(Duration::Half)]),
        // Notes that stop before the bar does.
        (2.0, vec![note(Duration::Eighth)]),
        // Bars of rest, one as long as the whole rest that stands for any bar.
        (1.5, vec![Note::rest(Duration::Whole)]),
        (4.0, vec![Note::rest(Duration::Whole)]),
        (1.0, vec![]),
    ] {
        let score = score(beats, voice);
        let mei = serialize_mei(&score).unwrap();
        assert_eq!(mei.matches("metcon=\"false\"").count(), 1, "{mei}");
        let back = parse_mei(&mei).unwrap();
        assert_eq!(lengths(&back), [Some(beats), None], "{mei}");
        assert_eq!(onsets(&back), onsets(&score));
        assert!(losses(&score).is_empty());
    }
}

#[test]
fn a_regular_bar_is_not_marked_and_an_unmarked_one_follows_the_meter() {
    // An unfinished bar is not a short one.
    let mut score = score(3.0, vec![note(Duration::Quarter)]);
    for length in [MeasureLength::from_beats(3.0), None] {
        score.parts[0].staves[0].measures[0].actual_length = length;
        let mei = serialize_mei(&score).unwrap();
        assert!(!mei.contains("metcon"));
        assert_eq!(lengths(&parse_mei(&mei).unwrap()), [None, None]);
    }
}

#[test]
fn a_resting_part_takes_the_length_of_the_sounding_one() {
    let mut score = score(1.0, vec![Note::rest(Duration::Whole)]);
    let mut second = score.parts[0].clone();
    second.staves[0].measures[0].voices[0] = vec![note(Duration::Quarter)];
    score.parts.push(second);
    let mei = serialize_mei(&score).unwrap();
    assert!(mei.contains("<mRest"));
    let back = parse_mei(&mei).unwrap();
    assert_eq!(lengths(&back), [Some(1.0), None, Some(1.0), None]);
}

#[test]
fn a_marked_bar_that_fills_the_meter_or_is_empty_has_no_length_of_its_own() {
    for content in [
        r#"<note pname="c" oct="4" dur="2" dots="1"/>"#,
        "<mRest/>",
        "",
    ] {
        let mei = serialize_mei(&score(3.0, vec![note(Duration::Half)])).unwrap();
        let start = mei.find("<layer n=\"1\">").unwrap() + "<layer n=\"1\">".len();
        let end = mei.find("</layer>").unwrap();
        let mei = format!("{}{content}{}", &mei[..start], &mei[end..]).replacen(
            "<measure n=\"1\"",
            "<measure n=\"1\" metcon=\"false\"",
            1,
        );
        assert!(mei.contains("metcon"));
        assert_eq!(lengths(&parse_mei(&mei).unwrap()), [None, None]);
    }
}

#[test]
fn a_length_the_content_contradicts_is_reported() {
    let score = score(1.0, vec![note(Duration::Half)]);
    let losses = losses(&score);
    assert_eq!(losses.len(), 1);
    assert_eq!(
        losses[0].source_location.as_deref(),
        Some("/score/measure/1/actual-length")
    );
}

#[cfg(feature = "musicxml")]
#[test]
fn aloha_oe_keeps_its_timing() {
    let score = acorde_io::parse_mxl(include_bytes!(
        "../../../tests/fixtures/openscore_lieder_aloha_oe.mxl"
    ))
    .unwrap();
    assert!(lengths(&score).iter().any(Option::is_some));
    let back = parse_mei(&serialize_mei(&score).unwrap()).unwrap();
    assert_eq!(lengths(&back), lengths(&score));
    assert_eq!(onsets(&back), onsets(&score));
}
