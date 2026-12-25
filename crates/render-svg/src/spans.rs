//! Collision-lane allocation for score spans.

use std::cell::RefCell;
use std::collections::HashMap;

use acorde_core::{Duration, Score};
use acorde_layout::{
    GlyphCollisionClass, GlyphCollisionDirection, GlyphMetrics, GlyphPlacement, LayoutResult,
    NoteAddr, SpanMark,
};

use crate::SVG_ANNOTATION_COLLISION_GAP_PX;
use crate::collision::CollisionOwner;
use crate::render::{NotePoints, NoteTipMap};

type SlurEnds = ([usize; 5], [usize; 5]);

/// The typed slurs of a layout and the slur spans of the same pairs of notes, so
/// that asking for one slur's side does not search every slur of the score.
struct SlurSides {
    layout: (usize, usize, usize, usize),
    /// Per pair of notes, in source order: each typed slur's authored side.
    typed: HashMap<SlurEnds, Vec<Option<bool>>>,
    /// Per pair with a typed slur, the indices of its slur spans, ascending.
    spans: HashMap<SlurEnds, Vec<usize>>,
}

fn slur_ends(start: &NoteAddr, end: &NoteAddr) -> SlurEnds {
    let key = |a: &NoteAddr| [a.part, a.staff, a.measure, a.voice, a.note];
    (key(start), key(end))
}

fn layout_identity(layout: &LayoutResult) -> (usize, usize, usize, usize) {
    (
        layout.spans.as_ptr() as usize,
        layout.spans.len(),
        layout.typed_spanners.as_ptr() as usize,
        layout.typed_spanners.len(),
    )
}

impl SlurSides {
    fn new(layout: &LayoutResult) -> Self {
        let mut typed: HashMap<SlurEnds, Vec<Option<bool>>> = HashMap::new();
        for slur in layout
            .typed_spanners
            .iter()
            .filter(|span| span.kind == acorde_core::NotationSpannerKind::Slur)
        {
            typed
                .entry(slur_ends(&slur.start, &slur.end))
                .or_default()
                .push(match slur.placement.as_deref() {
                    Some("above") => Some(true),
                    Some("below") => Some(false),
                    _ => None,
                });
        }
        let mut spans: HashMap<SlurEnds, Vec<usize>> = HashMap::new();
        for (index, span) in layout.spans.iter().enumerate() {
            if let SpanMark::Slur { start, end } = span {
                let ends = slur_ends(start, end);
                if typed.contains_key(&ends) {
                    spans.entry(ends).or_default().push(index);
                }
            }
        }
        Self {
            layout: layout_identity(layout),
            typed,
            spans,
        }
    }

    /// Different numbered slurs may share both endpoints but have opposite sides.
    /// `resolve_spans` appends typed slurs in their source order, so the slur span at
    /// `span_index` belongs to the typed slur of the same occurrence.
    fn side(&self, start: &NoteAddr, end: &NoteAddr, span_index: usize) -> Option<bool> {
        let ends = slur_ends(start, end);
        let typed = self.typed.get(&ends)?;
        let occurrence = self
            .spans
            .get(&ends)
            .map_or(0, |spans| spans.partition_point(|&i| i < span_index));
        typed.get(occurrence).copied().flatten()
    }
}

thread_local! {
    static SLUR_SIDES: RefCell<Option<SlurSides>> = const { RefCell::new(None) };
}

/// Keeps the slur index of `layout` until dropped. Borrowing the layout for the
/// guard's lifetime keeps its buffers alive, so no other layout can take their address.
pub(crate) struct SlurSidesScope<'layout> {
    previous: Option<SlurSides>,
    _layout: std::marker::PhantomData<&'layout LayoutResult>,
}

impl<'layout> SlurSidesScope<'layout> {
    pub(crate) fn new(layout: &'layout LayoutResult) -> Self {
        Self {
            previous: SLUR_SIDES.with(|sides| sides.replace(Some(SlurSides::new(layout)))),
            _layout: std::marker::PhantomData,
        }
    }
}

impl Drop for SlurSidesScope<'_> {
    fn drop(&mut self) {
        SLUR_SIDES.with(|sides| sides.replace(self.previous.take()));
    }
}

