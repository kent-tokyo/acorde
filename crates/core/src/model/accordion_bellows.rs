//! Proposals for where to reverse the bellows.
//!
//! Air use is a rough estimate from duration, dynamic and the number of sounding reeds, so
//! the marks are a starting point for a player, not a certificate.
use serde::{Deserialize, Serialize};

use super::{
    accordion_register::AccordionRegisterName,
    accordion_register::accordion_register,
    notation::Dynamic,
    score::{BellowsDirection, BellowsMark, Score},
};

const MAX_MEASURES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BellowsProposalOptions {
    /// Seconds one stroke lasts at mezzo-forte with a single reed.
    pub max_seconds_per_stroke: f64,
    /// Direction of the first stroke.
    pub first_direction: BellowsDirection,
}

impl Default for BellowsProposalOptions {
    fn default() -> Self {
        Self {
            max_seconds_per_stroke: 8.0,
            first_direction: BellowsDirection::Open,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BellowsPlacement {
    pub measure_index: usize,
    pub mark: BellowsMark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BellowsProposal {
    pub marks: Vec<BellowsPlacement>,
    /// Measures where no reversal fits within the limit (for example a long held note).
    pub overlong_measures: Vec<usize>,
    pub requires_performer_review: bool,
}

/// A position where the bellows may reverse, at the start of a note.
struct Candidate {
    measure: usize,
    beats: f64,
    /// Air used before this position since the start of the piece.
    air: f64,
    /// 2: after a rest, 1: barline or slur end, 0: any other attack.
    priority: u8,
}

fn dynamic_factor(dynamic: Option<&Dynamic>) -> Option<f64> {
    Some(match dynamic? {
        Dynamic::Pppp | Dynamic::Ppp | Dynamic::Pp => 0.5,
        Dynamic::P => 0.7,
        Dynamic::Mp => 0.85,
        Dynamic::Mf => 1.0,
        Dynamic::F => 1.3,
        Dynamic::Ff | Dynamic::Fff | Dynamic::Ffff => 1.6,
        _ => return None,
    })
}

/// Propose reversals for `part`, reading its first staff as the melody (voice 0) and marking
/// each stroke. Repeats and endings are read once, in written order. The score is not
/// changed; use [`apply_bellows_proposal`].
pub fn propose_bellows_marks(
    score: &Score,
    part: usize,
    options: &BellowsProposalOptions,
) -> Result<BellowsProposal, String> {
    let max = options.max_seconds_per_stroke;
    if !(max.is_finite() && max > 0.0) {
        return Err("the stroke length must be a positive number of seconds".into());
    }
    let staff = score
        .parts
        .get(part)
        .and_then(|p| p.staves.first())
        .ok_or("the part has no staff")?;
    if staff.measures.len() > MAX_MEASURES {
        return Err("the score is too long".into());
    }
    let mut bpm = f64::from(score.settings.tempo_bpm.max(1));
    let mut level = 1.0;
    let mut register = accordion_register(AccordionRegisterName::Clarinet, 0.0);
    let mut air = 0.0;
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut after_rest = false;
    let mut in_slur = false;
    let mut tied = false;
    let mut slur_ended = false;
    for (index, measure) in staff.measures.iter().enumerate() {
        if let Some(tempo) = measure.tempo {
            bpm = f64::from(tempo.max(1));
        }
        let mut beats = 0.0;
        for note in &measure.voices[0] {
            if note.is_grace || note.is_cue {
                // A slur may end (or start) on an ornament note.
                in_slur = (in_slur || note.slur_start) && !note.slur_end;
                continue;
            }
            for mark in &measure.accordion_registrations {
                if mark.position_beats <= beats + 1e-9 {
                    register = mark.clone();
                }
            }
            level = dynamic_factor(note.dynamic.as_ref()).unwrap_or(level);
            let reeds = u8::from(register.low) + u8::from(register.high) + register.middle;
            let reed_factor = 1.0 + 0.17 * f64::from(reeds.saturating_sub(1));
            if !note.is_rest && !tied && !in_slur {
                let priority = if after_rest {
                    2
                } else {
                    u8::from(beats < 1e-9 || slur_ended)
                };
                candidates.push(Candidate {
                    measure: index,
                    beats,
                    air,
                    priority,
                });
            }
            let seconds = note.beats() * 60.0 / bpm;
            // A rest uses no air: the bellows can stand still.
            if !note.is_rest {
                air += seconds * level * reed_factor;
            }
            // A rest closes a slur that the source or a reduction left without its end.
            in_slur &= !note.is_rest;
            after_rest = note.is_rest;
            slur_ended = note.slur_end;
            if note.slur_start {
                in_slur = true;
            }
            if note.slur_end {
                in_slur = false;
            }
            tied = note.tie_start;
            beats += note.beats();
        }
    }
    let mut marks = Vec::new();
    let mut overlong = Vec::new();
    let mut direction = options.first_direction;
    let flip = |d| match d {
        BellowsDirection::Close => BellowsDirection::Open,
        _ => BellowsDirection::Close,
    };
    let place = |marks: &mut Vec<BellowsPlacement>, c: &Candidate, d| {
        marks.push(BellowsPlacement {
            measure_index: c.measure,
            mark: BellowsMark {
                position_beats: c.beats,
                direction: d,
                above: None,
            },
        });
    };
    let mut start = 0;
    if let Some(first) = candidates.first() {
        place(&mut marks, first, direction);
    }
    while start < candidates.len() {
        let from = candidates[start].air;
        if air - from <= max + 1e-9 {
            break;
        }
        let fits = candidates[start + 1..]
            .iter()
            .take_while(|c| c.air - from <= max + 1e-9)
            .count();
        let next = if fits == 0 {
            overlong.push(candidates[start].measure);
            start + 1
        } else {
            // The strongest position in the second half of the stroke, else the latest.
            let window = &candidates[start + 1..=start + fits];
            window
                .iter()
                .enumerate()
                .filter(|(_, c)| c.air - from >= max / 2.0)
                .max_by_key(|(i, c)| (c.priority, *i))
                .map_or(start + fits, |(i, _)| start + 1 + i)
        };
        let Some(candidate) = candidates.get(next) else {
            break;
        };
        direction = flip(direction);
        place(&mut marks, candidate, direction);
        start = next;
    }
    Ok(BellowsProposal {
        marks,
        overlong_measures: overlong,
        requires_performer_review: true,
    })
}

/// Write a proposal onto the first staff of `part`. Fails without changing the score if
/// that staff already has bellows marks or a measure index is out of range.
pub fn apply_bellows_proposal(
    score: &mut Score,
    part: usize,
    proposal: &BellowsProposal,
) -> Result<(), String> {
    let staff = score
        .parts
        .get_mut(part)
        .and_then(|p| p.staves.first_mut())
        .ok_or("the part has no staff")?;
    if staff.measures.iter().any(|m| !m.bellows_marks.is_empty()) {
        return Err("the staff already has bellows marks".into());
    }
    if proposal
        .marks
        .iter()
        .any(|p| p.measure_index >= staff.measures.len())
    {
        return Err("a mark points outside the staff".into());
    }
    for placement in &proposal.marks {
        staff.measures[placement.measure_index]
            .bellows_marks
            .push(placement.mark.clone());
    }
    Ok(())
}
