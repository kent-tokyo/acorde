//! Named treble registers and opt-in playback of the reeds they engage.
use serde::{Deserialize, Serialize};

use super::{
    playback::PlaybackEvent,
    score::{AccordionRegistration, Score},
};

/// Detune, in cents, of the outer 8' reeds of a musette register.
const MUSETTE_CENTS: i32 = 12;

/// The common names of the treble register switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum AccordionRegisterName {
    Piccolo,
    Clarinet,
    Bassoon,
    Oboe,
    Violin,
    ImitationMusette,
    Musette,
    Organ,
    Harmonium,
    Bandoneon,
    Accordion,
    Master,
}

use AccordionRegisterName as Name;

/// (name, 4' reed, number of 8' reeds, 16' reed).
const REGISTERS: [(AccordionRegisterName, bool, u8, bool); 12] = [
    (Name::Piccolo, true, 0, false),
    (Name::Clarinet, false, 1, false),
    (Name::Bassoon, false, 0, true),
    (Name::Oboe, true, 1, false),
    (Name::Violin, false, 2, false),
    (Name::ImitationMusette, true, 2, false),
    (Name::Musette, false, 3, false),
    (Name::Organ, true, 0, true),
    (Name::Harmonium, true, 1, true),
    (Name::Bandoneon, false, 1, true),
    (Name::Accordion, false, 2, true),
    (Name::Master, true, 2, true),
];

/// The register symbol for a named switch at `position_beats`.
pub fn accordion_register(
    name: AccordionRegisterName,
    position_beats: f64,
) -> AccordionRegistration {
    let (high, middle, low) = REGISTERS
        .iter()
        .find(|r| r.0 == name)
        .map_or((false, 1, false), |r| (r.1, r.2, r.3));
    AccordionRegistration {
        position_beats,
        high,
        middle,
        low,
        above: None,
    }
}

/// The switch name of a register symbol, if it is one of the named combinations.
pub fn accordion_register_name(mark: &AccordionRegistration) -> Option<AccordionRegisterName> {
    REGISTERS
        .iter()
        .find(|r| r.1 == mark.high && r.2 == mark.middle && r.3 == mark.low)
        .map(|r| r.0)
}

/// The register in force at a written position: the latest mark at or before it on the staff.
fn register_at(
    score: &Score,
    part: usize,
    staff: usize,
    measure: usize,
    beats: f64,
) -> Option<&AccordionRegistration> {
    let measures = &score.parts.get(part)?.staves.get(staff)?.measures;
    (0..=measure.min(measures.len().checked_sub(1)?))
        .rev()
        .find_map(|index| {
            measures[index]
                .accordion_registrations
                .iter()
                .filter(|m| index < measure || m.position_beats <= beats + 1e-9)
                .max_by(|a, b| a.position_beats.total_cmp(&b.position_beats))
        })
}

/// Sound each event through the register written on its staff: an extra octave down for the
/// 16' reed and up for the 4' reed, a detuned copy for each extra 8' reed, and no written
/// pitch when no 8' reed is engaged. Events before the first mark, and events on staves
/// without marks, are returned unchanged. Marks are read in written order.
pub fn apply_accordion_registers(score: &Score, events: &[PlaybackEvent]) -> Vec<PlaybackEvent> {
    let mut output = Vec::with_capacity(events.len());
    for event in events {
        let mark = event.source.as_ref().and_then(|a| {
            let voice = &score
                .parts
                .get(a.part)?
                .staves
                .get(a.staff)?
                .measures
                .get(a.measure)?
                .voices
                .get(a.voice)?;
            let beats: f64 = voice
                .iter()
                .take(a.note)
                .filter(|n| !n.is_grace && !n.is_cue)
                .map(|n| n.beats())
                .sum();
            register_at(score, a.part, a.staff, a.measure, beats)
        });
        let Some(mark) = mark else {
            output.push(event.clone());
            continue;
        };
        let mut shifts = Vec::new();
        match mark.middle.min(3) {
            0 => {}
            1 => shifts.push(0),
            2 => shifts.extend([0, MUSETTE_CENTS]),
            _ => shifts.extend([-MUSETTE_CENTS, 0, MUSETTE_CENTS]),
        }
        if mark.low {
            shifts.push(-1200);
        }
        if mark.high {
            shifts.push(1200);
        }
        let base = if event.pitch_midi_cents == 0 {
            i32::from(event.pitch_midi) * 100
        } else {
            event.pitch_midi_cents
        };
        for shift in shifts {
            let cents = base + shift;
            let midi = (cents + 50).div_euclid(100);
            if !(0..=127).contains(&midi) {
                continue;
            }
            let mut copy = event.clone();
            copy.pitch_midi = midi as u8;
            copy.pitch_midi_cents = cents;
            output.push(copy);
        }
    }
    output
}
