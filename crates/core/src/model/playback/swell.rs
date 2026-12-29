use super::*;

/// How loud a sounding note grows or fades while it is held, from a hairpin over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct NoteSwell {
    /// Index of the note in the events the swells were computed for.
    pub event_index: usize,
    /// Level at the attack, as a velocity.
    pub from_velocity: u8,
    /// Level reached when the note ends, as a velocity.
    pub to_velocity: u8,
}

impl NoteSwell {
    /// A swell from one level to another on the event at `event_index`.
    pub fn new(event_index: usize, from_velocity: u8, to_velocity: u8) -> Self {
        Self {
            event_index,
            from_velocity,
            to_velocity,
        }
    }
}

/// A note under a hairpin: its source address and the part of the hairpin it covers.
struct Covered {
    address: (usize, usize, usize, usize, usize),
    start: f64,
    end: f64,
}

/// The hairpin level change across each sounding note, for hosts whose instruments can
/// change level while a note sounds (bowed strings, winds, voices, organ).
///
/// Attack velocities in `events` already follow the hairpin from note to note; this adds
/// what happens during each note. The level a hairpin leads to is the velocity of the note
/// after it when that goes in the hairpin's direction, and two dynamic steps otherwise.
pub fn note_swells(score: &crate::Score, events: &[PlaybackEvent]) -> Vec<NoteSwell> {
    let mut velocities = std::collections::BTreeMap::new();
    for event in events {
        if let Some(source) = &event.source {
            velocities
                .entry((
                    source.part,
                    source.staff,
                    source.measure,
                    source.voice,
                    source.note,
                ))
                .or_insert(event.velocity);
        }
    }
    let mut ramps = std::collections::BTreeMap::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for voice_index in 0..4 {
                voice_swells(
                    staff,
                    (part_index, staff_index, voice_index),
                    &velocities,
                    &mut ramps,
                );
            }
        }
    }
    events
        .iter()
        .enumerate()
        .filter_map(|(event_index, event)| {
            let source = event.source.as_ref()?;
            let &(from, to) = ramps.get(&(
                source.part,
                source.staff,
                source.measure,
                source.voice,
                source.note,
            ))?;
            (from != to).then_some(NoteSwell {
                event_index,
                from_velocity: from,
                to_velocity: to,
            })
        })
        .collect()
}

type Address = (usize, usize, usize, usize, usize);

fn voice_swells(
    staff: &crate::Staff,
    (part, staff_index, voice_index): (usize, usize, usize),
    velocities: &std::collections::BTreeMap<Address, u8>,
    ramps: &mut std::collections::BTreeMap<Address, (u8, u8)>,
) {
    let mut open: Option<(bool, Vec<Covered>)> = None;
    let mut elapsed = 0.0;
    // A finished hairpin waiting for the velocity of the note that follows it.
    let mut finished: Option<(bool, Vec<Covered>)> = None;
    for (measure_index, measure) in staff.measures.iter().enumerate() {
        let Some(voice) = measure.voices.get(voice_index) else {
            continue;
        };
        for (note_index, note) in voice.iter().enumerate() {
            let address = (part, staff_index, measure_index, voice_index, note_index);
            if let Some(&velocity) = velocities.get(&address)
                && let Some((up, covered)) = finished.take()
            {
                resolve(up, &covered, Some(velocity), velocities, ramps);
            }
            let end = elapsed + note.beats();
            if let Some(kind) = note.hairpin_start {
                if let Some((up, covered)) = open.take() {
                    resolve(up, &covered, None, velocities, ramps);
                }
                open = Some((kind == crate::HairpinKind::Crescendo, Vec::new()));
            }
            if let Some((_, covered)) = &mut open {
                covered.push(Covered {
                    address,
                    start: elapsed,
                    end,
                });
            }
            if note.hairpin_end {
                finished = open.take();
            }
            elapsed = end;
        }
    }
    if let Some((up, covered)) = finished.or(open) {
        resolve(up, &covered, None, velocities, ramps);
    }
}

fn resolve(
    up: bool,
    covered: &[Covered],
    next: Option<u8>,
    velocities: &std::collections::BTreeMap<Address, u8>,
    ramps: &mut std::collections::BTreeMap<Address, (u8, u8)>,
) {
    let (Some(first), Some(last)) = (covered.first(), covered.last()) else {
        return;
    };
    let Some(&from) = covered.iter().find_map(|c| velocities.get(&c.address)) else {
        return;
    };
    let length = last.end - first.start;
    if length <= 0.0 {
        return;
    }
    let to = next
        .filter(|&next| if up { next > from } else { next < from })
        .unwrap_or_else(|| {
            let step = if up {
                DynamicTimeline::HAIRPIN_STEP
            } else {
                -DynamicTimeline::HAIRPIN_STEP
            };
            (i16::from(from) + step).clamp(1, 127) as u8
        });
    let level = |beat: f64| {
        let fraction = ((beat - first.start) / length).clamp(0.0, 1.0);
        (f64::from(from) + (f64::from(to) - f64::from(from)) * fraction)
            .round()
            .clamp(1.0, 127.0) as u8
    };
    for note in covered {
        ramps.insert(note.address, (level(note.start), level(note.end)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Duration, HairpinKind, Note, Pitch, Score, Step};

    #[test]
    fn a_hairpin_swells_each_note_it_covers() {
        let mut score = Score::new("Swell", 120, 4, 4, 0, 1);
        let note = || Note::new(Pitch::new(Step::C, 4), Duration::Half);
        let mut first = note();
        first.hairpin_start = Some(HairpinKind::Crescendo);
        let mut second = note();
        second.hairpin_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![first, second];
        let events = to_playback_events_bounded(&score, &PlaybackOptions::default()).unwrap();
        let swells = note_swells(&score, &events);
        assert_eq!(swells.len(), 2);
        assert_eq!(swells[0].to_velocity, swells[1].from_velocity);
        assert!(swells[1].to_velocity > swells[1].from_velocity);
    }
}
