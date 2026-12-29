use super::*;

/// Dynamic levels of one staff along a played measure order, so a marking carries on until
/// the next one as in engraved music: a level (p, f, …) holds, an accent (sf, sfz, fz, rfz,
/// sffz) lifts only its own moment, and a compound (fp, sfp, pf, …) attacks at the first
/// level and continues at the second. A hairpin ramps the level across its notes towards the
/// marking that follows it (or two dynamic steps up or down when none follows at once) and
/// leaves the level there. Before the first marking notes play at velocity 64.
#[derive(Debug, Clone, Default)]
pub struct DynamicTimeline {
    /// Start of each position of the order, in beats from the start.
    pub(super) position_beats: Vec<f64>,
    /// (time, attack, level after), in time order.
    pub(super) changes: Vec<(f64, u8, u8)>,
    /// Hairpins as (start, end, from velocity, to velocity).
    pub(super) ramps: Vec<(f64, f64, u8, u8)>,
}

/// One dynamic event on a staff timeline: a written marking or the level a hairpin reaches.
#[derive(Clone, Copy)]
pub(super) enum DynamicMark {
    Marking(crate::Dynamic, bool),
    Level(u8, bool),
}

pub(super) fn mark_priority(mark: DynamicMark) -> u8 {
    match mark {
        DynamicMark::Level(_, false) => 0,
        DynamicMark::Level(_, true) => 1,
        DynamicMark::Marking(_, false) => 2,
        DynamicMark::Marking(_, true) => 3,
    }
}

// Group near-equal times using the timeline tolerance and keep explicit/local
// events after shared/synthetic events within each simultaneous group.
pub(super) fn order_dynamic_marks(marks: &mut [(f64, DynamicMark)]) {
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut group_start = 0;
    while group_start < marks.len() {
        let time = marks[group_start].0;
        let mut group_end = group_start + 1;
        while group_end < marks.len() && marks[group_end].0 <= time + 1e-9 {
            group_end += 1;
        }
        for mark in &mut marks[group_start..group_end] {
            mark.0 = time;
        }
        marks[group_start..group_end].sort_by_key(|(_, mark)| mark_priority(*mark));
        group_start = group_end;
    }
}

impl DynamicTimeline {
    /// Velocity of a note before any dynamic marking.
    pub const DEFAULT_VELOCITY: u8 = 64;
    /// How far a hairpin moves the level when no marking follows it (two dynamic steps).
    pub(super) const HAIRPIN_STEP: i16 = 24;

    /// Collect the markings and hairpins of every voice of `staff` along `order` (measure
    /// indices as played, repeats expanded). Grace and cue notes take no time.
    pub fn for_staff(staff: &crate::Staff, order: &[usize]) -> Self {
        Self::for_staves(std::slice::from_ref(staff), order, None, None)
    }

