//! Concrete scales with music21 10.5.2 semantics: the diatonic modes
//! (including the hypo modes), harmonic and melodic minor, both octatonic
//! modes, whole-tone and chromatic.
//!
//! music21 builds each scale as an interval network: nodes (scale degrees)
//! joined by edges (intervals) that may hold in one direction only, as in
//! melodic minor. This module ports that network and the `ConcreteScale`
//! queries on it: `getPitches`, `pitchFromDegree`,
//! `getScaleDegreeFromPitch`, `nextPitch`, `deriveRanked` and `deriveAll`,
//! with music21's spelling simplification and octave-window rules.
//! Checked against music21 by the `scales_music21` test.

use crate::chord_identity::{STEPS, step_index};
use acorde_core::Pitch;
use serde::{Deserialize, Serialize};

const STEP_SEMITONES: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MAX_ATTEMPTS: usize = 100;

/// A scale family music21 can build on any tonic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ScaleKind {
    Major,
    Minor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
    Hypodorian,
    Hypophrygian,
    Hypolydian,
    Hypomixolydian,
    Hypoaeolian,
    Hypolocrian,
    HarmonicMinor,
    MelodicMinor,
    /// Octatonic starting with a whole step (music21's default mode).
    Octatonic,
    /// Octatonic starting with a half step (music21 `mode=1`).
    OctatonicHalfWhole,
    WholeTone,
    Chromatic,
}

impl ScaleKind {
    /// Every kind, in a fixed order.
    pub const ALL: [ScaleKind; 19] = [
        ScaleKind::Major,
        ScaleKind::Minor,
        ScaleKind::Dorian,
        ScaleKind::Phrygian,
        ScaleKind::Lydian,
        ScaleKind::Mixolydian,
        ScaleKind::Locrian,
        ScaleKind::Hypodorian,
        ScaleKind::Hypophrygian,
        ScaleKind::Hypolydian,
        ScaleKind::Hypomixolydian,
        ScaleKind::Hypoaeolian,
        ScaleKind::Hypolocrian,
        ScaleKind::HarmonicMinor,
        ScaleKind::MelodicMinor,
        ScaleKind::Octatonic,
        ScaleKind::OctatonicHalfWhole,
        ScaleKind::WholeTone,
        ScaleKind::Chromatic,
    ];

    /// The snake_case name, such as `harmonic_minor`.
    pub fn name(self) -> &'static str {
        match self {
            ScaleKind::Major => "major",
            ScaleKind::Minor => "minor",
            ScaleKind::Dorian => "dorian",
            ScaleKind::Phrygian => "phrygian",
            ScaleKind::Lydian => "lydian",
            ScaleKind::Mixolydian => "mixolydian",
            ScaleKind::Locrian => "locrian",
            ScaleKind::Hypodorian => "hypodorian",
            ScaleKind::Hypophrygian => "hypophrygian",
            ScaleKind::Hypolydian => "hypolydian",
            ScaleKind::Hypomixolydian => "hypomixolydian",
            ScaleKind::Hypoaeolian => "hypoaeolian",
            ScaleKind::Hypolocrian => "hypolocrian",
            ScaleKind::HarmonicMinor => "harmonic_minor",
            ScaleKind::MelodicMinor => "melodic_minor",
            ScaleKind::Octatonic => "octatonic",
            ScaleKind::OctatonicHalfWhole => "octatonic_half_whole",
            ScaleKind::WholeTone => "whole_tone",
            ScaleKind::Chromatic => "chromatic",
        }
    }

    /// Read a kind name; `ionian` and `aeolian` are accepted, and spaces or
    /// hyphens may stand for underscores.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase().replace([' ', '-'], "_");
        match name.as_str() {
            "ionian" => return Some(ScaleKind::Major),
            "aeolian" => return Some(ScaleKind::Minor),
            _ => {}
        }
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// Which way a scale is read; it matters for melodic minor and for the
/// order of realized pitches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleDirection {
    Ascending,
    Descending,
    /// Both directions merged, as music21's `Direction.BI`.
    Bidirectional,
}

/// What makes a pitch "the same" as a scale pitch when looking up degrees
/// or deriving scales (music21's `comparisonAttribute`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PitchComparison {
    /// Same letter and accidental (`name`).
    Name,
    /// Same pitch class (`pitchClass`).
    PitchClass,
    /// Same letter (`step`).
    Step,
}

/// Why music21 cannot answer a scale query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ScaleError {
    /// The pitches lie too far from the tonic for music21 to walk to
    /// (it gives up after 100 steps).
    CannotRealize,
    /// No scale pitch lies on the side of the origin that `nextPitch`
    /// needs.
    NoNeighbor,
}

impl std::fmt::Display for ScaleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ScaleError::CannotRealize => "the scale cannot be realized over that range",
            ScaleError::NoNeighbor => "no neighboring scale pitch",
        })
    }
}

impl std::error::Error for ScaleError {}

/// A spelled pitch in music21 terms (no microtones).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct P {
    step: i32,
    alter: i32,
    octave: i32,
}

