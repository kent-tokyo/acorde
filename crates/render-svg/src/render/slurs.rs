use super::*;

pub(super) fn slur_physical_staves(
    score: &Score,
    points: &NotePoints,
    start: &acorde_layout::NoteAddr,
    end: &acorde_layout::NoteAddr,
    row: usize,
) -> (usize, usize) {
    let physical_staff = |address: &acorde_layout::NoteAddr| {
        score
            .parts
            .get(address.part)
            .and_then(|p| p.staves.get(address.staff))
            .and_then(|s| s.measures.get(address.measure))
            .and_then(|m| m.voices.get(address.voice))
            .and_then(|v| v.get(address.note))
            .and_then(|n| n.cross_staff.as_ref())
            .map_or(address.staff, |c| c.target_staff)
    };
    let a = physical_staff(start);
    let b = physical_staff(end);
    let (mut first, mut last) = (a.min(b), a.max(b));
    for (&(part, staff, measure, voice, note), &(_, _, _, point_row)) in
        (start.measure..=end.measure).flat_map(|measure| points.in_measure(start.part, measure))
    {
        if part != start.part
            || point_row != row
            || staff < start.staff.min(end.staff)
            || staff > start.staff.max(end.staff)
            || (voice != start.voice && voice != end.voice)
            || measure < start.measure
            || measure > end.measure
            || (measure == start.measure && note < start.note)
            || (measure == end.measure && note > end.note)
        {
            continue;
        }
        let physical = physical_staff(&acorde_layout::NoteAddr {
            part,
            staff,
            measure,
            voice,
            note,
        });
        first = first.min(physical);
        last = last.max(physical);
    }
    (first, last)
}

/// An articulation placement with the six numbers of its `articulation:` resource key
/// (part, staff, measure, voice, note and mark index).
pub(super) type ArticulationObstacle<'a> = ([usize; 6], &'a acorde_layout::GlyphPlacement);

/// The articulation placements among `obstacles`, with their addresses read from their
/// resource keys. A key whose fields do not hold exactly six numbers is left out.
pub(super) fn articulation_obstacles(
    obstacles: &[acorde_layout::GlyphPlacement],
) -> Vec<ArticulationObstacle<'_>> {
    obstacles
        .iter()
        .filter_map(|placement| {
            let rest = placement.resource_key.strip_prefix("articulation:")?;
            let mut fields = [0_usize; 6];
            let mut count = 0;
            for value in rest.split(':').filter_map(|v| v.parse::<usize>().ok()) {
                if count < fields.len() {
                    fields[count] = value;
                }
                count += 1;
            }
            (count == fields.len()).then_some((fields, placement))
        })
        .collect()
}