    pub(super) fn for_staves(
        staves: &[crate::Staff],
        order: &[usize],
        measure_lengths: Option<&[f64]>,
        shared: Option<(
            usize,
            usize,
            &BTreeSet<ExpressionKey>,
            &BTreeSet<ExpressionKey>,
        )>,
    ) -> Self {
        let mut position_beats = Vec::with_capacity(order.len());
        let mut marks: Vec<(f64, DynamicMark)> = Vec::new();
        let mut hairpins: Vec<(f64, f64, bool, bool)> = Vec::new();
        // Identical voice numbers in different staves are independent span owners.
        let mut open_hairpins = vec![[None; 4]; staves.len()];
        let mut elapsed = 0.0;
        for &measure_index in order {
            position_beats.push(elapsed);
            let mut length: f64 = 0.0;
            for (staff_index, staff) in staves.iter().enumerate() {
                let Some(measure) = staff.measures.get(measure_index) else {
                    continue;
                };
                let local = shared.is_none_or(|(_, target, _, _)| staff_index == target);
                if local {
                    for direction in &measure.timed_dynamics {
                        if direction.position_beats.is_finite() && direction.position_beats >= 0.0 {
                            marks.push((
                                elapsed + direction.position_beats,
                                DynamicMark::Marking(direction.dynamic, true),
                            ));
                        }
                    }
                }
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    let mut beats = 0.0;
                    for (note_index, note) in voice.iter().enumerate() {
                        let onset = elapsed + beats;
                        let local = shared.is_none_or(|(_, target, _, _)| staff_index == target);
                        let key = shared.map(|(part, _, _, _)| {
                            (part, staff_index, measure_index, voice_index, note_index)
                        });
                        let shared_dynamic = shared.is_some_and(|(_, _, dynamics, _)| {
                            key.is_some_and(|key| dynamics.contains(&key))
                        });
                        let shared_hairpin = shared.is_some_and(|(_, _, _, hairpins)| {
                            key.is_some_and(|key| hairpins.contains(&key))
                        });
                        // A dynamic on a rest takes effect at the rest's onset, as a
                        // timed direction does.
                        if (local || shared_dynamic)
                            && let Some(dynamic) = note.dynamic
                        {
                            marks.push((onset, DynamicMark::Marking(dynamic, local)));
                        }
                        let end = onset + note.beats();
                        let slot = &mut open_hairpins[staff_index][voice_index];
                        let ends_earlier = note.hairpin_end && slot.is_some();
                        if ends_earlier && let Some((start, up, source_local)) = slot.take() {
                            hairpins.push((start, end, up, source_local));
                        }
                        if (local || shared_hairpin)
                            && let Some(kind) = note.hairpin_start
                        {
                            *slot = Some((onset, kind == crate::HairpinKind::Crescendo, local));
                        }
                        if note.hairpin_end
                            && !ends_earlier
                            && let Some((start, up, source_local)) = slot.take()
                        {
                            hairpins.push((start, end, up, source_local));
                        }
                        beats += note.beats();
                    }
                    length = length.max(beats);
                }
            }
            elapsed += measure_lengths
                .and_then(|values| values.get(measure_index))
                .copied()
                .unwrap_or(length);
        }
        order_dynamic_marks(&mut marks);
        let written = Self::resolve(&marks);
        let mut ramps = Vec::new();
        // A staff-local hairpin wins over an overlapping shared hairpin.
        hairpins.sort_by_key(|(_, _, _, local)| *local);
        for (start, end, up, local) in hairpins {
            if end <= start {
                continue;
            }
            let from = Self::level_at(&written, start);
            // The marking the hairpin leads to, if one comes within a beat of its end.
            let first = written.partition_point(|&(time, _, _)| time < end - 1e-9);
            let next = written
                .get(first)
                .and_then(|&(time, _, _)| {
                    if time > end + 1.0 {
                        return None;
                    }
                    let last = written
                        .partition_point(|&(other, _, _)| other <= time + 1e-9)
                        .saturating_sub(1);
                    written.get(last).map(|&(_, attack, _)| attack)
                })
                .filter(|&attack| if up { attack > from } else { attack < from });
            let to = next.unwrap_or_else(|| {
                let step = if up {
                    Self::HAIRPIN_STEP
                } else {
                    -Self::HAIRPIN_STEP
                };
                (i16::from(from) + step).clamp(1, 127) as u8
            });
            if next.is_none() {
                marks.push((end, DynamicMark::Level(to, local)));
            }
            ramps.push((start, end, from, to));
        }
        // Written marks override synthetic endpoints at the same score time.
        order_dynamic_marks(&mut marks);
        Self {
            position_beats,
            changes: Self::resolve(&marks),
            ramps,
        }
    }

    pub(super) fn resolve(marks: &[(f64, DynamicMark)]) -> Vec<(f64, u8, u8)> {
        let mut level = Self::DEFAULT_VELOCITY;
        marks
            .iter()
            .map(|&(time, mark)| match mark {
                DynamicMark::Marking(dynamic, _) => {
                    if let Some(next) = dynamic.sustained_level() {
                        level = next.to_velocity();
                    }
                    (time, dynamic.to_velocity(), level)
                }
                DynamicMark::Level(velocity, _) => {
                    level = velocity;
                    (time, velocity, level)
                }
            })
            .collect()
    }

    pub(super) fn level_at(changes: &[(f64, u8, u8)], time: f64) -> u8 {
        let before = changes.partition_point(|&(t, _, _)| t <= time + 1e-9);
        before
            .checked_sub(1)
            .map_or(Self::DEFAULT_VELOCITY, |index| changes[index].2)
    }

    /// Velocity of a note at `beats` into the measure at `position` of the order: its own
    /// marking's attack, the attack of a marking at the same moment in another voice, the
    /// point a hairpin has reached, or the level in force.
    pub fn velocity(&self, position: usize, beats: f64, own: Option<crate::Dynamic>) -> u8 {
        if let Some(dynamic) = own {
            return dynamic.to_velocity();
        }
        let time = self.position_beats.get(position).copied().unwrap_or(0.0) + beats;
        let before = self.changes.partition_point(|&(t, _, _)| t <= time + 1e-9);
        let current = before.checked_sub(1).map(|index| self.changes[index]);
        if let Some((t, attack, _)) = current
            && (t - time).abs() <= 1e-9
        {
            return attack;
        }
        if let Some(&(start, end, from, to)) = self
            .ramps
            .iter()
            .rev()
            .find(|&&(start, end, _, _)| start <= time + 1e-9 && time < end - 1e-9)
        {
            let fraction = ((time - start) / (end - start)).clamp(0.0, 1.0);
            let value = f64::from(from) + (f64::from(to) - f64::from(from)) * fraction;
            return value.round().clamp(1.0, 127.0) as u8;
        }
        current.map_or(Self::DEFAULT_VELOCITY, |(_, _, level)| level)
    }
}

pub(super) type PedalEndpointKey = (usize, usize, usize, usize, usize, bool);

pub(super) fn pedal_endpoint_key(address: &NoteAddr, down: bool) -> PedalEndpointKey {
    (
        address.part,
        address.staff,
        address.measure,
        address.voice,
        address.note,
        down,
    )
}

/// A line pedal can have a drawn note anchor and a different, authoritative
/// score-time position. Do not play the anchor again when its numbered timed
/// direction is present in the same or an adjacent measure.
pub(super) fn timed_pedal_spanner_endpoints(score: &Score) -> BTreeSet<PedalEndpointKey> {
    let mut endpoints = BTreeSet::new();
    for spanner in &score.spanners {
        if spanner.kind != NotationSpannerKind::Pedal {
            continue;
        }
        for (address, down) in [(&spanner.start, true), (&spanner.end, false)] {
            let Some(staff) = score
                .parts
                .get(address.part)
                .and_then(|part| part.staves.get(address.staff))
            else {
                continue;
            };
            if address.measure >= staff.measures.len() {
                continue;
            }
            let lo = address.measure.saturating_sub(1);
            let hi = address
                .measure
                .saturating_add(1)
                .min(staff.measures.len().saturating_sub(1));
            let number = spanner.number.unwrap_or(1);
            if staff.measures[lo..=hi]
                .iter()
                .flat_map(|measure| &measure.timed_pedals)
                .any(|event| event.number == number && event.down == down && event.hide_sign)
            {
                endpoints.insert(pedal_endpoint_key(address, down));
            }
        }
    }
    endpoints
}
