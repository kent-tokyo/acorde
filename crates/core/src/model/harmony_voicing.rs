//! Bounded voice assignment over a caller-supplied harmonic transition graph.
//!
//! Each node's bass and melody context must cover that node's entire sounding
//! interval. A score-level caller must derive that context, including
//! anticipated overlaps. Voice indices run from low to high and persist across
//! every edge, including repeat returns; nearest-pitch set distance is not used.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    rc::Rc,
};

use serde::{Deserialize, Serialize};

use super::harmony_expansion::{
    ExpandedHarmonyTone, HarmonyExpansionError, HarmonyToneOrigin, HarmonyToneRole, expand_harmony,
};
use super::notation::ChordSymbol;
use super::pitch::Pitch;

pub const HARMONY_VOICING_CONTRACT_VERSION: u16 = 1;
const MAX_NODES: usize = 64;
const MAX_EDGES: usize = 512;
const MAX_CANDIDATES: usize = 32;
const BEAM_WIDTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HarmonyRootPolicy {
    Include,
    Automatic,
    Omit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarmonyVoicingNode {
    pub chord: ChordSymbol,
    /// A bass pitch sustained throughout the interval. None means no guarantee.
    pub bass_midi: Option<u8>,
    /// Maximum upper-voice pitch after subtracting the desired melody gap.
    pub melody_ceiling_midi: Option<u8>,
    /// Interval-wide lower limit after accounting for the bass clearance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accompaniment_floor_midi: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarmonyVoicingEdge {
    pub from: usize,
    pub to: usize,
    pub repeat_boundary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarmonyVoicingRequest {
    pub nodes: Vec<HarmonyVoicingNode>,
    /// Include every performed transition; repeated edges retain their weight.
    pub edges: Vec<HarmonyVoicingEdge>,
    pub root_policy: HarmonyRootPolicy,
    pub voices: u8,
    pub low_midi: u8,
    pub high_midi: u8,
    pub center_midi: u8,
    pub max_leap_semitones: u8,
    /// Style-dependent soft cost, zero for styles allowing parallel perfects.
    pub parallel_perfect_penalty: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoicedHarmonyTone {
    pub pitch: Pitch,
    pub degree: u8,
    pub role: HarmonyToneRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RootVoicingDecision {
    IncludedByPolicy,
    IncludedWithoutBassSupport,
    OmittedWithBassSupport,
    OmittedByPolicy,
    OmittedByChord,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedHarmonyVoicing {
    pub tones: Vec<VoicedHarmonyTone>,
    pub root_decision: RootVoicingDecision,
    pub candidates_considered: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarmonyVoiceMotion {
    pub voice: usize,
    pub from_midi: u8,
    pub to_midi: u8,
    pub semitones: i16,
    pub from_degree: u8,
    pub to_degree: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarmonyVoicingTransition {
    pub edge: HarmonyVoicingEdge,
    pub voices: Vec<HarmonyVoiceMotion>,
    pub parallel_perfects: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarmonyVoicingResult {
    pub contract_version: u16,
    pub voicings: Vec<ResolvedHarmonyVoicing>,
    pub transitions: Vec<HarmonyVoicingTransition>,
    pub cost: u64,
    pub search_states_evaluated: usize,
    /// Bounded candidate/beam pruning occurred; global optimality is not claimed.
    pub search_limited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HarmonyVoicingError {
    #[error("invalid or unbounded harmony voicing request")]
    InvalidRequest,
    #[error("invalid harmony at node {node}: {source}")]
    Harmony {
        node: usize,
        source: HarmonyExpansionError,
    },
    #[error("no voicing satisfies the required tones and register at node {node}")]
    NoVoicing { node: usize },
    #[error("no path survived the leap constraints (search limited: {search_limited})")]
    NoPath { search_limited: bool },
}

const MAX_VOICES: usize = 5;

struct Candidate {
    tones: Vec<VoicedHarmonyTone>,
    /// MIDI pitch of each tone, low to high.
    midi: Vec<i16>,
    /// Whether each tone is a third or seventh, whose movement costs double.
    guide: Vec<bool>,
    cost: u64,
}

/// The voicings one node allows, best first, and how its root was decided.
struct Domain {
    candidates: Vec<Candidate>,
    decision: RootVoicingDecision,
    limited: bool,
}

/// What [`candidates`] reads besides the chord. The chord is compared separately.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct DomainKey {
    bass: Option<u8>,
    ceiling: Option<u8>,
    floor: Option<u8>,
    root_policy: HarmonyRootPolicy,
    voices: u8,
    low: u8,
    high: u8,
    center: u8,
}

/// The movement cost from every voicing of one node to every voicing of another. A row is
/// filled the first time its voicing is reached.
type MotionRows = Vec<Option<Vec<u32>>>;
/// In a row, a move that leaps too far. Real costs stay far below it: at most five voices
/// moving 24 semitones and ten parallels of `u16::MAX`.
const FORBIDDEN: u32 = u32::MAX;

/// Work kept between plans that differ in a few chords, so that only the changed nodes and
/// the edges touching them are evaluated again. Results are the same as without it.
#[derive(Default)]
pub(super) struct VoicingCache {
    /// Every distinct domain; its place in the list identifies it in `motions`.
    domains: Vec<(ChordSymbol, DomainKey, Rc<Domain>)>,
    by_hash: HashMap<u64, Vec<usize>>,
    /// By (earlier domain, later domain, largest leap, parallel penalty).
    motions: HashMap<(usize, usize, u8, u16), MotionRows>,
}

impl VoicingCache {
    fn domain(
        &mut self,
        node: &HarmonyVoicingNode,
        request: &HarmonyVoicingRequest,
        index: usize,
    ) -> Result<usize, HarmonyVoicingError> {
        let key = DomainKey {
            bass: node.bass_midi,
            ceiling: node.melody_ceiling_midi,
            floor: node.accompaniment_floor_midi,
            root_policy: request.root_policy,
            voices: request.voices,
            low: request.low_midi,
            high: request.high_midi,
            center: request.center_midi,
        };
        let mut hasher = std::hash::DefaultHasher::new();
        (key, &node.chord.root, &node.chord.kind).hash(&mut hasher);
        let hash = hasher.finish();
        if let Some(&found) = self.by_hash.get(&hash).and_then(|same| {
            same.iter()
                .find(|&&id| self.domains[id].1 == key && self.domains[id].0 == node.chord)
        }) {
            return Ok(found);
        }
        let domain = candidates(node, request, index)?;
        let id = self.domains.len();
        self.domains
            .push((node.chord.clone(), key, Rc::new(domain)));
        self.by_hash.entry(hash).or_default().push(id);
        Ok(id)
    }
}

fn mandatory(tone: &ExpandedHarmonyTone) -> bool {
    matches!(
        tone.role,
        HarmonyToneRole::Third
            | HarmonyToneRole::Seventh
            | HarmonyToneRole::Sixth
            | HarmonyToneRole::Suspension
    ) || tone.origin != HarmonyToneOrigin::Kind
}

fn optional_order(tone: &ExpandedHarmonyTone) -> (u8, u8) {
    (
        match tone.degree {
            13 => 0,
            9 => 1,
            11 => 2,
            5 => 3,
            _ => 4,
        },
        tone.degree,
    )
}

fn candidates(
    node: &HarmonyVoicingNode,
    request: &HarmonyVoicingRequest,
    index: usize,
) -> Result<Domain, HarmonyVoicingError> {
    let harmony = expand_harmony(&node.chord).map_err(|source| HarmonyVoicingError::Harmony {
        node: index,
        source,
    })?;
    let floor = node
        .accompaniment_floor_midi
        .unwrap_or(0)
        .max(request.low_midi);
    let supported = node
        .bass_midi
        .is_some_and(|bass| bass < floor && bass % 12 == harmony.root.pitch_class());
    let has_root = harmony.tones.iter().any(|tone| tone.degree == 1);
    let (omit, decision) = if !has_root {
        (true, RootVoicingDecision::OmittedByChord)
    } else {
        match request.root_policy {
            HarmonyRootPolicy::Include => (false, RootVoicingDecision::IncludedByPolicy),
            HarmonyRootPolicy::Omit => (true, RootVoicingDecision::OmittedByPolicy),
            HarmonyRootPolicy::Automatic if supported => {
                (true, RootVoicingDecision::OmittedWithBassSupport)
            }
            HarmonyRootPolicy::Automatic => {
                (false, RootVoicingDecision::IncludedWithoutBassSupport)
            }
        }
    };
    let available: Vec<_> = harmony
        .tones
        .iter()
        .filter(|tone| !omit || tone.degree != 1)
        .collect();
    let mut selected: Vec<_> = available
        .iter()
        .copied()
        .filter(|tone| mandatory(tone) || (!omit && tone.degree == 1))
        .collect();
    let count = usize::from(request.voices);
    if selected.len() > count || available.is_empty() {
        return Err(HarmonyVoicingError::NoVoicing { node: index });
    }
    let mut optional: Vec<_> = available
        .iter()
        .copied()
        .filter(|tone| !selected.contains(tone))
        .collect();
    optional.sort_by_key(|tone| optional_order(tone));
    selected.extend(optional.into_iter().take(count - selected.len()));
    // Triads and sparse chords retain a fixed voice count through octave doubling.
    while selected.len() < count {
        let tone = available
            .iter()
            .copied()
            .min_by_key(|tone| {
                (
                    selected
                        .iter()
                        .filter(|selected_tone| *selected_tone == tone)
                        .count(),
                    match tone.degree {
                        1 => 0,
                        5 => 1,
                        _ => 2,
                    },
                    tone.degree,
                )
            })
            .ok_or(HarmonyVoicingError::NoVoicing { node: index })?;
        selected.push(tone);
    }
    let ceiling = node
        .melody_ceiling_midi
        .unwrap_or(127)
        .min(request.high_midi);
    let mut registers = Vec::new();
    for tone in selected {
        let pitches: Vec<_> = (-2..=10)
            .map(|octave| {
                Pitch::with_alter(tone.spelling.step.clone(), octave, tone.spelling.alter)
            })
            .filter(|pitch| (i16::from(floor)..=i16::from(ceiling)).contains(&pitch.to_midi()))
            .map(|pitch| VoicedHarmonyTone {
                pitch,
                degree: tone.degree,
                role: tone.role,
            })
            .collect();
        if pitches.is_empty() {
            return Err(HarmonyVoicingError::NoVoicing { node: index });
        }
        registers.push(pitches);
    }
    // Pitches only while enumerating; the few voicings kept are spelled out afterwards.
    let choices: Vec<Vec<(i16, u8)>> = registers
        .iter()
        .map(|tones| {
            tones
                .iter()
                .map(|tone| (tone.pitch.to_midi(), tone.degree))
                .collect()
        })
        .collect();
    // Low to high: pitch, degree, and the voice and octave it was chosen from.
    type Voicing = [(i16, u8, u8, u8); MAX_VOICES];
    let mut found: Vec<(u64, Voicing)> = Vec::new();
    let mut picks = [0usize; MAX_VOICES];
    'all: loop {
        let mut voicing: Voicing = [(i16::MAX, 0, 0, 0); MAX_VOICES];
        for (voice, tones) in choices.iter().enumerate() {
            let (midi, degree) = tones[picks[voice]];
            voicing[voice] = (midi, degree, voice as u8, picks[voice] as u8);
        }
        let voiced = &mut voicing[..count];
        voiced.sort_unstable_by_key(|tone| tone.0);
        if voiced.windows(2).all(|pair| pair[0].0 != pair[1].0) {
            let cost = voiced
                .iter()
                .map(|tone| u64::from((tone.0 - i16::from(request.center_midi)).unsigned_abs()))
                .sum();
            found.push((cost, voicing));
        }
        // The next choice, the last voice changing fastest.
        let mut voice = count;
        loop {
            let Some(previous) = voice.checked_sub(1) else {
                break 'all;
            };
            voice = previous;
            picks[voice] += 1;
            if picks[voice] < choices[voice].len() {
                break;
            }
            picks[voice] = 0;
        }
    }
    let sound = |voicing: &Voicing| voicing.map(|(midi, degree, ..)| (midi, degree));
    // Stable: of voicings that sound the same, the first one enumerated is kept.
    found.sort_by_key(|(cost, voicing)| (*cost, sound(voicing)));
    found.dedup_by(|a, b| sound(&a.1) == sound(&b.1));
    let limited = found.len() > MAX_CANDIDATES;
    found.truncate(MAX_CANDIDATES);
    if found.is_empty() {
        return Err(HarmonyVoicingError::NoVoicing { node: index });
    }
    let candidates = found
        .into_iter()
        .map(|(cost, voicing)| {
            let tones: Vec<_> = voicing[..count]
                .iter()
                .map(|&(_, _, voice, pick)| {
                    registers[usize::from(voice)][usize::from(pick)].clone()
                })
                .collect();
            Candidate {
                midi: voicing[..count].iter().map(|tone| tone.0).collect(),
                guide: tones
                    .iter()
                    .map(|tone| {
                        matches!(tone.role, HarmonyToneRole::Third | HarmonyToneRole::Seventh)
                    })
                    .collect(),
                tones,
                cost,
            }
        })
        .collect();
    Ok(Domain {
        candidates,
        decision,
        limited,
    })
}

/// The cost of moving every voice between two voicings, or [`FORBIDDEN`] when one leaps too far.
/// It is the same in both directions, so one table serves every edge between two nodes.
fn motion_cost(from: &Candidate, to: &Candidate, max_leap: u8, penalty: u16) -> u32 {
    let mut cost = 0;
    for (voice, (a, b)) in from.midi.iter().zip(&to.midi).enumerate() {
        let leap = (b - a).unsigned_abs();
        if leap > u16::from(max_leap) {
            return FORBIDDEN;
        }
        let weight = if from.guide[voice] || to.guide[voice] {
            2
        } else {
            1
        };
        cost += u32::from(leap) * weight;
    }
    if penalty != 0 {
        cost += u32::from(parallel_perfects(&from.midi, &to.midi)) * u32::from(penalty);
    }
    cost
}

/// Pairs of voices moving the same way from a unison, fifth or octave to the same interval.
fn parallel_perfects(from: &[i16], to: &[i16]) -> u16 {
    let mut parallels = 0;
    for low in 0..from.len() {
        let moved = to[low] - from[low];
        for high in low + 1..from.len() {
            let before = (from[high] - from[low]).rem_euclid(12);
            if moved != 0
                && matches!(before, 0 | 7)
                && moved.signum() == (to[high] - from[high]).signum()
                && before == (to[high] - to[low]).rem_euclid(12)
            {
                parallels += 1;
            }
        }
    }
    parallels
}

fn transition(
    edge: &HarmonyVoicingEdge,
    from: &Candidate,
    to: &Candidate,
) -> HarmonyVoicingTransition {
    let voices: Vec<_> = from
        .tones
        .iter()
        .zip(&to.tones)
        .enumerate()
        .map(|(voice, (a, b))| HarmonyVoiceMotion {
            voice,
            from_midi: a.pitch.to_midi() as u8,
            to_midi: b.pitch.to_midi() as u8,
            semitones: b.pitch.to_midi() - a.pitch.to_midi(),
            from_degree: a.degree,
            to_degree: b.degree,
        })
        .collect();
    HarmonyVoicingTransition {
        edge: edge.clone(),
        voices,
        parallel_perfects: parallel_perfects(&from.midi, &to.midi),
    }
}

/// Choose fixed, ordered voice identities over all supplied transitions.
/// Invalid input or an unsatisfied constraint returns no partial result.
pub fn plan_harmony_voicings(
    request: &HarmonyVoicingRequest,
) -> Result<HarmonyVoicingResult, HarmonyVoicingError> {
    plan_harmony_voicings_with(request, &mut VoicingCache::default())
}

/// As [`plan_harmony_voicings`], reusing what `cache` holds from earlier plans.
pub(super) fn plan_harmony_voicings_with(
    request: &HarmonyVoicingRequest,
    cache: &mut VoicingCache,
) -> Result<HarmonyVoicingResult, HarmonyVoicingError> {
    let n = request.nodes.len();
    if n == 0
        || n > MAX_NODES
        || request.edges.len() > MAX_EDGES
        || !(3..=5).contains(&request.voices)
        || request.high_midi > 127
        || request.low_midi > request.high_midi
        || request.high_midi - request.low_midi > 48
        || !(request.low_midi..=request.high_midi).contains(&request.center_midi)
        || request.max_leap_semitones > 24
        || request.nodes.iter().any(|node| {
            node.bass_midi.is_some_and(|p| p > 127)
                || node.melody_ceiling_midi.is_some_and(|p| p > 127)
                || node.accompaniment_floor_midi.is_some_and(|p| p > 127)
        })
        || request
            .edges
            .iter()
            .any(|edge| edge.from >= n || edge.to >= n)
    {
        return Err(HarmonyVoicingError::InvalidRequest);
    }
    let mut ids = Vec::with_capacity(n);
    let mut limited = false;
    for (index, node) in request.nodes.iter().enumerate() {
        let id = cache.domain(node, request, index)?;
        limited |= cache.domains[id].2.limited;
        ids.push(id);
    }
    let domains: Vec<Rc<Domain>> = ids.iter().map(|&id| cache.domains[id].2.clone()).collect();
    // For each node, the earlier nodes it is joined to and by how many edges. An edge from
    // a node to itself moves nothing.
    let mut links: Vec<Vec<(usize, u64)>> = vec![Vec::new(); n];
    for edge in request.edges.iter().filter(|edge| edge.from != edge.to) {
        let (earlier, later) = (edge.from.min(edge.to), edge.from.max(edge.to));
        match links[later].iter_mut().find(|(node, _)| *node == earlier) {
            Some((_, count)) => *count += 1,
            None => links[later].push((earlier, 1)),
        }
    }
    struct Path {
        choices: Vec<usize>,
        cost: u64,
    }
    let mut paths = vec![Path {
        choices: Vec::new(),
        cost: 0,
    }];
    let mut evaluated = 0;
    // Reached states as (cost, rank of the path, choice). No two paths have equal choices, so
    // the rank orders them as comparing the choices themselves would.
    let mut next: Vec<(u64, usize, usize)> = Vec::new();
    let mut totals: Vec<Option<u64>> = Vec::new();
    for (index, domain) in domains.iter().enumerate() {
        for &(earlier, _) in &links[index] {
            let rows = cache
                .motions
                .entry((
                    ids[earlier],
                    ids[index],
                    request.max_leap_semitones,
                    request.parallel_perfect_penalty,
                ))
                .or_insert_with(|| vec![None; domains[earlier].candidates.len()]);
            for path in &paths {
                let choice = path.choices[earlier];
                rows[choice].get_or_insert_with(|| {
                    let from = &domains[earlier].candidates[choice];
                    domain
                        .candidates
                        .iter()
                        .map(|to| {
                            motion_cost(
                                from,
                                to,
                                request.max_leap_semitones,
                                request.parallel_perfect_penalty,
                            )
                        })
                        .collect()
                });
            }
        }
        let tables: Vec<_> = links[index]
            .iter()
            .filter_map(|&(earlier, count)| {
                let key = (
                    ids[earlier],
                    ids[index],
                    request.max_leap_semitones,
                    request.parallel_perfect_penalty,
                );
                Some((earlier, count, cache.motions.get(&key)?))
            })
            .collect();
        paths.sort_unstable_by(|a, b| a.choices.cmp(&b.choices));
        next.clear();
        for (rank, path) in paths.iter().enumerate() {
            evaluated += domain.candidates.len();
            totals.clear();
            totals.extend(domain.candidates.iter().map(|c| Some(path.cost + c.cost)));
            for &(earlier, count, rows) in &tables {
                let Some(row) = &rows[path.choices[earlier]] else {
                    continue;
                };
                for (total, &motion) in totals.iter_mut().zip(row) {
                    *total = total
                        .filter(|_| motion != FORBIDDEN)
                        .map(|total| total + u64::from(motion) * count);
                }
            }
            next.extend(
                totals
                    .iter()
                    .enumerate()
                    .filter_map(|(choice, total)| Some(((*total)?, rank, choice))),
            );
        }
        limited |= next.len() > BEAM_WIDTH;
        if next.len() > BEAM_WIDTH {
            next.select_nth_unstable(BEAM_WIDTH - 1);
            next.truncate(BEAM_WIDTH);
        }
        if next.is_empty() {
            return Err(HarmonyVoicingError::NoPath {
                search_limited: limited,
            });
        }
        paths = next
            .iter()
            .map(|&(cost, rank, choice)| {
                let mut choices = Vec::with_capacity(n);
                choices.extend_from_slice(&paths[rank].choices);
                choices.push(choice);
                Path { choices, cost }
            })
            .collect();
    }
    let best = paths
        .iter()
        .min_by(|a, b| (a.cost, &a.choices).cmp(&(b.cost, &b.choices)))
        .ok_or(HarmonyVoicingError::NoPath {
            search_limited: limited,
        })?;
    let voicings = best
        .choices
        .iter()
        .enumerate()
        .map(|(index, &choice)| ResolvedHarmonyVoicing {
            tones: domains[index].candidates[choice].tones.clone(),
            root_decision: domains[index].decision,
            candidates_considered: domains[index].candidates.len(),
        })
        .collect();
    let transitions = request
        .edges
        .iter()
        .map(|edge| {
            transition(
                edge,
                &domains[edge.from].candidates[best.choices[edge.from]],
                &domains[edge.to].candidates[best.choices[edge.to]],
            )
        })
        .collect();
    Ok(HarmonyVoicingResult {
        contract_version: HARMONY_VOICING_CONTRACT_VERSION,
        voicings,
        transitions,
        cost: best.cost,
        search_states_evaluated: evaluated,
        search_limited: limited,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(root: &str, kind: &str, bass: Option<u8>) -> HarmonyVoicingNode {
        HarmonyVoicingNode {
            chord: serde_json::from_value(serde_json::json!({"root": root, "kind": kind}))
                .expect("a chord"),
            bass_midi: bass,
            melody_ceiling_midi: Some(76),
            accompaniment_floor_midi: None,
        }
    }

    /// One cache serves requests that differ in every field a stored value could depend on,
    /// and each plan is the one a fresh search makes.
    #[test]
    fn a_shared_cache_never_changes_a_plan() {
        let edge = |from, to, repeat_boundary| HarmonyVoicingEdge {
            from,
            to,
            repeat_boundary,
        };
        let base = HarmonyVoicingRequest {
            nodes: vec![
                node("C", "major-seventh", Some(36)),
                node("A", "minor-seventh", Some(45)),
                node("D", "minor-ninth", Some(38)),
                node("G", "dominant", Some(43)),
                node("C", "major-seventh", Some(36)),
            ],
            // A repeat back to the start, a skipped bar and a chord that follows itself.
            edges: vec![
                edge(0, 1, false),
                edge(1, 2, false),
                edge(2, 3, false),
                edge(3, 0, true),
                edge(3, 4, false),
                edge(1, 3, false),
                edge(2, 2, true),
            ],
            root_policy: HarmonyRootPolicy::Automatic,
            voices: 4,
            low_midi: 48,
            high_midi: 84,
            center_midi: 60,
            max_leap_semitones: 12,
            parallel_perfect_penalty: 0,
        };
        let changes: [fn(&mut HarmonyVoicingRequest); 12] = [
            |_| {},
            |r| r.parallel_perfect_penalty = 40,
            |r| r.max_leap_semitones = 4,
            |r| r.max_leap_semitones = 1,
            |r| r.voices = 3,
            |r| r.center_midi = 67,
            |r| r.low_midi = 52,
            |r| r.high_midi = 72,
            |r| r.root_policy = HarmonyRootPolicy::Omit,
            |r| r.nodes[2] = node("D", "dominant", None),
            |r| r.nodes[1].melody_ceiling_midi = Some(64),
            |r| r.nodes[3].accompaniment_floor_midi = Some(55),
        ];
        let mut cache = VoicingCache::default();
        let mut planned = 0;
        // Twice, so that the second round finds everything stored.
        for change in changes.iter().chain(&changes) {
            let mut request = base.clone();
            change(&mut request);
            let shared = plan_harmony_voicings_with(&request, &mut cache);
            assert_eq!(shared, plan_harmony_voicings(&request));
            planned += usize::from(shared.is_ok());
        }
        assert!(planned >= 16, "{planned}");
    }
}
