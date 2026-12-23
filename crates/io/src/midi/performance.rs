//! Performance MIDI: the realized playback schedule written as a Standard MIDI File.
//!
//! [`serialize_midi`](super::serialize_midi) keeps notation round-trip fidelity. This writer
//! instead writes what [`to_playback_events`](acorde_core::to_playback_events) plays, including
//! grace notes, ornaments, tremolo, arpeggiation, fermata holds and hairpin velocities, and turns
//! bends, slides, glissandi, vibrato, scoops, falls and microtones into pitch-bend messages using
//! [`realize_pitch_expressions`]. A note whose pitch moves while another note sounds on its
//! channel is moved to a free channel for its duration, so the bend does not detune the others.

use std::collections::BTreeMap;

use acorde_core::{
    OfflineRenderRequest, OfflineRenderSemanticEventKind, PitchExpression, PlaybackOptions,
    PlaybackRealizationProfile, Score, build_offline_render_manifest, realize_pitch_expressions,
};
use midly::{
    Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind,
    num::{u4, u7, u14, u15, u24, u28},
};

use crate::Error;

const PPQ: u16 = 480;
/// Pitch-bend range set on every pitched channel through RPN 0, in semitones.
pub const PERFORMANCE_BEND_RANGE_SEMITONES: u8 = 24;
/// Spacing of pitch-bend samples on a moving curve, in seconds.
const BEND_STEP_SECS: f64 = 0.01;
const MAX_BEND_SAMPLES_PER_NOTE: usize = 4_000;
const SAMPLE_RATE: u32 = 48_000;

// Order of events sharing a tick: releases, then bend resets, then setup, then attacks.
const KEY_OFF: u8 = 0;
const KEY_RESET: u8 = 1;
const KEY_SETUP: u8 = 2;
const KEY_ON: u8 = 3;

/// Options for [`serialize_performance_midi_with_options`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PerformanceMidiOptions {
    /// Playback policy. Its realization profile decides whether ornaments and arpeggios are
    /// played out as separate attacks.
    pub playback: PlaybackOptions,
}

impl Default for PerformanceMidiOptions {
    fn default() -> Self {
        let mut playback = PlaybackOptions::default();
        playback.realization_profile = PlaybackRealizationProfile::OrnamentArpeggioV2;
        Self { playback }
    }
}

/// Write the realized performance of `score` as a Standard MIDI File with default options
/// (ornaments and arpeggios played out).
pub fn serialize_performance_midi(score: &Score) -> Result<Vec<u8>, Error> {
    serialize_performance_midi_with_options(score, &PerformanceMidiOptions::default())
}

#[derive(Clone)]
struct Timed {
    tick: u64,
    key: u8,
    channel: u8,
    message: MidiMessage,
}

/// Monotone map from playback seconds to quarter-note ticks.
struct Clock {
    /// (seconds, beats) breakpoints, strictly increasing in both.
    points: Vec<(f64, f64)>,
}

impl Clock {
    fn new(mut pairs: Vec<(f64, f64)>, fallback_secs_per_beat: f64) -> Self {
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut points: Vec<(f64, f64)> = vec![(0.0, 0.0)];
        for (secs, beats) in pairs {
            if !secs.is_finite() || !beats.is_finite() {
                continue;
            }
            let (last_secs, last_beats) = *points.last().expect("origin");
            if secs > last_secs + 1e-6 && beats > last_beats + 1e-6 {
                points.push((secs, beats));
            }
        }
        if points.len() == 1 {
            points.push((fallback_secs_per_beat, 1.0));
        }
        Self { points }
    }

    fn beats(&self, secs: f64) -> f64 {
        let after = self.points.partition_point(|point| point.0 <= secs);
        let segment = after.clamp(1, self.points.len() - 1);
        let (s0, b0) = self.points[segment - 1];
        let (s1, b1) = self.points[segment];
        b0 + (secs - s0) * (b1 - b0) / (s1 - s0)
    }

    fn tick(&self, secs: f64) -> u64 {
        (self.beats(secs.max(0.0)) * f64::from(PPQ))
            .round()
            .max(0.0) as u64
    }