/// The side a typed slur was written on, when it states one.
fn authored_slur_side(
    layout: &LayoutResult,
    start: &NoteAddr,
    end: &NoteAddr,
    span_index: usize,
) -> Option<bool> {
    SLUR_SIDES.with(|sides| match &*sides.borrow() {
        Some(sides) if sides.layout == layout_identity(layout) => {
            sides.side(start, end, span_index)
        }
        _ => SlurSides::new(layout).side(start, end, span_index),
    })
}

/// Conventional single-voice slurs sit opposite stems. For a lower voice,
/// keep the slur below the staff to distinguish it from the upper voice;
/// a single-voice phrase with mixed stem directions uses the upper side.
#[allow(clippy::too_many_arguments)]
pub(crate) fn slur_above(
    score: &Score,
    layout: &LayoutResult,
    points: &NotePoints,
    start: &NoteAddr,
    end: &NoteAddr,
    up1: bool,
    up2: bool,
    span_index: usize,
) -> bool {
    if let Some(above) = authored_slur_side(layout, start, end, span_index) {
        return above;
    }
    // A slur climbing from a note drawn on a lower staff to one drawn on a
    // higher staff, such as a bass note joined to the top of a rising
    // arpeggio, arches over the climb rather than under the bass. Each staff
    // numbers its own voices, so the climb may join two first voices.
    if crate::render::measured_print_active()
        && start.part == end.part
        && (start.voice != end.voice || start.staff != end.staff)
        && let (Some(low), Some(high)) = (physical_staff(score, start), physical_staff(score, end))
        && low > high
    {
        return true;
    }
    if start.voice != end.voice {
        return start.voice == 0;
    }
    if start.voice > 0 {
        return false;
    }
    if !(up1 && up2) {
        return true;
    }
    if start.part != end.part || start.staff != end.staff {
        return false;
    }
    if has_overlapping_lower_voice(score, start, end) {
        return true;
    }
    let lower = (start.measure, start.note).min((end.measure, end.note));
    let upper = (start.measure, start.note).max((end.measure, end.note));
    (lower.0..=upper.0)
        .flat_map(|measure| points.in_measure(start.part, measure))
        .any(|(&(part, staff, measure, voice, index), &(_, _, up, _))| {
            if up
                || part != start.part
                || staff != start.staff
                || voice != start.voice
                || (measure, index) <= lower
                || (measure, index) >= upper
            {
                return false;
            }
            score
                .parts
                .get(part)
                .and_then(|p| p.staves.get(staff))
                .and_then(|s| s.measures.get(measure))
                .and_then(|m| m.voices.get(voice))
                .and_then(|v| v.get(index))
                .is_some_and(|note| {
                    !note.is_rest
                        && note.cross_staff.is_none()
                        && !matches!(
                            note.duration,
                            Duration::Whole | Duration::Breve | Duration::Longa
                        )
                })
        })
}

/// The staff a note is drawn on, following a cross-staff move.
pub(crate) fn physical_staff(score: &Score, address: &NoteAddr) -> Option<usize> {
    let note = score
        .parts
        .get(address.part)?
        .staves
        .get(address.staff)?
        .measures
        .get(address.measure)?
        .voices
        .get(address.voice)?
        .get(address.note)?;
    Some(
        note.cross_staff
            .as_ref()
            .map_or(address.staff, |c| c.target_staff),
    )
}