/// How far a measured-print slur must move outward so that its curve clears the
/// articulations of the notes it joins (staccato dots under a slurred run): the slur
/// is drawn outside them, as engravers set it, rather than through them.
pub(super) fn slur_articulation_shift(
    curve: &SlurCurve,
    (start, end): (&acorde_layout::NoteAddr, &acorde_layout::NoteAddr),
    obstacles: &[ArticulationObstacle<'_>],
    space: f32,
) -> f32 {
    let ((x0, y0), (_, cy), (x2, y2), above) = *curve;
    let (left, right) = (x0.min(x2), x0.max(x2));
    if (x2 - x0).abs() < f32::EPSILON {
        return 0.0;
    }
    let at = |x: f32| {
        let t = ((x - x0) / (x2 - x0)).clamp(0.0, 1.0);
        (1.0 - t).powi(2) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2
    };
    let first = (start.measure, start.note).min((end.measure, end.note));
    let last = (start.measure, start.note).max((end.measure, end.note));
    let mut shift = 0.0_f32;
    for &([part, staff, measure, voice, note, _], placement) in obstacles {
        let owned = [start, end]
            .iter()
            .any(|a| (a.part, a.staff, a.voice) == (part, staff, voice));
        if !owned || (measure, note) < first || (measure, note) > last {
            continue;
        }
        let metrics = &placement.metrics;
        let box_left = placement.x_mm + metrics.left_mm;
        let box_right = box_left + metrics.width_mm;
        if box_right < left || box_left > right {
            continue;
        }
        let top = placement.y_mm + metrics.top_mm;
        let bottom = top + metrics.height_mm;
        let curve_y = at((box_left + box_right) / 2.0);
        // A mark the curve crosses is in the way; one between the curve and the
        // notes, or already beyond the curve, is not.
        let crossed = if above {
            top < curve_y + 0.25 * space && bottom > curve_y - 0.1 * space
        } else {
            bottom > curve_y - 0.25 * space && top < curve_y + 0.1 * space
        };
        if !crossed {
            continue;
        }
        let need = if above {
            curve_y - (top - 0.25 * space)
        } else {
            (bottom + 0.25 * space) - curve_y
        };
        shift = shift.max(need);
    }
    if above { -shift } else { shift }
}

/// Same-row slurs over `measure` whose end notes are already placed, and ties leaving the
/// measure's notes, as quadratics, so measure text can keep clear of them. A tie whose next note
/// is not placed yet runs to `measure_right`.
// ponytail: span lane offsets, cross-system slurs and cross-voice chord ties are ignored; text
// checks the pre-lane curve and the tie's peak height.
pub(super) fn placed_slur_curves(
    score: &Score,
    layout: &LayoutResult,
    points: &NotePoints,
    beam_tip_points: &NoteTipMap,
    measure: usize,
    measure_right: f32,
    space: f32,
) -> Vec<SlurCurve> {
    let mut curves = Vec::new();
    for (part, p) in score.parts.iter().enumerate() {
        for (staff, s) in p.staves.iter().enumerate() {
            let Some(bar) = s.measures.get(measure) else {
                continue;
            };
            for (voice, notes) in bar.voices.iter().enumerate() {
                for (index, note) in notes.iter().enumerate() {
                    if note.is_rest
                        || !(note.tie_start
                            || (0..note.pitches.len()).any(|i| note.pitch_tie_start(i)))
                    {
                        continue;
                    }
                    let Some(&(x, y, stem_up, row)) =
                        points.get(&(part, staff, measure, voice, index))
                    else {
                        continue;
                    };
                    let next_x = points
                        .get(&(part, staff, measure, voice, index + 1))
                        .or_else(|| points.get(&(part, staff, measure + 1, voice, 0)))
                        .filter(|next| next.3 == row && next.0 > x)
                        .map_or(measure_right, |next| next.0);
                    let head = glyphs::NOTEHEAD_RX_U * space;
                    let (x1, x2) = (x + head, next_x - head);
                    if x2 <= x1 {
                        continue;
                    }
                    let height = (0.35 + 0.03 * (x2 - x1) / space).min(0.8) * space;
                    let offsets =
                        pitch_offsets_from_anchor(note, s.tablature.as_ref(), stem_up, space);
                    let count = note.pitches.len();
                    for (pitch, dy) in offsets.iter().enumerate() {
                        if !(note.tie_start || note.pitch_tie_start(pitch)) {
                            continue;
                        }
                        let midi = note.pitches[pitch].to_midi();
                        let rank = note.pitches.iter().filter(|p| p.to_midi() < midi).count();
                        let doubled = 2 * rank + 1;
                        let above = if count > 1 && doubled != count {
                            doubled > count
                        } else {
                            !stem_up
                        };
                        let side = if above { -1.0 } else { 1.0 };
                        let tie_y = y + dy + side * 0.45 * space;
                        // A quadratic with its control at twice the cubic's peak height.
                        curves.push((
                            (x1, tie_y),
                            ((x1 + x2) / 2.0, tie_y + side * 2.0 * height),
                            (x2, tie_y),
                            above,
                        ));
                    }
                }
            }
        }
    }
    for (span_index, span) in layout.spans.iter().enumerate() {
        let SpanMark::Slur { start, end } = span else {
            continue;
        };
        if start.measure.min(end.measure) > measure || start.measure.max(end.measure) < measure {
            continue;
        }
        let key = |a: &acorde_layout::NoteAddr| (a.part, a.staff, a.measure, a.voice, a.note);
        let (Some(&(x1, y1, up1, row1)), Some(&(x2, y2, up2, row2))) =
            (points.get(&key(start)), points.get(&key(end)))
        else {
            continue;
        };
        if row1 != row2 || (x2 - x1).abs() < 0.6 * space {
            continue;
        }
        if measured_print_active() {
            let (first, last) = slur_physical_staves(score, points, start, end, row1);
            if first != last {
                continue;
            }
        }
        let above = spans::slur_above(score, layout, points, start, end, up1, up2, span_index);
        let curve = same_row_slur_geometry(
            score,
            points,
            beam_tip_points,
            (start, end),
            (x1, y1, up1),
            (x2, y2, up2),
            row1,
            above,
            0.0,
            space,
        );
        curves.push(curve);
    }
    curves
}

/// The highest and lowest y of a slur's curve over `[left, right]`, if it reaches that range.
pub(super) fn slur_y_range(curve: &SlurCurve, left: f32, right: f32) -> Option<(f32, f32)> {
    let ((x0, y0), (_, cy), (x2, y2), _) = *curve;
    let (lo, hi) = (x0.min(x2), x0.max(x2));
    if right < lo || left > hi || (x2 - x0).abs() < f32::EPSILON {
        return None;
    }
    // The control sits at the chord midpoint, so x is linear in t.
    let t_at = |x: f32| ((x.clamp(lo, hi) - x0) / (x2 - x0)).clamp(0.0, 1.0);
    let (ta, tb) = (t_at(left), t_at(right));
    let (ta, tb) = (ta.min(tb), ta.max(tb));
    let mut range = (f32::INFINITY, f32::NEG_INFINITY);
    for step in 0..=8 {
        let t = ta + (tb - ta) * step as f32 / 8.0;
        let y = (1.0 - t) * (1.0 - t) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2;
        range = (range.0.min(y), range.1.max(y));
    }
    Some(range)
}

/// The quadratic control height of a same-row slur.
pub(super) fn slur_control_y(
    above: bool,
    (y1, y2): (f32, f32),
    (start_y, end_y): (f32, f32),
    slur_extreme: Option<f32>,
    slur_clearance_control: Option<f32>,
    max_bow: f32,
    space: f32,
) -> f32 {
    let side = if above { -1.0 } else { 1.0 };
    let extreme = slur_extreme.unwrap_or(if above { y1.min(y2) } else { y1.max(y2) });
    // A quadratic passes halfway between its control and the midpoint of
    // its endpoints. Placing the control beyond an intermediate note is
    // therefore not enough to keep the curve itself beyond that note.
    let baseline_control = extreme + side * 2.4 * space;
    let clearance_control = 2.0 * (extreme + side * 0.8 * space) - (start_y + end_y) / 2.0;
    let control_y = if above {
        baseline_control.min(clearance_control)
    } else {
        baseline_control.max(clearance_control)
    };
    // Keep very close endpoints from producing an unbounded bow. The cap
    // makes clearance best-effort when notation is already too crowded.
    match slur_clearance_control {
        Some(required) if above => control_y.min(required.max(control_y - max_bow)),
        Some(required) => control_y.max(required.min(control_y + max_bow)),
        None => control_y,
    }
}

/// Farthest a single slur end is lifted to clear another voice's stem over it.
pub(super) const MAX_SINGLE_END_LIFT_U: f32 = 5.0;

/// The bow beyond which a long slur starts over its end chords' stems instead, in spaces.
pub(super) const MAX_SLUR_APEX_U: f32 = 6.0;

/// Lifts a long slur's end beside a note it could clear only with a spike (see
/// [`same_row_slur_geometry`]) to that note's height, and bows from there.
#[allow(clippy::too_many_arguments)]
pub(super) fn raise_slur_end_beside_high_note(
    points: &NotePoints,
    part: usize,
    row: usize,
    above: bool,
    mut start: (f32, f32),
    mut end: (f32, f32),
    control_y: f32,
    space: f32,
) -> ((f32, f32), (f32, f32), f32) {
    let side = if above { -1.0 } else { 1.0 };
    let (left, right) = (start.0.min(end.0), start.0.max(end.0));
    if right - left < space {
        return (start, end, control_y);
    }
    let obstacles: Vec<(f32, f32)> = points
        .in_row(part, row)
        .filter(|&(_, &(x, ..))| x > left + 0.5 * space && x < right - 0.5 * space)
        .map(|(_, &(x, y, ..))| ((x - start.0) / (end.0 - start.0), y + side * space))
        .collect();
    let beyond = |a: f32, b: f32| if above { a.min(b) } else { a.max(b) };
    let required = |s: f32, e: f32| {
        obstacles
            .iter()
            .filter(|&&(t, _)| t > 0.0 && t < 1.0)
            .map(|&(t, desired)| {
                (
                    (desired - (1.0 - t).powi(2) * s - t * t * e) / (2.0 * t * (1.0 - t)),
                    t,
                    desired,
                )
            })
            .fold(None, |acc: Option<(f32, f32, f32)>, item| match acc {
                Some(best) if beyond(best.0, item.0) == best.0 => Some(best),
                _ => Some(item),
            })
    };
    let apex = |s: f32, e: f32, c: f32| (c - (s + e) / 2.0).abs() / 2.0;
    let mut control_y = control_y;
    for _ in 0..2 {
        if apex(start.1, end.1, control_y) <= MAX_SLUR_APEX_U * space {
            break;
        }
        let Some((_, t, desired)) = required(start.1, end.1) else {
            break;
        };
        if t < 0.5 {
            start.1 = beyond(start.1, desired);
        } else {
            end.1 = beyond(end.1, desired);
        }
        let outer = beyond(start.1, end.1) + side * 1.2 * space;
        control_y = required(start.1, end.1).map_or(outer, |(c, ..)| beyond(c, outer));
    }
    (start, end, control_y)
}

/// Final same-row slur geometry, shared by span drawing and text placement.
#[allow(clippy::too_many_arguments)]
pub(super) fn same_row_slur_geometry(
    score: &Score,
    points: &NotePoints,
    beam_tip_points: &NoteTipMap,
    ends: (&acorde_layout::NoteAddr, &acorde_layout::NoteAddr),
    first: (f32, f32, bool),
    last: (f32, f32, bool),
    row1: usize,
    above: bool,
    offset: f32,
    space: f32,
) -> SlurCurve {
    let curve = same_row_slur_geometry_with(
        score,
        points,
        beam_tip_points,
        ends,
        first,
        last,
        row1,
        above,
        offset,
        space,
        false,
    );
    // A slur whose end lies inside another voice's chord can only clear that
    // chord's stem from beside the notehead by rising in a narrow spike. Only
    // then does that end start over the stem tip instead.
    let ((left, start_y), (_, control_y), (right, end_y), _) = curve;
    let apex = (control_y - (start_y + end_y) / 2.0).abs() / 2.0;
    // However long the slur, a bow past `MAX_SLUR_APEX_U` spaces is such a spike too
    // (Schumann, "Bittendes Kind", bar 11: a slur from an inner voice of the upper staff
    // to the bass rose twenty spaces over the melody it had to clear near its start).
    if measured_print_active()
        && apex > (3.0 * space).max((0.6 * (right - left).abs()).min(MAX_SLUR_APEX_U * space))
    {
        let (start, (control_x, control_y), end, side) = same_row_slur_geometry_with(
            score,
            points,
            beam_tip_points,
            ends,
            first,
            last,
            row1,
            above,
            offset,
            space,
            true,
        );
        // Still bow outward beyond the lifted end, so the slur never sags back
        // toward the notes it leaves.
        let control_y = if above {
            control_y.min(start.1.min(end.1) - 1.2 * space)
        } else {
            control_y.max(start.1.max(end.1) + 1.2 * space)
        };
        // A quadratic from a low end can clear a high note just beside it only by a
        // spike many spaces over every note (Schumann, "Bittendes Kind", bar 11, bowed
        // twenty spaces over the melody). Raise that end to the note instead and bow
        // from there, as an engraver starts such a slur over the notes it must clear.
        let (start, end, control_y) = raise_slur_end_beside_high_note(
            points,
            ends.0.part,
            row1,
            above,
            start,
            end,
            control_y,
            space,
        );
        (start, (control_x, control_y), end, side)
    } else {
        curve
    }
}

mod anchors;
mod clearance;

/// The two notes a same-system slur joins, and what its curve must clear.
struct SlurEnds<'a> {
    score: &'a Score,
    points: &'a NotePoints,
    beam_tip_points: &'a NoteTipMap,
    start: &'a acorde_layout::NoteAddr,
    end: &'a acorde_layout::NoteAddr,
    x1: f32,
    y1: f32,
    up1: bool,
    x2: f32,
    y2: f32,
    up2: bool,
    row1: usize,
    above: bool,
    offset: f32,
    space: f32,
    lift_single_end: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn same_row_slur_geometry_with(
    score: &Score,
    points: &NotePoints,
    beam_tip_points: &NoteTipMap,
    (start, end): (&acorde_layout::NoteAddr, &acorde_layout::NoteAddr),
    (x1, y1, up1): (f32, f32, bool),
    (x2, y2, up2): (f32, f32, bool),
    row1: usize,
    above: bool,
    offset: f32,
    space: f32,
    lift_single_end: bool,
) -> SlurCurve {
    let slur = SlurEnds {
        score,
        points,
        beam_tip_points,
        start,
        end,
        x1,
        y1,
        up1,
        x2,
        y2,
        up2,
        row1,
        above,
        offset,
        space,
        lift_single_end,
    };
    if let Some(curve) = slur.grace_connector() {
        return curve;
    }
    let (slur_anchors, single_end_lift) = slur.anchors();
    // An end lifted over another voice's stem bows from where it now stands,
    // as if its note sat under the stem tip; a slur tilted from a stem tip down
    // to its last note then still reads as a curve rather than a line.
    let control_ys = if single_end_lift {
        let side = if above { -1.0 } else { 1.0 };
        let note = |y: f32, anchor: f32| {
            let lifted = anchor - side * 0.65 * space;
            if above { y.min(lifted) } else { y.max(lifted) }
        };
        (note(y1, slur_anchors.0), note(y2, slur_anchors.1))
    } else {
        (y1, y2)
    };
    let (slur_extreme, slur_clearance_control, clearance_requirements) =
        slur.clearance(slur_anchors, control_ys);
    // A slur whose notes cross to another staff may have to climb over a
    // whole staff of notes; its bow may then grow with its length. A slur
    // joining two staves' own lines (from a right-hand note to a left-hand
    // one) keeps the usual limit rather than diving around a distant bass.
    let max_bow = if measured_print_active() && start.staff == end.staff && {
        let (first, last) = slur_physical_staves(score, points, start, end, row1);
        first != last
    } {
        (8.0 * space).max(0.6 * (x2 - x1).abs())
    } else {
        8.0 * space
    };
    let control = slur_control_y(
        above,
        control_ys,
        slur_anchors,
        slur_extreme,
        slur_clearance_control,
        max_bow,
        space,
    );
    let (anchors, control) =
        slur.rise_across_staves(slur_anchors, control, &clearance_requirements);
    let direction = if x2 >= x1 { 1.0 } else { -1.0 };
    (
        (x1 + direction * 0.3 * space, anchors.0),
        ((x1 + x2) / 2.0, control),
        (x2 - direction * 0.3 * space, anchors.1),
        above,
    )
}
