//! Continuous pitch expression for sounding playback events.
//!
//! [`to_playback_events`](crate::to_playback_events) keeps bends, slides, glissandi, vibrato and
//! jazz articulations as notation semantics on each event. This module turns those semantics into
//! one deterministic pitch curve per event, in cents relative to the event's integer
//! `pitch_midi`. Standard MIDI performance export and the native SF2 renderer share it, so a
//! file and a rendered WAV bend the same notes the same way.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    Articulation, GuitarTechnique, NotationSpannerKind, Note, NoteAddr, PlaybackEvent, Score,
};

/// Version of the pitch-expression realization rules.
pub const PITCH_EXPRESSION_CONTRACT_VERSION: u16 = 1;

/// Vibrato depth either side of the written pitch, in cents.
pub const VIBRATO_DEPTH_CENTS: f64 = 30.0;
/// Vibrato rate in cycles per second.
pub const VIBRATO_RATE_HZ: f64 = 5.5;
/// Longest time a slide spends moving to its target, in seconds.
pub const SLIDE_MAX_SECS: f64 = 0.12;

const SCOOP_CENTS: f64 = -200.0;
const PLOP_CENTS: f64 = 300.0;
const DOIT_CENTS: f64 = 500.0;
const FALLOFF_CENTS: f64 = -700.0;
const ENTRY_MAX_SECS: f64 = 0.10;
const EXIT_MAX_SECS: f64 = 0.20;
/// Glides further than this are clamped, so a host bend range of two octaves suffices.
pub const MAX_EXPRESSION_CENTS: f64 = 2_400.0;

/// One breakpoint of a piecewise-linear pitch curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PitchExpressionPoint {
    /// Seconds after the event's attack.
    pub offset_secs: f64,
    /// Offset from `pitch_midi * 100`, in cents.
    pub cents: f64,
}

/// Periodic pitch modulation added on top of the curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VibratoExpression {
    pub depth_cents: f64,
    pub rate_hz: f64,
}

/// The realized pitch motion of one playback event.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PitchExpression {
    /// Piecewise-linear curve. Before the first point and after the last one the nearest point's
    /// value holds. Empty means a constant offset of zero.
    pub points: Vec<PitchExpressionPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vibrato: Option<VibratoExpression>,
}

impl PitchExpression {
    /// True when the event sounds at exactly `pitch_midi` throughout.
    pub fn is_flat(&self) -> bool {
        self.vibrato.is_none() && self.points.iter().all(|point| point.cents == 0.0)
    }

    /// Pitch offset in cents at `offset_secs` after the attack.
    pub fn cents_at(&self, offset_secs: f64) -> f64 {
        let curve = match self.points.as_slice() {
            [] => 0.0,
            [only] => only.cents,
            points => {
                let after = points.partition_point(|point| point.offset_secs <= offset_secs);
                if after == 0 {
                    points[0].cents
                } else if after == points.len() {
                    points[points.len() - 1].cents
                } else {
                    let a = points[after - 1];
                    let b = points[after];
                    let span = b.offset_secs - a.offset_secs;
                    if span <= 0.0 {
                        b.cents
                    } else {
                        a.cents + (b.cents - a.cents) * (offset_secs - a.offset_secs) / span
                    }
                }
            }
        };
        let vibrato = self.vibrato.map_or(0.0, |vibrato| {
            vibrato.depth_cents
                * (std::f64::consts::TAU * vibrato.rate_hz * offset_secs.max(0.0)).sin()
        });
        curve + vibrato
    }

    /// The curve's own breakpoint times inside `[0, duration_secs]`.
    pub fn breakpoints(&self, duration_secs: f64) -> impl Iterator<Item = f64> + '_ {
        self.points
            .iter()
            .map(|point| point.offset_secs)
            .filter(move |offset| (0.0..=duration_secs).contains(offset))
    }
}

type VoiceKey = (usize, usize, usize);
type AddrKey = (usize, usize, usize, usize, usize);

fn addr_key(address: &NoteAddr) -> AddrKey {
    (
        address.part,
        address.staff,
        address.measure,
        address.voice,
        address.note,
    )
}

fn voice_key(address: &NoteAddr) -> VoiceKey {
    (address.part, address.staff, address.voice)
}

fn note_at<'a>(score: &'a Score, address: &NoteAddr) -> Option<&'a Note> {
    score
        .parts
        .get(address.part)?
        .staves
        .get(address.staff)?
        .measures
        .get(address.measure)?
        .voices
        .get(address.voice)?
        .get(address.note)
}