/// Detect another written voice sounding below the slurred first voice at the same time.
/// The merge scan is linear in the number of notes, including for untrusted scores.
fn has_overlapping_lower_voice(score: &Score, start: &NoteAddr, end: &NoteAddr) -> bool {
    let Some(staff) = score
        .parts
        .get(start.part)
        .and_then(|p| p.staves.get(start.staff))
    else {
        return false;
    };
    if start.measure > end.measure {
        return false;
    }
    for mi in start.measure..=end.measure.min(staff.measures.len().saturating_sub(1)) {
        let Some(measure) = staff.measures.get(mi) else {
            break;
        };
        let mut time = 0.0;
        let mut upper = Vec::new();
        for (index, note) in measure.voices[start.voice].iter().enumerate() {
            if note.is_grace || note.is_cue {
                continue;
            }
            let end_time = time + note.beats();
            let in_span = (mi != start.measure || index >= start.note)
                && (mi != end.measure || index <= end.note);
            if in_span
                && !note.is_rest
                && note.cross_staff.is_none()
                && let Some(lowest) = note.pitches.iter().map(|p| p.to_midi_cents()).min()
            {
                upper.push((time, end_time, lowest));
            }
            time = end_time;
        }
        for (voice_index, voice) in measure.voices.iter().enumerate() {
            if voice_index == start.voice {
                continue;
            }
            let mut time = 0.0;
            let mut upper_index = 0;
            for note in voice {
                if note.is_grace || note.is_cue {
                    continue;
                }
                let end_time = time + note.beats();
                while upper_index < upper.len() && upper[upper_index].1 <= time + 1e-9 {
                    upper_index += 1;
                }
                if !note.is_rest && note.cross_staff.is_none() {
                    let low = note.pitches.iter().map(|p| p.to_midi_cents()).min();
                    let mut index = upper_index;
                    while index < upper.len() && upper[index].0 < end_time - 1e-9 {
                        if low.is_some_and(|pitch| pitch < upper[index].2) {
                            return true;
                        }
                        index += 1;
                    }
                }
                time = end_time;
            }
        }
    }
    false
}