impl P {
    fn of(pitch: &Pitch) -> Self {
        P {
            step: step_index(&pitch.step),
            alter: i32::from(pitch.alter),
            octave: i32::from(pitch.octave),
        }
    }

    fn pitch(self) -> Pitch {
        Pitch::with_alter(
            STEPS[self.step as usize].clone(),
            self.octave as i8,
            self.alter as i8,
        )
    }

    fn ps(self) -> i32 {
        (self.octave + 1) * 12 + STEP_SEMITONES[self.step as usize] + self.alter
    }

    /// music21's `Pitch.ps` setter spelling.
    fn from_ps(ps: i32) -> Self {
        const NAMES: [(i32, i32); 12] = [
            (0, 0),
            (0, 1),
            (1, 0),
            (2, -1),
            (2, 0),
            (3, 0),
            (3, 1),
            (4, 0),
            (4, 1),
            (5, 0),
            (6, -1),
            (6, 0),
        ];
        let (step, alter) = NAMES[ps.rem_euclid(12) as usize];
        P {
            step,
            alter,
            octave: ps.div_euclid(12) - 1,
        }
    }

    fn same(self, other: P, comparison: PitchComparison) -> bool {
        match comparison {
            PitchComparison::Name => self.step == other.step && self.alter == other.alter,
            PitchComparison::PitchClass => self.ps().rem_euclid(12) == other.ps().rem_euclid(12),
            PitchComparison::Step => self.step == other.step,
        }
    }

    /// `transposeBelowTarget`: down by octaves until at or below the
    /// target; with `minimize`, back up to within an octave of it.
    fn below(mut self, target: i32, minimize: bool) -> Self {
        while self.ps() - target > 0 {
            self.octave -= 1;
        }
        if minimize {
            while target - self.ps() >= 12 {
                self.octave += 1;
            }
        }
        self
    }

    /// `transposeAboveTarget`, the mirror of [`P::below`].
    fn above(mut self, target: i32, minimize: bool) -> Self {
        while self.ps() - target < 0 {
            self.octave += 1;
        }
        if minimize {
            while self.ps() - target >= 12 {
                self.octave -= 1;
            }
        }
        self
    }
}

/// A diatonic interval: staff steps and semitones, both directed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Iv {
    staff: i32,
    semitones: i32,
}

const M2: Iv = Iv {
    staff: 1,
    semitones: 2,
};
const MINOR2: Iv = Iv {
    staff: 1,
    semitones: 1,
};
const A1: Iv = Iv {
    staff: 0,
    semitones: 1,
};

impl Iv {
    fn reverse(self) -> Self {
        Iv {
            staff: -self.staff,
            semitones: -self.semitones,
        }
    }