/// Realize the pitch expression of every event, index for index.
///
/// Rules (contract version [`PITCH_EXPRESSION_CONTRACT_VERSION`]):
/// - a microtonal `pitch_midi_cents` becomes a constant offset;
/// - an authored guitar bend curve is followed point by point across the sounding duration;
/// - a slide moves to the next note of the same voice over the last
///   [`SLIDE_MAX_SECS`] (at most half the note);
/// - a glissando moves to its end note across the whole sounding duration;
/// - a scoop or plop approaches the pitch from below or above, a doit or falloff leaves it upwards
///   or downwards;
/// - a vibrato mark adds a [`VIBRATO_DEPTH_CENTS`] / [`VIBRATO_RATE_HZ`] sine.
///
/// Metronome events and events without expression return a flat expression.
pub fn realize_pitch_expressions(score: &Score, events: &[PlaybackEvent]) -> Vec<PitchExpression> {
    let materialized = score.with_legacy_spanner_flags();
    let score = &materialized;

    // Attack groups of each voice in time order, for slide and glissando targets.
    let mut voices: BTreeMap<VoiceKey, Vec<(u64, NoteAddr, Vec<usize>)>> = BTreeMap::new();
    // Where each attack group sits in its voice; an address belongs to one voice.
    let mut group_at: BTreeMap<(u64, AddrKey), usize> = BTreeMap::new();
    for (index, event) in events.iter().enumerate() {
        let Some(source) = event.source.as_ref().filter(|_| !event.is_metronome) else {
            continue;
        };
        let groups = voices.entry(voice_key(source)).or_default();
        let at = event.time_secs.to_bits();
        match group_at.entry((at, addr_key(source))) {
            std::collections::btree_map::Entry::Occupied(slot) => {
                groups[*slot.get()].2.push(index);
            }
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(groups.len());
                groups.push((at, source.clone(), vec![index]));
            }
        }
    }
    for groups in voices.values_mut() {
        groups.sort_by(|a, b| {
            f64::from_bits(a.0)
                .total_cmp(&f64::from_bits(b.0))
                .then(a.1.measure.cmp(&b.1.measure))
                .then(a.1.note.cmp(&b.1.note))
        });
        for group in groups.iter_mut() {
            group
                .2
                .sort_by_key(|&index| (events[index].pitch_midi_cents, index));
        }
    }
    let glissando_ends: BTreeMap<AddrKey, NoteAddr> = score
        .spanners
        .iter()
        .filter(|spanner| spanner.kind == NotationSpannerKind::Glissando)
        .map(|spanner| (addr_key(&spanner.start), spanner.end.clone()))
        .collect();

    // Target pitch (in cents) of the event at the same chord ordinal in the following group.
    let target_cents = |index: usize, explicit_end: Option<&NoteAddr>| -> Option<i32> {
        let source = events[index].source.as_ref()?;
        let groups = voices.get(&voice_key(source))?;
        let position = groups
            .iter()
            .position(|(_, _, members)| members.contains(&index))?;
        let ordinal = groups[position]
            .2
            .iter()
            .position(|&member| member == index)?;
        let start_secs = events[index].time_secs;
        let next = match explicit_end {
            Some(end) => groups
                .iter()
                .find(|(_, address, _)| address == end)
                .or_else(|| {
                    // A glissando may end in another voice or staff.
                    voices
                        .values()
                        .flat_map(|groups| groups.iter())
                        .find(|(_, address, _)| address == end)
                }),
            None => groups[position + 1..]
                .iter()
                .find(|(time, _, _)| f64::from_bits(*time) > start_secs),
        }?;
        let member = next.2.get(ordinal).or_else(|| next.2.last())?;
        Some(events[*member].pitch_midi_cents)
    };

    events
        .iter()
        .enumerate()
        .map(|(index, event)| {
            if event.is_metronome {
                return PitchExpression::default();
            }
            let duration = event.duration_secs.max(0.0);
            let base = f64::from(event.pitch_midi_cents - i32::from(event.pitch_midi) * 100);
            let mut points: Vec<PitchExpressionPoint> = Vec::new();
            // Additive layers, each sampled onto the shared breakpoint set below.
            let mut layers: Vec<Vec<PitchExpressionPoint>> = Vec::new();
            if !event.pitch_bend_curve.is_empty() && duration > 0.0 {
                layers.push(
                    event
                        .pitch_bend_curve
                        .iter()
                        .map(|point| PitchExpressionPoint {
                            offset_secs: duration * f64::from(point.position_per_mille.min(1000))
                                / 1000.0,
                            cents: f64::from(point.alter_cents),
                        })
                        .collect(),
                );
            }
            let note = event
                .source
                .as_ref()
                .and_then(|source| note_at(score, source));
            let glissando = note.is_some_and(|note| note.glissando_start);
            let slide = event.guitar_technique == Some(GuitarTechnique::Slide);
            if (glissando || slide) && duration > 0.0 {
                let explicit = event
                    .source
                    .as_ref()
                    .and_then(|source| glissando_ends.get(&addr_key(source)));
                if let Some(target) = target_cents(index, glissando.then_some(explicit).flatten()) {
                    let interval = f64::from(target - event.pitch_midi_cents)
                        .clamp(-MAX_EXPRESSION_CENTS, MAX_EXPRESSION_CENTS);
                    if interval != 0.0 {
                        let start = if glissando {
                            0.0
                        } else {
                            duration - SLIDE_MAX_SECS.min(duration * 0.5)
                        };
                        layers.push(vec![
                            PitchExpressionPoint {
                                offset_secs: start,
                                cents: 0.0,
                            },
                            PitchExpressionPoint {
                                offset_secs: duration,
                                cents: interval,
                            },
                        ]);
                    }
                }
            }
            for mark in &event.articulations {
                let (entry, cents) = match mark {
                    Articulation::Scoop => (true, SCOOP_CENTS),
                    Articulation::Plop => (true, PLOP_CENTS),
                    Articulation::Doit => (false, DOIT_CENTS),
                    Articulation::Falloff => (false, FALLOFF_CENTS),
                    _ => continue,
                };
                if duration <= 0.0 {
                    continue;
                }
                layers.push(if entry {
                    let length = ENTRY_MAX_SECS.min(duration * 0.25);
                    vec![
                        PitchExpressionPoint {
                            offset_secs: 0.0,
                            cents,
                        },
                        PitchExpressionPoint {
                            offset_secs: length,
                            cents: 0.0,
                        },
                    ]
                } else {
                    let length = EXIT_MAX_SECS.min(duration * 0.4);
                    vec![
                        PitchExpressionPoint {
                            offset_secs: duration - length,
                            cents: 0.0,
                        },
                        PitchExpressionPoint {
                            offset_secs: duration,
                            cents,
                        },
                    ]
                });
            }
            if layers.is_empty() {
                if base != 0.0 {
                    points.push(PitchExpressionPoint {
                        offset_secs: 0.0,
                        cents: base,
                    });
                }
            } else {
                let mut times: Vec<f64> = layers
                    .iter()
                    .flat_map(|layer| layer.iter().map(|point| point.offset_secs))
                    .chain([0.0, duration])
                    .collect();
                times.sort_by(f64::total_cmp);
                times.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
                for time in times {
                    let cents = base
                        + layers
                            .iter()
                            .map(|layer| {
                                PitchExpression {
                                    points: layer.clone(),
                                    vibrato: None,
                                }
                                .cents_at(time)
                            })
                            .sum::<f64>();
                    points.push(PitchExpressionPoint {
                        offset_secs: time,
                        cents: cents.clamp(-MAX_EXPRESSION_CENTS, MAX_EXPRESSION_CENTS),
                    });
                }
            }
            let vibrato = event
                .articulations
                .contains(&Articulation::Vibrato)
                .then_some(VibratoExpression {
                    depth_cents: VIBRATO_DEPTH_CENTS,
                    rate_hz: VIBRATO_RATE_HZ,
                });
            PitchExpression { points, vibrato }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Duration, GuitarBendPoint, NotationSpanner, Note, Pitch, PlaybackOptions, Step,
        to_playback_events,
    };

    fn score_with(notes: Vec<Note>) -> Score {
        let mut score = Score::new("expression", 60, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = notes;
        score
    }

    fn quarter(step: Step, octave: i8) -> Note {
        Note::new(Pitch::new(step, octave), Duration::Quarter)
    }

    fn addr(note: usize) -> NoteAddr {
        NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note,
        }
    }

    fn expressions(score: &Score) -> (Vec<PlaybackEvent>, Vec<PitchExpression>) {
        let events = to_playback_events(score, &PlaybackOptions::default());
        let expressions = realize_pitch_expressions(score, &events);
        (events, expressions)
    }

    #[test]
    fn plain_notes_are_flat() {
        let (_, expressions) =
            expressions(&score_with(vec![quarter(Step::C, 4), quarter(Step::D, 4)]));
        assert!(expressions.iter().all(PitchExpression::is_flat));
    }

    #[test]
    fn glissando_reaches_the_next_note() {
        let mut first = quarter(Step::C, 4);
        first.glissando_start = true;
        let mut second = quarter(Step::G, 4);
        second.glissando_end = true;
        let (events, expressions) = expressions(&score_with(vec![first, second]));
        let duration = events[0].duration_secs;
        assert_eq!(expressions[0].cents_at(0.0), 0.0);
        assert!((expressions[0].cents_at(duration) - 700.0).abs() < 1e-9);
        assert!((expressions[0].cents_at(duration / 2.0) - 350.0).abs() < 1e-9);
        assert!(expressions[1].is_flat());
    }

    #[test]
    fn typed_glissando_follows_its_end_address() {
        let mut score = score_with(vec![
            quarter(Step::C, 4),
            quarter(Step::E, 4),
            quarter(Step::C, 5),
        ]);
        score.spanners.push(NotationSpanner::new(
            "g1",
            NotationSpannerKind::Glissando,
            addr(0),
            addr(2),
        ));
        let (events, expressions) = expressions(&score);
        assert!((expressions[0].cents_at(events[0].duration_secs) - 1200.0).abs() < 1e-9);
    }

    #[test]
    fn slide_moves_only_at_the_end() {
        let mut first = quarter(Step::C, 4);
        first.guitar_technique = Some(GuitarTechnique::Slide);
        let (events, expressions) = expressions(&score_with(vec![first, quarter(Step::D, 4)]));
        let duration = events[0].duration_secs;
        assert_eq!(
            expressions[0].cents_at(duration - SLIDE_MAX_SECS - 0.01),
            0.0
        );
        assert!((expressions[0].cents_at(duration) - 200.0).abs() < 1e-9);
    }

    #[test]
    fn bend_curve_follows_points() {
        let mut note = quarter(Step::E, 4);
        note.guitar_technique = Some(GuitarTechnique::Bend);
        note.guitar_bend_curve = vec![
            GuitarBendPoint {
                position_per_mille: 0,
                alter_cents: 0,
            },
            GuitarBendPoint {
                position_per_mille: 500,
                alter_cents: 200,
            },
            GuitarBendPoint {
                position_per_mille: 1000,
                alter_cents: 200,
            },
        ];
        let (events, expressions) = expressions(&score_with(vec![note]));
        let duration = events[0].duration_secs;
        assert!((expressions[0].cents_at(duration / 4.0) - 100.0).abs() < 1e-9);
        assert!((expressions[0].cents_at(duration) - 200.0).abs() < 1e-9);
    }

    #[test]
    fn vibrato_and_jazz_marks_shape_pitch() {
        let mut vibrato = quarter(Step::A, 4);
        vibrato.articulations.push(Articulation::Vibrato);
        let mut scoop = quarter(Step::A, 4);
        scoop.articulations.push(Articulation::Scoop);
        let mut fall = quarter(Step::A, 4);
        fall.articulations.push(Articulation::Falloff);
        let (events, expressions) = expressions(&score_with(vec![vibrato, scoop, fall]));
        let quarter_cycle = 0.25 / VIBRATO_RATE_HZ;
        assert!((expressions[0].cents_at(quarter_cycle) - VIBRATO_DEPTH_CENTS).abs() < 1e-6);
        assert_eq!(expressions[1].cents_at(0.0), SCOOP_CENTS);
        assert_eq!(expressions[1].cents_at(1.0), 0.0);
        assert_eq!(expressions[2].cents_at(0.0), 0.0);
        assert_eq!(
            expressions[2].cents_at(events[2].duration_secs),
            FALLOFF_CENTS
        );
    }

    #[test]
    fn microtone_is_a_constant_offset() {
        let mut note = quarter(Step::C, 4);
        note.pitches[0].microtone_cents = 50;
        let (events, expressions) = expressions(&score_with(vec![note]));
        assert_eq!(
            expressions[0].cents_at(0.3),
            f64::from(events[0].pitch_midi_cents - i32::from(events[0].pitch_midi) * 100)
        );
    }
}