/// Place an authored hairpin on its chosen side; unqualified marks default below.
pub(crate) fn hairpin_above(score: &Score, layout: &LayoutResult, span_index: usize) -> bool {
    let Some(SpanMark::Hairpin { kind, start, end }) = layout.spans.get(span_index) else {
        return false;
    };
    let rank = layout.spans[..span_index]
        .iter()
        .filter(|span| matches!(span, SpanMark::Hairpin { kind: other_kind, start: other_start, end: other_end }
            if other_kind == kind && other_start == start && other_end == end))
        .count();
    let typed = score
        .spanners
        .iter()
        .filter(|span| {
            span.start == *start
                && span.end == *end
                && matches!(
                    (&span.kind, kind),
                    (
                        acorde_core::NotationSpannerKind::HairpinCrescendo,
                        acorde_core::HairpinKind::Crescendo
                    ) | (
                        acorde_core::NotationSpannerKind::HairpinDecrescendo,
                        acorde_core::HairpinKind::Decrescendo
                    )
                )
        })
        .nth(rank);
    if let Some(span) = typed {
        return span.placement.as_deref() == Some("above");
    }
    score
        .parts
        .get(start.part)
        .and_then(|part| part.staves.get(start.staff))
        .and_then(|staff| staff.measures.get(start.measure))
        .and_then(|measure| measure.voices.get(start.voice))
        .and_then(|voice| voice.get(start.note))
        .and_then(|note| note.hairpin_above)
        .unwrap_or(false)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn hairpin_baseline(
    score: &Score,
    layout: &LayoutResult,
    span_index: usize,
    points: &NotePoints,
    beam_tips: &NoteTipMap,
    staff_bottoms: &HashMap<(usize, usize, usize), f32>,
    start: &NoteAddr,
    row: usize,
    x_range: (f32, f32),
    fallback_y: f32,
    space: f32,
) -> (f32, bool) {
    let above = hairpin_above(score, layout, span_index);
    ink_clear_baseline(
        score,
        points,
        beam_tips,
        staff_bottoms,
        start,
        row,
        x_range,
        fallback_y,
        space,
        above,
        None,
    )
}

/// The center of a one-space-high lane that clears the notation of the start
/// note's staff on one side over `x_range`, as used for hairpins.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ink_clear_baseline(
    score: &Score,
    points: &NotePoints,
    beam_tips: &NoteTipMap,
    staff_bottoms: &HashMap<(usize, usize, usize), f32>,
    start: &NoteAddr,
    row: usize,
    x_range: (f32, f32),
    fallback_y: f32,
    space: f32,
    above: bool,
    staff_override: Option<usize>,
) -> (f32, bool) {
    let physical_staff = if let Some(staff) = staff_override {
        staff
    } else if crate::render::measured_print_active() {
        score
            .parts
            .get(start.part)
            .and_then(|p| p.staves.get(start.staff))
            .and_then(|s| s.measures.get(start.measure))
            .and_then(|m| m.voices.get(start.voice))
            .and_then(|v| v.get(start.note))
            .and_then(|n| n.cross_staff.as_ref())
            .map_or(start.staff, |c| c.target_staff)
    } else {
        start.staff
    };
    let mut extreme: Option<f32> = None;
    let mut beam_extreme: Option<f32> = None;
    for (&key @ (part, staff, measure, voice, note_index), &(x, y, stem_up, point_row)) in
        points.in_row(start.part, row)
    {
        if part != start.part
            || (!crate::render::measured_print_active() && staff != start.staff)
            || point_row != row
            || x < x_range.0.min(x_range.1) - 0.5 * space
            || x > x_range.0.max(x_range.1) + 0.5 * space
        {
            continue;
        }
        let note = &score.parts[part].staves[staff].measures[measure].voices[voice][note_index];
        if crate::render::measured_print_active()
            && (note.is_rest
                || note.cross_staff.as_ref().map_or(staff, |c| c.target_staff) != physical_staff)
        {
            continue;
        }
        let positions: Vec<_> = note
            .pitches
            .iter()
            .map(|pitch| crate::geometry::staff_position(&pitch.step, pitch.octave, 0))
            .collect();
        let reference = if stem_up {
            positions.iter().min()
        } else {
            positions.iter().max()
        };
        let edge = reference.map_or(y, |reference| {
            positions
                .iter()
                .map(|p| y - ((*p - *reference) as f32 * 0.5) * space)
                .fold(y, |a, b| if above { a.min(b) } else { a.max(b) })
        });
        let flags: u8 = match note.duration {
            Duration::ThirtySecond => 3,
            Duration::SixtyFourth => 4,
            Duration::HundredTwentyEighth => 5,
            _ => 0,
        };
        let extra = if stem_up == above {
            f32::from(flags.saturating_sub(2)) * 0.75 * space
        } else {
            0.0
        };
        // Measured print clears each note by its own stem direction: a stem
        // pointing toward the wedge needs the stem length, a notehead alone needs
        // only its clearance. Other paths keep the uniform four-space offset.
        let clearance = if !crate::render::measured_print_active() || stem_up == above {
            4.0
        } else {
            1.5
        } * space;
        let edge = edge
            + if above {
                -extra - clearance
            } else {
                extra + clearance
            };
        extreme = Some(extreme.map_or(edge, |a| if above { a.min(edge) } else { a.max(edge) }));
        if stem_up == above
            && let Some(&tip) = beam_tips.get(&key)
        {
            beam_extreme =
                Some(beam_extreme.map_or(tip, |a| if above { a.min(tip) } else { a.max(tip) }));
        }
    }
    let staff_floor = staff_bottoms
        .get(&(start.part, physical_staff, row))
        .copied()
        .unwrap_or(fallback_y);
    if above {
        let base = extreme
            .unwrap_or(fallback_y - 4.0 * space)
            .min(staff_floor - 5.2 * space);
        (
            beam_extreme.map_or(base, |tip| base.min(tip - 0.8 * space)),
            true,
        )
    } else {
        let base = extreme
            .unwrap_or(fallback_y + 4.0 * space)
            .max(staff_floor + 1.2 * space);
        (
            beam_extreme.map_or(base, |tip| base.max(tip + 0.8 * space)),
            false,
        )
    }
}

