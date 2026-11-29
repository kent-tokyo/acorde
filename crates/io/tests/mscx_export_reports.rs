//! MSCX export reports score data its subset cannot write: reusable chord definitions and
//! figured-bass groups placed anywhere but one unextended group at the bar start, and channel
//! switches that do not fall on the voice timeline.
#![cfg(feature = "mscz")]

use acorde_core::{Duration, FiguredBassGroup, Note, Pitch, Score, Step};

fn bars(count: usize) -> Score {
    let mut score = Score::new("report", 120, 4, 4, 0, count as _);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    }
    score
}

fn reported(score: &Score, path: &str) -> Option<String> {
    acorde_io::serialize_mscx_with_report(score)
        .unwrap()
        .diagnostics
        .into_iter()
        .find(|d| d.source_location.as_deref() == Some(path))
        .and_then(|d| d.preserved_value)
}

#[test]
fn chord_definitions_are_reported_with_their_count() {
    let mut score = bars(1);
    assert_eq!(reported(&score, "/score/chord-definitions"), None);
    score.chord_definitions = serde_json::from_value(serde_json::json!([
        {"id": "a", "label": "C"},
        {"id": "b", "label": "G7"},
    ]))
    .unwrap();
    assert_eq!(
        reported(&score, "/score/chord-definitions").as_deref(),
        Some("2")
    );
}

#[test]
fn figured_bass_groups_mscx_cannot_place_are_reported_per_bar() {
    let group = |position: f64, voice: usize, duration: Option<f64>| {
        serde_json::from_value::<FiguredBassGroup>(serde_json::json!({
            "voice": voice,
            "position_beats": position,
            "duration_beats": duration,
            "figures": [{"number": "6", "alter": null, "prefix": null, "suffix": null, "extender": false}],
            "extend_types": [null],
        }))
        .unwrap()
    };
    let layouts = vec![
        vec![group(0.0, 0, None)],
        vec![group(1.0, 0, None)],
        vec![group(0.0, 1, None)],
        vec![group(0.0, 0, Some(2.0))],
    ];
    let mut score = bars(layouts.len());
    for (measure, groups) in score.parts[0].staves[0].measures.iter_mut().zip(layouts) {
        measure.figured_bass = groups[0].figures.clone();
        measure.figured_bass_groups = groups;
    }
    assert_eq!(
        reported(&score, "/score/part/1/figured-bass-groups").as_deref(),
        Some("3")
    );
}

#[test]
fn channel_switches_off_the_voice_timeline_are_reported() {
    let switch = |voice: usize, position_beats: f64| {
        serde_json::from_value::<acorde_core::VoiceChannelSwitch>(serde_json::json!({
            "voice": voice,
            "position_beats": position_beats,
            "channel_name": "pizz",
        }))
        .unwrap()
    };
    let path = "/score/part/1/staff/1/measure/1/channel-switch";
    let mut score = bars(1);
    score.parts[0].staves[0].measures[0].voices[0] = (0..4)
        .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
        .collect();
    for (switch, expected) in [
        (switch(0, 0.0), None),
        (switch(0, 2.0), None),
        (switch(0, 9.0), Some("voice=0,beat=9,name=pizz")),
        (switch(1, 2.0), Some("voice=1,beat=2,name=pizz")),
    ] {
        score.parts[0].staves[0].measures[0].channel_switches = vec![switch];
        assert_eq!(reported(&score, path).as_deref(), expected);
    }
}