    /// music21 `Interval._diatonicTransposePitch`.
    fn transpose(self, p: P, max_accidental: i32) -> P {
        let number = p.octave * 7 + p.step + self.staff;
        let mut out = P {
            step: number.rem_euclid(7),
            alter: 0,
            octave: number.div_euclid(7),
        };
        let mut fix = self.semitones - (out.ps() - p.ps());
        if fix != 0 {
            while fix >= 12 {
                fix -= 12;
                out.octave -= 1;
            }
            if fix.abs() > max_accidental {
                out = P::from_ps(out.ps() + fix);
            } else {
                out.alter = fix;
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Simplification {
    None,
    MaxAccidental,
    MostCommon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dir {
    Asc,
    Desc,
    Bi,
}

impl From<ScaleDirection> for Dir {
    fn from(direction: ScaleDirection) -> Self {
        match direction {
            ScaleDirection::Ascending => Dir::Asc,
            ScaleDirection::Descending => Dir::Desc,
            ScaleDirection::Bidirectional => Dir::Bi,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeId {
    Low,
    High,
    Inner(u8),
}

impl NodeId {
    fn is_terminus(self) -> bool {
        matches!(self, NodeId::Low | NodeId::High)
    }
}

#[derive(Debug, Clone)]
struct Node {
    id: NodeId,
    degree: i32,
}

#[derive(Debug, Clone)]
struct Edge {
    interval: Iv,
    direction: Dir,
    connections: Vec<(NodeId, NodeId)>,
}

impl Edge {
    fn connections(&self, direction: Dir) -> &[(NodeId, NodeId)] {
        if self.direction == direction {
            &self.connections
        } else if self.direction == Dir::Bi && direction == Dir::Asc {
            &self.connections[..1]
        } else if self.direction == Dir::Bi && direction == Dir::Desc {
            &self.connections[1..2]
        } else {
            &[]
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Altered {
    degree: i32,
    direction: Dir,
    interval: Iv,
}

type Realization = (Vec<P>, Vec<NodeId>);

/// music21 `IntervalNetwork` for the scales above.
#[derive(Debug, Clone)]
struct Network {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    octave_duplicating: bool,
    simplification: Simplification,
}

impl Network {
    fn bidirected(
        intervals: &[Iv],
        octave_duplicating: bool,
        simplification: Simplification,
    ) -> Self {
        let mut nodes = vec![Node {
            id: NodeId::Low,
            degree: 1,
        }];
        let mut edges = Vec::new();
        let mut previous = NodeId::Low;
        for (i, interval) in intervals.iter().enumerate() {
            let following = if i + 1 < intervals.len() {
                NodeId::Inner(i as u8)
            } else {
                NodeId::High
            };
            nodes.push(Node {
                id: following,
                degree: i as i32 + 2,
            });
            edges.push(Edge {
                interval: *interval,
                direction: Dir::Bi,
                connections: vec![(previous, following), (following, previous)],
            });
            previous = following;
        }
        Network {
            nodes,
            edges,
            octave_duplicating,
            simplification,
        }
    }

    /// `fillMelodicMinor`: F#/G# ascending, G/F descending.
    fn melodic_minor() -> Self {
        let inner = NodeId::Inner;
        let degrees = [
            (NodeId::Low, 1),
            (inner(0), 2),
            (inner(1), 3),
            (inner(2), 4),
            (inner(3), 5),
            (inner(4), 6),
            (inner(5), 6),
            (inner(6), 7),
            (inner(7), 7),
            (NodeId::High, 8),
        ];
        let edge = |interval, from, to, direction| Edge {
            interval,
            direction,
            connections: match direction {
                Dir::Bi => vec![(from, to), (to, from)],
                _ => vec![(from, to)],
            },
        };
        let edges = vec![
            edge(M2, NodeId::Low, inner(0), Dir::Bi),
            edge(MINOR2, inner(0), inner(1), Dir::Bi),
            edge(M2, inner(1), inner(2), Dir::Bi),
            edge(M2, inner(2), inner(3), Dir::Bi),
            edge(M2, inner(3), inner(4), Dir::Asc),
            edge(M2, inner(4), inner(6), Dir::Asc),
            edge(MINOR2, inner(6), NodeId::High, Dir::Asc),
            edge(M2, NodeId::High, inner(7), Dir::Desc),
            edge(M2, inner(7), inner(5), Dir::Desc),
            edge(MINOR2, inner(5), inner(3), Dir::Desc),
        ];
        Network {
            nodes: degrees
                .into_iter()
                .map(|(id, degree)| Node { id, degree })
                .collect(),
            edges,
            octave_duplicating: true,
            simplification: Simplification::None,
        }
    }

    fn node(&self, id: NodeId) -> &Node {
        self.nodes
            .iter()
            .find(|n| n.id == id)
            .expect("node ids come from this network")
    }

    fn degree_of(&self, id: NodeId, equate_termini: bool) -> i32 {
        if equate_termini && id == NodeId::High {
            self.node(NodeId::Low).degree
        } else {
            self.node(id).degree
        }
    }

    fn degree_modulus(&self, degree: i32) -> i32 {
        let min = self.nodes.iter().map(|n| n.degree).min().unwrap_or(1);
        let max = self.nodes.iter().map(|n| n.degree).max().unwrap_or(1);
        (degree - 1).rem_euclid(max - min) + min
    }

    /// `nodeNameToNodes` for an integer degree (moduli permitted).
    fn nodes_of_degree(&self, degree: i32, equate_termini: bool) -> Vec<NodeId> {
        let find = |target: i32| -> Vec<NodeId> {
            self.nodes
                .iter()
                .filter(|n| self.degree_of(n.id, equate_termini) == target)
                .map(|n| n.id)
                .collect()
        };
        let exact = find(degree);
        if exact.is_empty() {
            find(self.degree_modulus(degree))
        } else {
            exact
        }
    }

    fn first_node_of_degree(&self, degree: i32) -> NodeId {
        self.nodes_of_degree(degree, true)
            .first()
            .copied()
            .unwrap_or(NodeId::Low)
    }

    fn edge_directions(&self, id: NodeId) -> Vec<Dir> {
        self.edges
            .iter()
            .filter(|e| e.connections.iter().any(|&(x, y)| x == id || y == id))
            .map(|e| e.direction)
            .collect()
    }

    /// `getNext`: the first edge leaving `node` in `direction`.
    fn next(&self, node: NodeId, direction: Dir) -> Result<(Iv, NodeId), ScaleError> {
        let source = match (node, direction) {
            (NodeId::Low, Dir::Desc) => NodeId::High,
            (NodeId::High, Dir::Asc) => NodeId::Low,
            _ => node,
        };
        self.edges
            .iter()
            .find_map(|e| {
                e.connections(direction)
                    .iter()
                    .find(|(src, _)| *src == source)
                    .map(|&(_, dst)| (e.interval, dst))
            })
            .ok_or(ScaleError::CannotRealize)
    }

    /// `transposePitchAndApplySimplification`.
    fn step(&self, interval: Iv, p: P) -> P {
        match self.simplification {
            Simplification::MaxAccidental => interval.transpose(p, 1),
            Simplification::None => interval.transpose(p, 4),
            Simplification::MostCommon => {
                let mut out = interval.transpose(p, 4);
                if out.alter != 0 {
                    let odd = matches!((out.step, out.alter), (2, 1) | (6, 1) | (0, -1) | (3, -1));
                    if out.alter.abs() >= 2 || odd {
                        out = P::from_ps(out.ps());
                    }
                    match (out.step, out.alter) {
                        (1, 1) => (out.step, out.alter) = (2, -1),
                        (5, 1) => (out.step, out.alter) = (6, -1),
                        (4, -1) => (out.step, out.alter) = (3, 1),
                        (1, -1) => (out.step, out.alter) = (0, 1),
                        _ => {}
                    }
                }
                out
            }
        }
    }

    fn process_altered(&self, node: NodeId, p: P, direction: Dir, altered: &[Altered]) -> P {
        let degree = self.node(node).degree;
        match altered.iter().find(|a| a.degree == degree) {
            Some(a)
                if a.direction == direction
                    || (direction == Dir::Bi && a.direction != Dir::Bi)
                    || (direction != Dir::Bi && a.direction == Dir::Bi) =>
            {
                self.step(a.interval, p)
            }
            _ => p,
        }
    }

    fn unaltered(&self, p: P, node: NodeId, altered: &[Altered]) -> P {
        let degree = self.node(node).degree;
        match altered.iter().find(|a| a.degree == degree) {
            Some(a) => self.step(a.interval.reverse(), p),
            None => p,
        }
    }

    fn realize_ascending(
        &self,
        reference: P,
        node: NodeId,
        mut min: Option<i32>,
        mut max: Option<i32>,
        altered: &[Altered],
        fill: bool,
    ) -> Result<Realization, ScaleError> {
        if fill && min.is_none() && max.is_none() {
            let (low, high) = self.realize_min_max(reference, node, altered)?;
            (min, max) = (Some(low), Some(high));
        }
        let mut p = self.unaltered(reference, node, altered);
        if self.octave_duplicating
            && let Some(low) = min
        {
            p = p.below(low, true);
        }
        let mut n = node;
        let mut collected = p;
        let (mut post, mut ids) = (Vec::new(), Vec::new());
        let mut attempts = 0;
        while attempts < MAX_ATTEMPTS {
            attempts += 1;
            if in_range(collected.ps(), min, max) {
                post.push(collected);
                ids.push(n);
            }
            if max.is_some_and(|high| p.ps() >= high) {
                break;
            }
            if n == NodeId::High {
                if max.is_none() {
                    break;
                }
                n = NodeId::Low;
            }
            let (interval, following) = self.next(n, Dir::Asc)?;
            n = following;
            p = self.step(interval, p);
            collected = self.process_altered(n, p, Dir::Asc, altered);
        }
        if attempts >= MAX_ATTEMPTS {
            return Err(ScaleError::CannotRealize);
        }
        Ok((post, ids))
    }

    #[allow(clippy::too_many_arguments)]
    fn realize_descending(
        &self,
        reference: P,
        node: NodeId,
        mut min: Option<i32>,
        mut max: Option<i32>,
        altered: &[Altered],
        include_first: bool,
        fill: bool,
    ) -> Result<Realization, ScaleError> {
        if fill && min.is_none() && max.is_none() {
            let (low, high) = self.realize_min_max(reference, node, altered)?;
            (min, max) = (Some(low), Some(high));
        }
        let mut p = self.unaltered(reference, node, altered);
        if self.octave_duplicating
            && let Some(high) = max
        {
            p = p.above(high, true);
        }
        let mut n = node;
        let mut collected = p;
        let (mut pre, mut ids) = (Vec::new(), Vec::new());
        let mut first = true;
        loop {
            if in_range(p.ps(), min, max) && (!first || include_first) {
                pre.push(collected);
                ids.push(n);
            }
            first = false;
            if min.is_some_and(|low| p.ps() <= low) {
                break;
            }
            if n == NodeId::Low {
                if min.is_none() {
                    break;
                }
                n = NodeId::High;
            }
            let (interval, following) = self.next(n, Dir::Desc)?;
            n = following;
            p = self.step(interval.reverse(), p);
            collected = self.process_altered(n, p, Dir::Desc, altered);
        }
        pre.reverse();
        ids.reverse();
        Ok((pre, ids))
    }

    /// `realizeMinMax`: the lowest and highest pitch space values of one
    /// cycle of the network around the reference.
    fn realize_min_max(
        &self,
        reference: P,
        node: NodeId,
        altered: &[Altered],
    ) -> Result<(i32, i32), ScaleError> {
        let (post, _) = self.realize_ascending(reference, node, None, None, altered, false)?;
        let (pre, _) =
            self.realize_descending(reference, node, None, None, altered, false, false)?;
        let merged: Vec<P> = pre.into_iter().chain(post).collect();
        let (Some(first), Some(last)) = (merged.first(), merged.last()) else {
            return Err(ScaleError::CannotRealize);
        };
        let (low, high) = (first.ps() - 12, last.ps() + 12);
        let (post, post_ids) =
            self.realize_ascending(reference, node, Some(low), Some(high), altered, false)?;
        let (pre, pre_ids) =
            self.realize_descending(reference, node, Some(low), Some(high), altered, true, false)?;
        let (Some(last), Some(first)) = (post.last(), post.first()) else {
            return Err(ScaleError::CannotRealize);
        };
        let (mut min, mut max) = (last.ps(), first.ps());
        for p in one_cycle(&post, &post_ids)
            .into_iter()
            .chain(one_cycle(&pre, &pre_ids))
        {
            if p.ps() < min {
                min = p.ps();
            }
            if p.ps() > max {
                max = p.ps();
            }
        }
        Ok((min, max))
    }

    #[allow(clippy::too_many_arguments)]
    fn realize(
        &self,
        reference: P,
        node: NodeId,
        min: Option<i32>,
        max: Option<i32>,
        direction: Dir,
        altered: &[Altered],
        reverse: bool,
    ) -> Result<Realization, ScaleError> {
        let (mut pitches, mut ids) = if self.octave_duplicating {
            match direction {
                Dir::Asc => {
                    let reference = min.map_or(reference, |low| reference.below(low, false));
                    self.realize_ascending(reference, node, min, max, altered, true)?
                }
                Dir::Desc => {
                    let reference = max.map_or(reference, |high| reference.above(high, false));
                    self.realize_descending(reference, node, min, max, altered, true, true)?
                }
                Dir::Bi => {
                    let a = min.map_or(reference, |low| reference.below(low, false));
                    let (post, post_ids) =
                        self.realize_ascending(a, node, min, max, altered, false)?;
                    let b = max.map_or(reference, |high| reference.above(high, false));
                    let (pre, pre_ids) =
                        self.realize_descending(b, node, min, max, altered, true, false)?;
                    let mut found: Vec<P> = Vec::new();
                    let mut merged = (Vec::new(), Vec::new());
                    let mut i = 0;
                    while i < post.len() || i < pre.len() {
                        if i < post.len() && !found.contains(&post[i]) {
                            found.push(post[i]);
                            merged.0.push(post[i]);
                            merged.1.push(post_ids[i]);
                        }
                        if i < pre.len() && !found.contains(&pre[i]) {
                            found.push(pre[i]);
                            merged.0.push(pre[i]);
                            merged.1.push(pre_ids[i]);
                        }
                        i += 1;
                    }
                    merged
                }
            }
        } else {
            let (post, post_ids) =
                self.realize_ascending(reference, node, min, max, altered, false)?;
            let (mut pre, mut pre_ids) =
                self.realize_descending(reference, node, min, max, altered, false, false)?;
            pre.extend(post);
            pre_ids.extend(post_ids);
            (pre, pre_ids)
        };
        if reverse {
            pitches.reverse();
            ids.reverse();
        }
        Ok((pitches, ids))
    }

    /// `getRelativeNodeId`: every node whose realization within an octave
    /// of the target matches it.
    fn relative_nodes(
        &self,
        reference: P,
        node: NodeId,
        target: P,
        comparison: impl Fn(P, P) -> bool,
        direction: Dir,
        altered: &[Altered],
    ) -> Result<Vec<NodeId>, ScaleError> {
        let (pitches, ids) = self.realize(
            reference,
            node,
            Some(target.ps() - 12),
            Some(target.ps() + 12),
            direction,
            altered,
            false,
        )?;
        let mut found = Vec::new();
        for (p, id) in pitches.into_iter().zip(ids) {
            if comparison(target, p) && !found.contains(&id) {
                found.push(id);
            }
        }
        Ok(found)
    }

    /// `getNeighborNodeIds`: the nodes just below and above the target.
    ///
    /// music21 calls it without altered degrees, but its realization cache
    /// ignores them and `nextPitch` has just realized the same range with
    /// them, so the altered realization is what it reads.
    fn neighbors(
        &self,
        reference: P,
        node: NodeId,
        target: P,
        direction: Dir,
        altered: &[Altered],
    ) -> Result<Option<(Option<NodeId>, NodeId)>, ScaleError> {
        let (pitches, ids) = self.realize(
            reference,
            node,
            Some(target.ps() - 12),
            Some(target.ps() + 12),
            direction,
            altered,
            false,
        )?;
        let mut low = None;
        for (p, id) in pitches.into_iter().zip(ids) {
            if target.ps() < p.ps() {
                return Ok(Some((low, id)));
            }
            low = Some(id);
        }
        Ok(None)
    }

    /// `getPitchFromNodeDegree` with no range.
    fn pitch_from_degree(
        &self,
        reference: P,
        reference_degree: i32,
        degree: i32,
        direction: Dir,
        altered: &[Altered],
        equate_termini: bool,
    ) -> Result<Option<P>, ScaleError> {
        let start = self.first_node_of_degree(reference_degree);
        let targets = self.nodes_of_degree(degree, equate_termini);
        let target = if targets.len() == 1 || targets == [NodeId::Low, NodeId::High] {
            targets[0]
        } else {
            targets
                .iter()
                .copied()
                .find(|&id| self.edge_directions(id).contains(&direction))
                .or(targets.first().copied())
                .ok_or(ScaleError::CannotRealize)?
        };
        let (pitches, ids) =
            self.realize(reference, start, None, None, direction, altered, false)?;
        Ok(pitches.into_iter().zip(ids).find_map(|(p, id)| {
            (id == target || (equate_termini && id.is_terminus() && target.is_terminus()))
                .then_some(p)
        }))
    }

    /// `nextPitch`, as `ConcreteScale.nextPitch` calls it (`getNeighbor`
    /// looks against the direction of motion).
    fn next_pitch(
        &self,
        reference: P,
        reference_degree: i32,
        origin: P,
        direction: Dir,
        steps: u32,
        altered: &[Altered],
    ) -> Result<Option<P>, ScaleError> {
        let start = self.first_node_of_degree(reference_degree);
        let neighbor_below = direction == Dir::Asc;
        let found = self.relative_nodes(
            reference,
            start,
            origin,
            |a, b| a.ps() == b.ps(),
            direction,
            altered,
        )?;
        let (node, used_neighbor) = match found.first() {
            Some(&id) => (id, false),
            None => {
                let (low, high) = self
                    .neighbors(reference, start, origin, direction, altered)?
                    .ok_or(ScaleError::NoNeighbor)?;
                let id = if neighbor_below { low } else { Some(high) };
                (id.ok_or(ScaleError::NoNeighbor)?, true)
            }
        };
        let mut p = self
            .pitch_from_degree(
                reference,
                reference_degree,
                self.node(node).degree,
                direction,
                &[],
                true,
            )?
            .ok_or(ScaleError::NoNeighbor)?;
        p.octave = origin.octave;
        let degree = self.degree_of(node, true);
        let alter = altered
            .iter()
            .find(|a| a.degree == degree)
            .map_or(0, |a| a.interval.semitones);
        if (used_neighbor && neighbor_below) || (!used_neighbor && direction == Dir::Asc) {
            while p.ps() + alter > origin.ps() {
                p.octave -= 1;
            }
        } else {
            while p.ps() + alter < origin.ps() {
                p.octave += 1;
            }
        }
        let mut n = node;
        let mut collected = None;
        for _ in 0..steps {
            let (interval, following) = self.next(n, direction)?;
            n = following;
            p = if direction == Dir::Asc {
                self.step(interval, p)
            } else {
                self.step(interval.reverse(), p)
            };
            collected = Some(self.process_altered(n, p, direction, altered));
        }
        Ok(collected)
    }
}

fn in_range(ps: i32, min: Option<i32>, max: Option<i32>) -> bool {
    min.is_none_or(|low| ps >= low) && max.is_none_or(|high| ps <= high)
}

/// The pitches from the first terminus after the start through the next
/// terminus, as `realizeMinMax` collects them.
fn one_cycle(pitches: &[P], ids: &[NodeId]) -> Vec<P> {
    let mut out = Vec::new();
    let mut collect = false;
    for (i, (&p, id)) in pitches.iter().zip(ids).enumerate() {
        if i == 0 && id.is_terminus() {
            continue;
        } else if id.is_terminus() && collect {
            out.push(p);
            break;
        } else if id.is_terminus() {
            collect = true;
        }
        if collect {
            out.push(p);
        }
    }
    out
}

/// A scale of a given kind on a tonic, as music21's `ConcreteScale`
/// subclasses (`MajorScale('E-4')`, `OctatonicScale('C4', mode=1)`, ...).
///
/// Microtones are ignored. music21 treats a tonic without an octave as
/// octave 4.
#[derive(Debug, Clone)]
pub struct ConcreteScale {
    kind: ScaleKind,
    tonic: Pitch,
    network: Network,
    tonic_degree: i32,
    altered: Vec<Altered>,
}

/// The tonic names music21 tries when deriving a scale from pitches.
const SCALE_STARTS: [(i32, i32); 15] = [
    (0, 0),
    (0, 1),
    (1, -1),
    (1, 0),
    (1, 1),
    (2, -1),
    (2, 0),
    (3, 0),
    (3, 1),
    (4, 0),
    (4, 1),
    (5, 0),
    (6, -1),
    (6, 0),
    (0, -1),
];

impl ConcreteScale {
    pub fn new(kind: ScaleKind, tonic: Pitch) -> Self {
        const DIATONIC: [Iv; 7] = [M2, M2, MINOR2, M2, M2, M2, MINOR2];
        let rotated = |by: usize| {
            let mut list = DIATONIC.to_vec();
            list.rotate_left(by);
            Network::bidirected(&list, true, Simplification::None)
        };
        let mut tonic_degree = 1;
        let mut altered = Vec::new();
        let network = match kind {
            ScaleKind::Major => rotated(0),
            ScaleKind::Dorian => rotated(1),
            ScaleKind::Phrygian => rotated(2),
            ScaleKind::Lydian => rotated(3),
            ScaleKind::Mixolydian => rotated(4),
            ScaleKind::Minor => rotated(5),
            ScaleKind::Locrian => rotated(6),
            ScaleKind::Hypodorian
            | ScaleKind::Hypophrygian
            | ScaleKind::Hypolydian
            | ScaleKind::Hypomixolydian
            | ScaleKind::Hypoaeolian
            | ScaleKind::Hypolocrian => {
                tonic_degree = 4;
                rotated(match kind {
                    ScaleKind::Hypodorian => 5,
                    ScaleKind::Hypophrygian => 6,
                    ScaleKind::Hypolydian => 0,
                    ScaleKind::Hypomixolydian => 1,
                    ScaleKind::Hypoaeolian => 2,
                    _ => 3,
                })
            }
            ScaleKind::HarmonicMinor => {
                altered.push(Altered {
                    degree: 7,
                    direction: Dir::Bi,
                    interval: A1,
                });
                rotated(5)
            }
            ScaleKind::MelodicMinor => Network::melodic_minor(),
            ScaleKind::Octatonic | ScaleKind::OctatonicHalfWhole => {
                let mut list = [M2, MINOR2, M2, MINOR2, M2, MINOR2, M2, MINOR2];
                if kind == ScaleKind::OctatonicHalfWhole {
                    list.rotate_left(1);
                }
                Network::bidirected(&list, true, Simplification::MaxAccidental)
            }
            ScaleKind::WholeTone => {
                Network::bidirected(&[M2; 6], false, Simplification::MaxAccidental)
            }
            ScaleKind::Chromatic => {
                Network::bidirected(&[MINOR2; 12], false, Simplification::MostCommon)
            }
        };
        ConcreteScale {
            kind,
            tonic,
            network,
            tonic_degree,
            altered,
        }
    }

    pub fn kind(&self) -> ScaleKind {
        self.kind
    }

    pub fn tonic(&self) -> &Pitch {
        &self.tonic
    }

    /// music21 `getPitches(minPitch, maxPitch, direction)`. With no range,
    /// one octave (one cycle for whole-tone and chromatic) from the tonic;
    /// a range given high-to-low with no direction is read downwards.
    pub fn pitches(
        &self,
        min: Option<&Pitch>,
        max: Option<&Pitch>,
        direction: Option<ScaleDirection>,
    ) -> Result<Vec<Pitch>, ScaleError> {
        let (mut min, mut max) = (min.map(P::of), max.map(P::of));
        let reverse = match (min, max) {
            (Some(low), Some(high)) if low.ps() > high.ps() && direction.is_none() => {
                std::mem::swap(&mut min, &mut max);
                true
            }
            _ => direction == Some(ScaleDirection::Descending),
        };
        let direction = direction.map_or(Dir::Asc, Dir::from);
        let start = self.network.first_node_of_degree(self.tonic_degree);
        let (pitches, _) = self.network.realize(
            P::of(&self.tonic),
            start,
            min.map(P::ps),
            max.map(P::ps),
            direction,
            &self.altered,
            reverse,
        )?;
        Ok(pitches.into_iter().map(P::pitch).collect())
    }

    /// music21 `pitchFromDegree(degree, direction=..., equateTermini=...)`.
    /// Degrees wrap around the scale; `None` when the degree does not occur
    /// in that direction (music21 itself raises `AttributeError` there).
    pub fn pitch_from_degree(
        &self,
        degree: i32,
        direction: ScaleDirection,
        equate_termini: bool,
    ) -> Result<Option<Pitch>, ScaleError> {
        Ok(self
            .network
            .pitch_from_degree(
                P::of(&self.tonic),
                self.tonic_degree,
                degree,
                direction.into(),
                &self.altered,
                equate_termini,
            )?
            .map(P::pitch))
    }

    /// music21 `getScaleDegreeFromPitch(pitch, direction,
    /// comparisonAttribute)`: the degree of the scale pitch within an
    /// octave of `pitch` that matches it. When several degrees match (only
    /// possible with [`PitchComparison::Step`]) music21 picks one at random;
    /// this returns the lowest-sounding match.
    pub fn scale_degree_from_pitch(
        &self,
        pitch: &Pitch,
        direction: ScaleDirection,
        comparison: PitchComparison,
    ) -> Result<Option<i32>, ScaleError> {
        let start = self.network.first_node_of_degree(self.tonic_degree);
        let found = self.network.relative_nodes(
            P::of(&self.tonic),
            start,
            P::of(pitch),
            |a, b| a.same(b, comparison),
            direction.into(),
            &self.altered,
        )?;
        Ok(found.first().map(|&id| self.network.degree_of(id, true)))
    }

    /// music21 `nextPitch(origin, direction=steps)`: the scale pitch `steps`
    /// scale steps above (positive) or below (negative) `origin`. An origin
    /// off the scale starts from the scale pitch just below it (ascending)
    /// or above it (descending). `None` when `steps` is 0.
    pub fn next_pitch(&self, origin: &Pitch, steps: i32) -> Result<Option<Pitch>, ScaleError> {
        let direction = if steps > 0 { Dir::Asc } else { Dir::Desc };
        Ok(self
            .network
            .next_pitch(
                P::of(&self.tonic),
                self.tonic_degree,
                P::of(origin),
                direction,
                steps.unsigned_abs(),
                &self.altered,
            )?
            .map(P::pitch))
    }

    /// music21 `deriveRanked(pitches, resultsReturned)`: tonics of scales of
    /// this kind ranked by how many of `pitches` they hold (pitch-class
    /// comparison), as `(count, tonic)`. Tonics are music21's fifteen
    /// starting names at octave 4; note that for the hypo modes music21
    /// reports the scale's lowest degree, not its tonic.
    pub fn derive_ranked(
        &self,
        pitches: &[Pitch],
        results: usize,
    ) -> Result<Vec<(usize, Pitch)>, ScaleError> {
        let targets: Vec<P> = pitches.iter().map(P::of).collect();
        let mut ranked = self.find(&targets)?;
        ranked.truncate(results);
        Ok(ranked)
    }

    /// music21 `deriveAll(pitches)`: tonics of every scale of this kind
    /// holding all of `pitches` (pitch-class comparison).
    pub fn derive_all(&self, pitches: &[Pitch]) -> Result<Vec<Pitch>, ScaleError> {
        let mut targets: Vec<P> = Vec::new();
        for p in pitches.iter().map(P::of) {
            if !targets
                .iter()
                .any(|t| t.same(p, PitchComparison::PitchClass))
            {
                targets.push(p);
            }
        }
        Ok(self
            .find(&targets)?
            .into_iter()
            .filter(|(count, _)| *count == targets.len())
            .map(|(_, tonic)| tonic)
            .collect())
    }

    /// `IntervalNetwork.find`: match counts for every starting name, most
    /// first; ties keep the reverse of the starting-name order.
    fn find(&self, targets: &[P]) -> Result<Vec<(usize, Pitch)>, ScaleError> {
        let Some(min) = targets.iter().map(|t| t.ps()).min() else {
            return Ok(Vec::new());
        };
        let max = targets.iter().map(|t| t.ps()).max().unwrap_or(min);
        let mut counts = Vec::new();
        for (step, alter) in SCALE_STARTS {
            let start = P {
                step,
                alter,
                octave: 4,
            };
            let (realized, _) = self.network.realize(
                start,
                NodeId::Low,
                Some(min),
                Some(max),
                Dir::Asc,
                &self.altered,
                false,
            )?;
            let matched = targets
                .iter()
                .filter(|t| {
                    realized
                        .iter()
                        .any(|p| p.same(**t, PitchComparison::PitchClass))
                })
                .count();
            counts.push((matched, start));
        }
        counts.sort_by_key(|(count, p)| (*count, p.ps()));
        counts.reverse();
        Ok(counts.into_iter().map(|(c, p)| (c, p.pitch())).collect())
    }
}

/// Read a pitch name such as `E-4`, `Eb4`, `f#`, `C##3` or `B--`; the
/// octave defaults to 4, as music21's implicit octave.
pub fn parse_pitch_name(text: &str) -> Option<Pitch> {
    let text = text.trim();
    let mut chars = text.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let step = STEPS.iter().position(|s| s.to_char() == letter)?;
    let rest = chars.as_str();
    let digits = rest
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (accidentals, octave) = rest.split_at(digits);
    let mut alter = 0i8;
    for c in accidentals.chars() {
        alter += match c {
            '#' => 1,
            '-' | 'b' => -1,
            _ => return None,
        };
    }
    if alter.abs() > 4 {
        return None;
    }
    let octave = if octave.is_empty() {
        4
    } else {
        octave.parse().ok()?
    };
    Some(Pitch::with_alter(STEPS[step].clone(), octave, alter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pitch_names_and_kinds() {
        let name = |t: &str| parse_pitch_name(t).map(|p| (P::of(&p).ps(), p.alter));
        assert_eq!(name("E-4"), Some((63, -1)));
        assert_eq!(name("eb"), Some((63, -1)));
        assert_eq!(name("C##3"), Some((50, 2)));
        assert_eq!(name("H4"), None);
        assert_eq!(name("C#####4"), None);
        assert_eq!(name("Cx4"), None);
        assert_eq!(
            ScaleKind::parse("Harmonic minor"),
            Some(ScaleKind::HarmonicMinor)
        );
        assert_eq!(ScaleKind::parse("aeolian"), Some(ScaleKind::Minor));
        assert_eq!(ScaleKind::parse("ionian"), Some(ScaleKind::Major));
        assert_eq!(ScaleKind::parse("bebop"), None);
        for kind in ScaleKind::ALL {
            assert_eq!(ScaleKind::parse(kind.name()), Some(kind));
        }
        let scale = ConcreteScale::new(ScaleKind::Major, parse_pitch_name("C4").unwrap());
        assert_eq!(scale.kind(), ScaleKind::Major);
        assert_eq!(
            scale.next_pitch(&parse_pitch_name("D4").unwrap(), 0),
            Ok(None)
        );
        assert!(scale.derive_all(&[]).unwrap().is_empty());
        assert_eq!(
            ScaleError::NoNeighbor.to_string(),
            "no neighboring scale pitch"
        );
        assert!(!ScaleError::CannotRealize.to_string().is_empty());
    }
}