/// Allocate deterministic escape lanes for spans sharing a system.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_lane_offsets(
    score: &Score,
    layout: &LayoutResult,
    points: &NotePoints,
    beam_tips: &NoteTipMap,
    staff_bottoms: &HashMap<(usize, usize, usize), f32>,
    measure_lefts: &HashMap<(usize, usize), f32>,
    row_edges: &[(f32, f32)],
    space: f32,
    resolved_annotation_obstacles: &[GlyphPlacement],
) -> HashMap<(usize, usize), f32> {
    let mut keys = Vec::new();
    let mut original_y = Vec::new();
    let mut owner = CollisionOwner::with_fixed_obstacles(resolved_annotation_obstacles);

    for (span_index, span) in layout.spans.iter().enumerate() {
        let (start, end) = span.endpoints();
        let (Some(&(x1, y1, up1, row1)), Some(&(x2, y2, up2, row2))) = (
            points.get(&(
                start.part,
                start.staff,
                start.measure,
                start.voice,
                start.note,
            )),
            points.get(&(end.part, end.staff, end.measure, end.voice, end.note)),
        ) else {
            continue;
        };
        let x2 = if matches!(span, SpanMark::Hairpin { .. }) && row1 == row2 {
            crate::render::hairpin_note_end_x(
                score,
                points,
                measure_lefts,
                end,
                (x1, x2, row2),
                row_edges.get(row2).map_or(x2, |edge| edge.1),
                space,
            )
        } else {
            x2
        };
        let slur_side = matches!(span, SpanMark::Slur { .. })
            .then(|| slur_above(score, layout, points, start, end, up1, up2, span_index));
        let label_right = |row: usize, left: f32, right: f32| {
            if row == row1 {
                label_extent_right(span, left, right, space)
            } else {
                right
            }
        };
        let mut add_segment = |row: usize, left: f32, right: f32, anchor_y: f32, stem_up: bool| {
            let (baseline, above) = if matches!(span, SpanMark::Hairpin { .. }) {
                hairpin_baseline(
                    score,
                    layout,
                    span_index,
                    points,
                    beam_tips,
                    staff_bottoms,
                    start,
                    row,
                    (left, right),
                    anchor_y,
                    space,
                )
            } else {
                let anchor_y = labelled_span_anchor(
                    score,
                    points,
                    beam_tips,
                    staff_bottoms,
                    span,
                    row,
                    (left, label_right(row, left, right)),
                    anchor_y,
                    space,
                );
                slur_side
                    .map(|above| (anchor_y, above))
                    .unwrap_or_else(|| lane_baseline(span, anchor_y, stem_up, space))
            };
            keys.push((span_index, row));
            original_y.push(baseline);
            let labelled = crate::render::measured_print_active() && is_labelled_span(span);
            let half_height = if matches!(span, SpanMark::Hairpin { .. }) {
                0.49 * space
            } else {
                0.4 * space
            };
            let (top, height) = if labelled {
                // A label hangs above its baseline; its line sits within it.
                (
                    -SPAN_LABEL_ASCENT_U * space,
                    (SPAN_LABEL_ASCENT_U + 0.15) * space,
                )
            } else {
                (-half_height, 2. * half_height)
            };
            let right = if labelled {
                label_right(row, left, right)
            } else {
                right
            };
            owner.push(
                {
                    let mut value = GlyphPlacement::default();
                    value.resource_key = format!("span:{span_index}:{row}");
                    value.metrics = {
                        let mut value = GlyphMetrics::default();
                        value.advance_mm = 0.0;
                        value.left_mm = left.min(right);
                        value.top_mm = top;
                        value.width_mm = (right - left).abs().max(0.1 * space);
                        value.height_mm = height;
                        value
                    };
                    value.x_mm = 0.0;
                    value.y_mm = baseline;
                    value.priority = 1;
                    value
                },
                GlyphCollisionClass::Annotation,
                if above {
                    GlyphCollisionDirection::Up
                } else {
                    GlyphCollisionDirection::Down
                },
            );
        };
        if row1 == row2 {
            add_segment(row1, x1, x2, (y1 + y2) / 2.0, up1 || up2);
        } else {
            add_segment(row1, x1, row_edges[row1].1, y1, up1);
            add_segment(row2, row_edges[row2].0, x2, y2, up2);
        }
    }
    if keys.is_empty() || owner.resolve(SVG_ANNOTATION_COLLISION_GAP_PX).is_err() {
        return HashMap::new();
    }
    let fixed_count = owner.fixed_count();
    keys.into_iter()
        .zip(original_y)
        .zip(owner.into_placements().into_iter().skip(fixed_count))
        .map(|((key, original_y), placement)| (key, placement.y_mm - original_y))
        .collect()
}