    /// Tempo changes as (tick, microseconds per quarter note).
    fn tempos(&self) -> Vec<(u64, u32)> {
        let mut tempos: Vec<(u64, u32)> = Vec::new();
        for pair in self.points.windows(2) {
            let (s0, b0) = pair[0];
            let (s1, b1) = pair[1];
            let micros = ((s1 - s0) / (b1 - b0) * 1e6)
                .round()
                .clamp(1.0, 16_777_215.0) as u32;
            let tick = (b0 * f64::from(PPQ)).round() as u64;
            if tempos
                .last()
                .is_none_or(|&(_, last)| last.abs_diff(micros) > 1)
            {
                tempos.push((tick, micros));
            }
        }
        tempos
    }
}

fn bend_value(cents: f64) -> u16 {
    let range = f64::from(PERFORMANCE_BEND_RANGE_SEMITONES) * 100.0;
    let value = 8192.0 + cents / range * 8192.0;
    value.round().clamp(0.0, 16_383.0) as u16
}

fn bend(channel: u8, tick: u64, key: u8, value: u16) -> Timed {
    Timed {
        tick,
        key,
        channel,
        message: MidiMessage::PitchBend {
            bend: midly::PitchBend(u14::from(value)),
        },
    }
}

fn controller(channel: u8, tick: u64, key: u8, number: u8, value: u8) -> Timed {
    Timed {
        tick,
        key,
        channel,
        message: MidiMessage::Controller {
            controller: u7::from(number.min(127)),
            value: u7::from(value.min(127)),
        },
    }
}

struct Note {
    part: usize,
    base_channel: u8,
    channel: u8,
    program: u8,
    pitch: u8,
    velocity: u8,
    start_secs: f64,
    duration_secs: f64,
    expression: PitchExpression,
    metronome: bool,
}

