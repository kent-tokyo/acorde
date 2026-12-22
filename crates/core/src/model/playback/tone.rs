use super::PlaybackEvent;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Ticks per quarter note of [`to_tone_midi_json`].
const TONE_PPQ: f64 = 480.0;
/// The fixed tempo of [`to_tone_midi_json`].
const TONE_BPM: f64 = 120.0;

/// Arrange playback events as the JSON `@tonejs/midi` reads with `Midi.fromJSON`, one track
/// per part, channel and program.
///
/// Times keep the schedule's seconds: the header holds one fixed tempo of 120 and `ticks`
/// follow from the seconds, so written tempo changes are already part of each note's time
/// and the header does not repeat them.
pub fn to_tone_midi_json(events: &[PlaybackEvent]) -> Value {
    let ticks = |secs: f64| (secs * TONE_BPM / 60.0 * TONE_PPQ).round() as u64;
    let mut tracks = BTreeMap::<(usize, u8, u8), Vec<Value>>::new();
    for event in events {
        if event.duration_secs <= 0.0 {
            continue;
        }
        tracks
            .entry((event.part_index, event.channel, event.program))
            .or_default()
            .push(json!({
                "midi": event.pitch_midi,
                "time": event.time_secs,
                "duration": event.duration_secs,
                "ticks": ticks(event.time_secs),
                "durationTicks": ticks(event.time_secs + event.duration_secs)
                    - ticks(event.time_secs),
                "velocity": f64::from(event.velocity) / 127.0,
                "noteOffVelocity": 0.0,
            }));
    }
    let tracks: Vec<Value> = tracks
        .into_iter()
        .map(|((_, channel, program), notes)| {
            json!({
                "name": "",
                "channel": channel,
                "instrument": { "number": program },
                "notes": notes,
                "controlChanges": {},
                "pitchBends": [],
            })
        })
        .collect();
    json!({
        "header": {
            "name": "",
            "ppq": TONE_PPQ as u32,
            "tempos": [{ "bpm": TONE_BPM, "ticks": 0 }],
            "timeSignatures": [],
            "keySignatures": [],
            "meta": [],
        },
        "tracks": tracks,
    })
}