pub(crate) fn lane_baseline(
    span: &SpanMark,
    anchor_y: f32,
    stem_up: bool,
    space: f32,
) -> (f32, bool) {
    match span {
        SpanMark::Hairpin { .. } => (anchor_y + (if stem_up { 2.0 } else { -4.0 }) * space, false),
        SpanMark::Pedal { .. } => (anchor_y + 2.0 * space, false),
        SpanMark::Ottava { kind, .. } => {
            let above = matches!(
                kind,
                acorde_core::OttavaKind::Va8 | acorde_core::OttavaKind::Ma15
            );
            (anchor_y + (if above { -5.8 } else { 1.5 }) * space, above)
        }
        SpanMark::Harmony { .. } => (anchor_y - 6.8 * space, true),
        SpanMark::Slur { .. } | SpanMark::TrillLine { .. } | SpanMark::Glissando { .. } => {
            (anchor_y, stem_up)
        }
        _ => (anchor_y, stem_up),
    }
}

/// Text height of a "Ped." or "8va" span label above its baseline, in staff spaces.
pub(crate) const SPAN_LABEL_ASCENT_U: f32 = 1.35;

/// Whether a span carries a text label that measured print keeps clear of notation.
pub(crate) fn is_labelled_span(span: &SpanMark) -> bool {
    matches!(span, SpanMark::Pedal { .. } | SpanMark::Ottava { .. })
}

/// The anchor a pedal or ottava segment is drawn from in measured print, chosen
/// so that its label clears the notes, stems and beams of its staff over
/// `x_range` instead of sitting a fixed distance from one note. Other spans and
/// other paths keep `anchor_y`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn labelled_span_anchor(
    score: &Score,
    points: &NotePoints,
    beam_tips: &NoteTipMap,
    staff_bottoms: &HashMap<(usize, usize, usize), f32>,
    span: &SpanMark,
    row: usize,
    x_range: (f32, f32),
    anchor_y: f32,
    space: f32,
) -> f32 {
    if !crate::render::measured_print_active() || !is_labelled_span(span) {
        return anchor_y;
    }
    let (default_baseline, above) = lane_baseline(span, anchor_y, false, space);
    let (start, _) = span.endpoints();
    let (lane, _) = ink_clear_baseline(
        score,
        points,
        beam_tips,
        staff_bottoms,
        start,
        row,
        x_range,
        anchor_y,
        space,
        above,
        // Pedal marks belong under the lowest staff of their instrument.
        matches!(span, SpanMark::Pedal { .. })
            .then(|| {
                score
                    .parts
                    .get(start.part)
                    .map(|part| part.staves.len().saturating_sub(1))
            })
            .flatten(),
    );
    // The lane center clears noteheads by about a space; a label sits wholly
    // on the far side of it, with room for accidentals beside those heads.
    let baseline = if above {
        lane - 0.3 * space
    } else {
        lane + (SPAN_LABEL_ASCENT_U + 0.3) * space
    };
    anchor_y + baseline - default_baseline
}

/// The staff whose ink a pedal or ottava lane clears in measured print: the
/// lowest staff of the instrument for a pedal, else the staff its first note is
/// drawn on.
pub(crate) fn labelled_span_staff(score: &Score, span: &SpanMark) -> Option<usize> {
    let (start, _) = span.endpoints();
    let part = score.parts.get(start.part)?;
    if matches!(span, SpanMark::Pedal { .. }) {
        return Some(part.staves.len().saturating_sub(1));
    }
    Some(
        part.staves
            .get(start.staff)
            .and_then(|s| s.measures.get(start.measure))
            .and_then(|m| m.voices.get(start.voice))
            .and_then(|v| v.get(start.note))
            .and_then(|n| n.cross_staff.as_ref())
            .map_or(start.staff, |c| c.target_staff),
    )
}

/// The right end of a pedal or ottava start segment once its label, drawn from
/// the segment's left end, is included. Other spans keep `right`.
pub(crate) fn label_extent_right(span: &SpanMark, left: f32, right: f32, space: f32) -> f32 {
    let label = match span {
        SpanMark::Pedal { .. } => "Ped.",
        SpanMark::Ottava {
            kind: acorde_core::OttavaKind::Ma15,
            ..
        } => "15ma",
        SpanMark::Ottava {
            kind: acorde_core::OttavaKind::Mb15,
            ..
        } => "15mb",
        SpanMark::Ottava { .. } => "8va",
        _ => return right,
    };
    right.max(left.min(right) + crate::render::span_label_advance_u(label) * space)
}