/// Write the realized performance of `score` as a Standard MIDI File.
///
/// - PPQ 480. Track 0 carries a tempo map that places every attack at its playback time, so
///   fermata holds, tempo ramps and swing stay audible while bars stay on the beat grid.
/// - One track per part, plus a metronome track when the options request clicks.
/// - Pitched channels get an RPN pitch-bend range of [`PERFORMANCE_BEND_RANGE_SEMITONES`].
pub fn serialize_performance_midi_with_options(
    score: &Score,
    options: &PerformanceMidiOptions,
) -> Result<Vec<u8>, Error> {
    let mut request = OfflineRenderRequest::default();
    request.sample_rate_hz = SAMPLE_RATE;
    let manifest = build_offline_render_manifest(score, &options.playback, &request)
        .map_err(|error| Error::Midi(format!("cannot schedule performance: {error}")))?;
    let expressions = realize_pitch_expressions(score, &manifest.events);
    let frame_secs = |frame: u64| frame as f64 / f64::from(SAMPLE_RATE);

    let mut notes: Vec<Note> = manifest
        .events
        .iter()
        .zip(expressions)
        .filter(|(event, _)| event.duration_secs > 0.0)
        .map(|(event, expression)| Note {
            part: event.part_index,
            base_channel: event.channel.min(15),
            channel: event.channel.min(15),
            program: event.program.min(127),
            pitch: event.pitch_midi.min(127),
            velocity: event.velocity.clamp(1, 127),
            start_secs: event.time_secs,
            duration_secs: event.duration_secs,
            expression: if event.channel == 9 {
                PitchExpression::default()
            } else {
                expression
            },
            metronome: event.is_metronome,
        })
        .collect();
    notes.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));

    let secs_per_beat = 60.0 / f64::from(score.settings.tempo_bpm.max(1));
    let clock = Clock::new(
        manifest
            .events
            .iter()
            .map(|event| (event.time_secs, event.time_beats))
            .collect(),
        secs_per_beat,
    );

    // Move notes that would share a moving pitch or a sounding key with another note.
    let base_channels: std::collections::BTreeSet<u8> =
        notes.iter().map(|note| note.base_channel).collect();
    let mut pool: Vec<(u8, f64)> = (0..16u8)
        .filter(|channel| *channel != 9 && !base_channels.contains(channel))
        .map(|channel| (channel, f64::NEG_INFINITY))
        .collect();
    let mut pool_owner: BTreeMap<u8, Vec<(usize, f64, f64)>> = BTreeMap::new();
    // Notes of each channel in onset order (`notes` is sorted), with the latest end
    // among the notes up to each, so an overlap search skips the finished ones.
    let mut busy: BTreeMap<u8, Vec<(f64, f64, usize, u8)>> = BTreeMap::new();
    for (index, note) in notes.iter().enumerate() {
        let channel = busy.entry(note.base_channel).or_default();
        let end = note.start_secs + note.duration_secs;
        let latest = channel.last().map_or(end, |last| end.max(last.1));
        channel.push((note.start_secs, latest, index, note.pitch));
    }
    for index in 0..notes.len() {
        let note = &notes[index];
        if note.base_channel == 9 {
            continue;
        }
        let start = note.start_secs;
        let end = start + note.duration_secs;
        let moving = !note.expression.is_flat();
        let channel = &busy[&note.base_channel];
        let first = channel.partition_point(|&(_, latest, ..)| latest <= start + 1e-9);
        let last = channel.partition_point(|&(s, ..)| s < end - 1e-9);
        let (mut overlapping, mut same_key, mut earlier_same_key) = (0, 0, false);
        for &(_, _, other, pitch) in channel.get(first..last).unwrap_or_default() {
            let other_note = &notes[other];
            if other_note.start_secs + other_note.duration_secs <= start + 1e-9 {
                continue;
            }
            overlapping += 1;
            if pitch == note.pitch {
                same_key += 1;
                earlier_same_key |= other < index && other_note.channel == other_note.base_channel;
            }
        }
        // Sharing a key is resolved for the later attack only.
        let later_same_key = same_key > 1 && earlier_same_key;
        // A flat note sharing time with a moving one stays; the moving one moves.
        let needs_own = (moving && overlapping > 1) || later_same_key;
        if !needs_own {
            continue;
        }
        if let Some(slot) = pool
            .iter_mut()
            .find(|(_, free_at)| *free_at <= start + 1e-9)
        {
            slot.1 = end;
            let channel = slot.0;
            pool_owner
                .entry(channel)
                .or_default()
                .push((note.part, start, end));
            notes[index].channel = channel;
        }
    }

    let mut parts: BTreeMap<usize, Vec<Timed>> = BTreeMap::new();
    let mut metronome: Vec<Timed> = Vec::new();
    let mut used_channels: std::collections::BTreeSet<u8> = std::collections::BTreeSet::new();
    let mut channel_program: BTreeMap<u8, u8> = BTreeMap::new();
    let mut channel_part: BTreeMap<u8, usize> = BTreeMap::new();
    for note in &notes {
        let target = if note.metronome {
            &mut metronome
        } else {
            parts.entry(note.part).or_default()
        };
        let start_tick = clock.tick(note.start_secs);
        let end_tick = clock
            .tick(note.start_secs + note.duration_secs)
            .max(start_tick + 1);
        let channel = note.channel;
        used_channels.insert(channel);
        if !note.metronome {
            channel_part.entry(note.base_channel).or_insert(note.part);
        }
        if channel != 9 && channel_program.get(&channel) != Some(&note.program) {
            channel_program.insert(channel, note.program);
            target.push(Timed {
                tick: start_tick,
                key: KEY_SETUP,
                channel,
                message: MidiMessage::ProgramChange {
                    program: u7::from(note.program),
                },
            });
        }
        if !note.expression.is_flat() {
            let mut times: Vec<f64> = note.expression.breakpoints(note.duration_secs).collect();
            let samples = ((note.duration_secs / BEND_STEP_SECS).ceil() as usize)
                .min(MAX_BEND_SAMPLES_PER_NOTE);
            times.extend((0..=samples).map(|step| step as f64 * BEND_STEP_SECS));
            times.retain(|time| *time >= 0.0 && *time < note.duration_secs);
            times.sort_by(f64::total_cmp);
            times.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            let mut last = None;
            for time in times {
                let value = bend_value(note.expression.cents_at(time));
                let tick = clock.tick(note.start_secs + time);
                if last == Some(value) {
                    continue;
                }
                last = Some(value);
                target.push(bend(channel, tick, KEY_SETUP, value));
            }
            target.push(bend(channel, end_tick, KEY_RESET, 8192));
        }
        target.push(Timed {
            tick: start_tick,
            key: KEY_ON,
            channel,
            message: MidiMessage::NoteOn {
                key: u7::from(note.pitch),
                vel: u7::from(note.velocity),
            },
        });
        target.push(Timed {
            tick: end_tick,
            key: KEY_OFF,
            channel,
            message: MidiMessage::NoteOff {
                key: u7::from(note.pitch),
                vel: u7::from(0),
            },
        });
    }

    // Pedal and authored controller streams.
    for action in &manifest.semantic_events {
        let secs = frame_secs(action.frame);
        let tick = clock.tick(secs);
        let part = action
            .source
            .as_ref()
            .map(|source| source.part)
            .or_else(|| action.measure.as_ref().map(|measure| measure.part));
        match &action.kind {
            OfflineRenderSemanticEventKind::Pedal { down } => {
                let Some(part) = part else { continue };
                let value = if *down { 127 } else { 0 };
                let mut channels: Vec<u8> = channel_part
                    .iter()
                    .filter(|(_, owner)| **owner == part)
                    .map(|(channel, _)| *channel)
                    .collect();
                for (channel, owners) in &pool_owner {
                    if owners
                        .iter()
                        .any(|(owner, start, end)| *owner == part && *start <= secs && secs < *end)
                    {
                        channels.push(*channel);
                    }
                }
                let target = parts.entry(part).or_default();
                for channel in channels {
                    target.push(controller(channel, tick, KEY_SETUP, 64, value));
                }
            }
            OfflineRenderSemanticEventKind::Controller {
                channel,
                controller: number,
                value,
            } => parts.entry(part.unwrap_or(0)).or_default().push(controller(
                (*channel).min(15),
                tick,
                KEY_SETUP,
                *number,
                *value,
            )),
            OfflineRenderSemanticEventKind::PitchBend { channel, value } => {
                let raw = (i32::from(*value) + 8192).clamp(0, 16_383) as u16;
                parts.entry(part.unwrap_or(0)).or_default().push(bend(
                    (*channel).min(15),
                    tick,
                    KEY_SETUP,
                    raw,
                ));
            }
            OfflineRenderSemanticEventKind::Aftertouch {
                channel,
                key: None,
                value,
            } => parts.entry(part.unwrap_or(0)).or_default().push(Timed {
                tick,
                key: KEY_SETUP,
                channel: (*channel).min(15),
                message: MidiMessage::ChannelAftertouch {
                    vel: u7::from((*value).min(127)),
                },
            }),
            OfflineRenderSemanticEventKind::Aftertouch {
                channel,
                key: Some(key),
                value,
            } => parts.entry(part.unwrap_or(0)).or_default().push(Timed {
                tick,
                key: KEY_SETUP,
                channel: (*channel).min(15),
                message: MidiMessage::Aftertouch {
                    key: u7::from((*key).min(127)),
                    vel: u7::from((*value).min(127)),
                },
            }),
            _ => {}
        }
    }

    // Bend range on every pitched channel that carries notes, at the very start.
    let setup_part = parts.keys().next().copied().unwrap_or(0);
    let mut setup = Vec::new();
    for &channel in used_channels.iter().filter(|channel| **channel != 9) {
        for (number, value) in [
            (101u8, 0u8),
            (100, 0),
            (6, PERFORMANCE_BEND_RANGE_SEMITONES),
            (38, 0),
            (101, 127),
            (100, 127),
        ] {
            setup.push(controller(channel, 0, KEY_RESET, number, value));
        }
    }
    parts.entry(setup_part).or_default().splice(0..0, setup);

    let header = Header::new(Format::Parallel, Timing::Metrical(u15::from(PPQ)));
    let mut smf = Smf::new(header);
    let mut meta: Vec<TrackEvent<'static>> = Vec::new();
    let mut prev = 0u64;
    let ts = &score.settings.time_signature;
    meta.push(TrackEvent {
        delta: u28::from(0),
        kind: TrackEventKind::Meta(MetaMessage::TimeSignature(
            ts.numerator.max(1),
            u8::try_from(ts.denominator.max(1).trailing_zeros()).unwrap_or(2),
            24,
            8,
        )),
    });
    for (tick, micros) in clock.tempos() {
        meta.push(TrackEvent {
            delta: delta(tick - prev)?,
            kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::from(micros))),
        });
        prev = tick;
    }
    meta.push(TrackEvent {
        delta: u28::from(0),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
    smf.tracks.push(meta);
    let names: Vec<String> = score.parts.iter().map(|part| part.name.clone()).collect();
    let mut name_storage: Vec<Vec<u8>> = Vec::new();
    let mut ordered: Vec<(Option<usize>, Vec<Timed>)> = parts
        .into_iter()
        .map(|(part, events)| (Some(part), events))
        .collect();
    if !metronome.is_empty() {
        ordered.push((None, metronome));
    }
    for (part, _) in &ordered {
        name_storage.push(
            part.and_then(|index| names.get(index).cloned())
                .unwrap_or_else(|| "Metronome".to_owned())
                .into_bytes(),
        );
    }
    for ((_, mut events), name) in ordered.into_iter().zip(name_storage.iter()) {
        events.sort_by_key(|event| (event.tick, event.key));
        let mut track: Vec<TrackEvent<'_>> = Vec::with_capacity(events.len() + 2);
        track.push(TrackEvent {
            delta: u28::from(0),
            kind: TrackEventKind::Meta(MetaMessage::TrackName(name)),
        });
        let mut prev = 0u64;
        for event in events {
            track.push(TrackEvent {
                delta: delta(event.tick - prev)?,
                kind: TrackEventKind::Midi {
                    channel: u4::from(event.channel),
                    message: event.message,
                },
            });
            prev = event.tick;
        }
        track.push(TrackEvent {
            delta: u28::from(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        smf.tracks.push(track);
    }
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes)
        .map_err(|error| Error::Midi(format!("cannot write MIDI: {error}")))?;
    Ok(bytes)
}

fn delta(ticks: u64) -> Result<u28, Error> {
    u32::try_from(ticks)
        .ok()
        .filter(|value| *value <= 0x0FFF_FFFF)
        .map(u28::from)
        .ok_or_else(|| Error::Midi("MIDI delta time exceeds the SMF limit".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Articulation, Duration, GuitarTechnique, Pitch, Step};

    #[derive(Debug, PartialEq)]
    enum Seen {
        On { tick: u64, channel: u8, key: u8 },
        Off { tick: u64, channel: u8, key: u8 },
        Bend { tick: u64, channel: u8, value: u16 },
    }

    fn read(bytes: &[u8]) -> (Vec<Seen>, Vec<(u64, u32)>) {
        let smf = Smf::parse(bytes).expect("valid MIDI");
        let mut seen = Vec::new();
        let mut tempos = Vec::new();
        for track in &smf.tracks {
            let mut tick = 0u64;
            for event in track {
                tick += u64::from(event.delta.as_int());
                match event.kind {
                    TrackEventKind::Meta(MetaMessage::Tempo(micros)) => {
                        tempos.push((tick, micros.as_int()));
                    }
                    TrackEventKind::Midi { channel, message } => match message {
                        MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                            seen.push(Seen::On {
                                tick,
                                channel: channel.as_int(),
                                key: key.as_int(),
                            })
                        }
                        MidiMessage::NoteOff { key, .. } => seen.push(Seen::Off {
                            tick,
                            channel: channel.as_int(),
                            key: key.as_int(),
                        }),
                        MidiMessage::PitchBend { bend } => seen.push(Seen::Bend {
                            tick,
                            channel: channel.as_int(),
                            value: bend.0.as_int(),
                        }),
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        (seen, tempos)
    }

    fn score(notes: Vec<acorde_core::Note>) -> Score {
        let mut score = Score::new("performance", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = notes;
        score
    }

    fn quarter(step: Step, octave: i8) -> acorde_core::Note {
        acorde_core::Note::new(Pitch::new(step, octave), Duration::Quarter)
    }

    #[test]
    fn plain_notes_keep_beats_and_tempo() {
        let bytes =
            serialize_performance_midi(&score(vec![quarter(Step::C, 4), quarter(Step::E, 4)]))
                .unwrap();
        let (seen, tempos) = read(&bytes);
        assert_eq!(tempos, vec![(0, 500_000)]);
        assert!(seen.contains(&Seen::On {
            tick: 0,
            channel: 0,
            key: 60
        }));
        assert!(seen.contains(&Seen::On {
            tick: 480,
            channel: 0,
            key: 64
        }));
        assert!(!seen.iter().any(|event| matches!(event, Seen::Bend { .. })));
    }

    #[test]
    fn slide_becomes_pitch_bend_towards_target() {
        let mut first = quarter(Step::C, 4);
        first.guitar_technique = Some(GuitarTechnique::Slide);
        let bytes = serialize_performance_midi(&score(vec![first, quarter(Step::D, 4)])).unwrap();
        let (seen, _) = read(&bytes);
        let bends: Vec<u16> = seen
            .iter()
            .filter_map(|event| match event {
                Seen::Bend { value, .. } => Some(*value),
                _ => None,
            })
            .collect();
        // Two semitones of a 24-semitone range, approached and then reset.
        let peak = bends.iter().copied().max().unwrap();
        assert!(peak > 8192 + 600 && peak <= 8192 + 683, "{bends:?}");
        assert_eq!(*bends.last().unwrap(), 8192);
    }

    #[test]
    fn trill_is_played_out_and_vibrato_bends() {
        let mut trill = quarter(Step::C, 4);
        trill.articulations.push(Articulation::Trill);
        let mut vibrato = quarter(Step::G, 4);
        vibrato.articulations.push(Articulation::Vibrato);
        let bytes = serialize_performance_midi(&score(vec![trill, vibrato])).unwrap();
        let (seen, _) = read(&bytes);
        let attacks = seen
            .iter()
            .filter(|event| matches!(event, Seen::On { tick, .. } if *tick < 480))
            .count();
        assert!(attacks >= 4, "{seen:?}");
        let bends = seen
            .iter()
            .filter(|event| matches!(event, Seen::Bend { tick, .. } if *tick >= 480))
            .count();
        assert!(bends > 10, "{seen:?}");
    }

    #[test]
    fn a_bent_note_in_a_chord_moves_to_its_own_channel() {
        let mut score = score(vec![{
            let mut note = acorde_core::Note::new(Pitch::new(Step::C, 4), Duration::Half);
            note.articulations.push(Articulation::Vibrato);
            note
        }]);
        score.parts[0].staves[0].measures[0].voices[1] = vec![acorde_core::Note::new(
            Pitch::new(Step::E, 4),
            Duration::Half,
        )];
        let bytes = serialize_performance_midi(&score).unwrap();
        let (seen, _) = read(&bytes);
        let channel_of = |key| {
            seen.iter().find_map(|event| match event {
                Seen::On {
                    channel, key: k, ..
                } if *k == key => Some(*channel),
                _ => None,
            })
        };
        assert_eq!(channel_of(64), Some(0));
        assert_ne!(channel_of(60), Some(0));
        assert!(seen.iter().all(|event| match event {
            Seen::Bend { channel, .. } => Some(*channel) == channel_of(60),
            _ => true,
        }));
    }

    #[test]
    fn fermata_hold_delays_the_next_attack() {
        let mut held = quarter(Step::C, 4);
        held.articulations.push(Articulation::Fermata);
        let bytes = serialize_performance_midi(&score(vec![held, quarter(Step::D, 4)])).unwrap();
        let (seen, _) = read(&bytes);
        let next = seen.iter().find_map(|event| match event {
            Seen::On { tick, key: 62, .. } => Some(*tick),
            _ => None,
        });
        assert!(next.is_some_and(|tick| tick > 480), "{seen:?}");
    }
}
