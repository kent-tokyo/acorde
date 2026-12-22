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
    points: &NotePointMap,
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
        .iter()
        .filter(|&(&(p, ..), &(x, _, _, r))| {
            p == part && r == row && x > left + 0.5 * space && x < right - 0.5 * space
        })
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
    if measured_print_active()
        && x2 > x1
        && start.part == end.part
        && start.staff == end.staff
        && start.measure == end.measure
        && start.voice == end.voice
        && start.note < end.note
        && let Some(notes) = score
            .parts
            .get(start.part)
            .and_then(|p| p.staves.get(start.staff))
            .and_then(|s| s.measures.get(start.measure))
            .and_then(|m| m.voices.get(start.voice))
            .and_then(|v| v.get(start.note..=end.note))
        && let (Some(first), Some(last)) = (notes.first(), notes.last())
        && (first.is_grace || last.is_grace)
        && notes[1..notes.len() - 1].iter().all(|note| note.is_grace)
        && notes.iter().all(|note| note.cross_staff.is_none())
        && notes.iter().enumerate().all(|(index, note)| {
            !note.is_grace
                || points
                    .get(&(
                        start.part,
                        start.staff,
                        start.measure,
                        start.voice,
                        start.note + index,
                    ))
                    .is_some_and(|(_, _, stem_up, _)| *stem_up != above)
        })
    {
        let scale = |note: &Note| if note.is_grace { GRACE_SCALE } else { 1.0 };
        let first_scale = scale(first);
        let last_scale = scale(last);
        let left = x1
            + if above && up1 {
                (glyphs::NOTEHEAD_RX_U * 0.92 * first_scale + 0.2) * space
            } else {
                0.3 * first_scale * space
            };
        let right = x2
            - if !above && !up2 {
                (glyphs::NOTEHEAD_RX_U * 0.92 * last_scale + 0.2) * space
            } else {
                0.3 * last_scale * space
            };
        if right > left {
            // Grace connectors attach beside heads. A main note with its stem
            // toward the slur must not pull the endpoint to the far stem tip.
            let side = if above { -1.0 } else { 1.0 };
            let start_y = y1 + offset + side * 0.65 * first_scale * space;
            let end_y = y2 + offset + side * 0.65 * last_scale * space;
            let outer = if above {
                start_y.min(end_y)
            } else {
                start_y.max(end_y)
            };
            let mut control_y = outer + side * (0.8 * space).min(0.6 * (right - left));
            for (index, note) in notes.iter().enumerate().skip(1).take(notes.len() - 2) {
                if let Some(&(x, y, _, _)) = points.get(&(
                    start.part,
                    start.staff,
                    start.measure,
                    start.voice,
                    start.note + index,
                )) {
                    let t = (x - left) / (right - left);
                    if t > 0.0 && t < 1.0 {
                        let remaining = 1.0 - t;
                        let desired = y + offset + side * 0.9 * scale(note) * space;
                        let required = (desired - remaining.powi(2) * start_y - t * t * end_y)
                            / (2.0 * t * remaining);
                        control_y = if above {
                            control_y.min(required)
                        } else {
                            control_y.max(required)
                        };
                    }
                }
            }
            return (
                (left, start_y),
                ((left + right) / 2.0, control_y),
                (right, end_y),
                above,
            );
        }
    }
    let mut single_end_lift = false;
    let slur_anchors = {
        let side = if above { -1.0 } else { 1.0 };
        let anchor = |addr: &acorde_layout::NoteAddr, y: f32, stem_up: bool| {
            let normal = y + offset + side * 0.65 * space;
            let key = (addr.part, addr.staff, addr.measure, addr.voice, addr.note);
            let grace = measured_print_active()
                && score
                    .parts
                    .get(addr.part)
                    .and_then(|p| p.staves.get(addr.staff))
                    .and_then(|s| s.measures.get(addr.measure))
                    .and_then(|m| m.voices.get(addr.voice))
                    .and_then(|v| v.get(addr.note))
                    .is_some_and(|note| note.is_grace);
            if stem_up == above
                && !grace
                && let Some(tip) = beam_tip_points.get(&key)
            {
                let clearance = tip + offset + side * 0.5 * space;
                return if above {
                    normal.min(clearance)
                } else {
                    normal.max(clearance)
                };
            }
            normal
        };
        let (mut a1, mut a2) = (anchor(start, y1, up1), anchor(end, y2, up2));
        // An unprinted rest has no ink to attach to: measured print draws the slur's end
        // there level with its printed end instead of from the rest's nominal height.
        if measured_print_active() {
            let unprinted = |addr: &acorde_layout::NoteAddr| {
                score
                    .parts
                    .get(addr.part)
                    .and_then(|p| p.staves.get(addr.staff))
                    .and_then(|s| s.measures.get(addr.measure))
                    .and_then(|m| m.voices.get(addr.voice))
                    .and_then(|v| v.get(addr.note))
                    .is_some_and(|note| note.is_rest && note.hidden)
            };
            match (unprinted(start), unprinted(end)) {
                (false, true) => a2 = a1,
                (true, false) => a1 = a2,
                _ => {}
            }
            // A slur running on from a grace note past its principal note
            // starts beside the principal's stem. When that stem points
            // toward the slur, the curve cannot clear its tip from the grace
            // head without a spike: the end leaves below the stem tip instead.
            let side = if above { -1.0 } else { 1.0 };
            let grace_at = |addr: &acorde_layout::NoteAddr| {
                score
                    .parts
                    .get(addr.part)
                    .and_then(|p| p.staves.get(addr.staff))
                    .and_then(|s| s.measures.get(addr.measure))
                    .and_then(|m| m.voices.get(addr.voice))
                    .and_then(|v| v.get(addr.note))
                    .is_some_and(|note| note.is_grace)
            };
            let clear_principal = |anchor: &mut f32, x: f32, key: NoteKey| {
                if let Some(&(px, _, stem_up, _)) = points.get(&key)
                    && stem_up == above
                    && (px - x).abs() <= 2.0 * space
                    && let Some(tip) = beam_tip_points.get(&key)
                {
                    let clearance = tip + offset + side * 0.5 * space;
                    *anchor = if above {
                        anchor.min(clearance)
                    } else {
                        anchor.max(clearance)
                    };
                }
            };
            let same_voice = start.part == end.part
                && start.staff == end.staff
                && start.measure == end.measure
                && start.voice == end.voice;
            if same_voice && grace_at(start) && end.note > start.note + 1 {
                clear_principal(
                    &mut a1,
                    x1,
                    (
                        start.part,
                        start.staff,
                        start.measure,
                        start.voice,
                        start.note + 1,
                    ),
                );
            }
            if same_voice && grace_at(end) && end.note > start.note + 1 {
                clear_principal(
                    &mut a2,
                    x2,
                    (end.part, end.staff, end.measure, end.voice, end.note - 1),
                );
            }
            // A slur of a lower voice set on the same side as another voice's
            // stems at its ends (an inner voice slurred above while the upper
            // voice's stems also point up) would rise from beside its noteheads
            // over those stems in a spike. When both ends stand under such
            // stems, start and end it over the stem tips, as the upper voice's
            // own slur does.
            let other_voice_tip = |addr: &acorde_layout::NoteAddr, x: f32, y: f32, strict: bool| {
                let mut found: Option<f32> = None;
                for (key, &(px, py, stem_up, _)) in points.in_measure(addr.part, addr.measure) {
                    let &(p, s, m, v, _) = key;
                    if (p, s, m) != (addr.part, addr.staff, addr.measure)
                        || v == addr.voice
                        || stem_up != above
                        || (px - x).abs() > 0.75 * space
                        || (strict && if above { py >= y } else { py <= y })
                    {
                        continue;
                    }
                    let Some(&tip) = beam_tip_points.get(key) else {
                        continue;
                    };
                    // Otherwise the other voice's stem need only reach past this
                    // note on the slur's side: a chord is placed by its far head.
                    if if above { tip >= y } else { tip <= y } {
                        continue;
                    }
                    let clearance = tip + offset + side * 0.5 * space;
                    found = Some(found.map_or(clearance, |f| {
                        if above {
                            f.min(clearance)
                        } else {
                            f.max(clearance)
                        }
                    }));
                }
                found
            };
            let strict = (
                other_voice_tip(start, x1, y1, true),
                other_voice_tip(end, x2, y2, true),
            );
            if let (Some(c1), Some(c2)) = strict {
                if above {
                    a1 = a1.min(c1);
                    a2 = a2.min(c2);
                } else {
                    a1 = a1.max(c1);
                    a2 = a2.max(c2);
                }
            } else if lift_single_end {
                // A single end inside another voice's chord, whose heads on
                // both sides of it and stem leave no way out beside the note,
                // starts over that stem tip as well: a curve left to clear the
                // chord from beside the notehead rises in a narrow arch. The
                // other end follows only as far as keeps the tilt within half
                // the slur's width. An end merely under another voice's note
                // keeps to its own note, the curve passing beneath that note.
                let (c1, c2) = (
                    other_voice_tip(start, x1, y1, false).filter(|_| strict.0.is_none()),
                    other_voice_tip(end, x2, y2, false).filter(|_| strict.1.is_none()),
                );
                let toward = |anchor: f32, target: f32| {
                    if above {
                        anchor.min(target)
                    } else {
                        anchor.max(target)
                    }
                };
                let before = (a1 - a2).abs();
                let allowed = before.max(0.5 * (x2 - x1).abs());
                // A stem tip far beyond the note belongs to music on another
                // staff (a cross-staff run), not to a chord sharing this one.
                let near =
                    |anchor: f32, c: f32| (c - anchor).abs() <= MAX_SINGLE_END_LIFT_U * space;
                let (c1, c2) = (c1.filter(|&c| near(a1, c)), c2.filter(|&c| near(a2, c)));
                match (c1, c2) {
                    (Some(c), None) => {
                        a1 = toward(a1, c);
                        if (a1 - a2).abs() > allowed {
                            a2 = toward(a2, a1 - side * allowed);
                        }
                        single_end_lift = true;
                    }
                    (None, Some(c)) => {
                        a2 = toward(a2, c);
                        if (a1 - a2).abs() > allowed {
                            a1 = toward(a1, a2 - side * allowed);
                        }
                        single_end_lift = true;
                    }
                    _ => {}
                }
            }
        }
        (a1, a2)
    };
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
    let mut clearance_requirements: Vec<(f32, f32)> = Vec::new();
    let (slur_extreme, slur_clearance_control) = {
        let side = if above { -1.0 } else { 1.0 };
        let direction = if x2 >= x1 { 1.0 } else { -1.0 };
        let left = x1 + direction * 0.3 * space;
        let right = x2 - direction * 0.3 * space;
        let (start_y, end_y) = slur_anchors;
        let mut extreme: Option<f32> = None;
        let mut control: Option<f32> = None;
        // Notes drawn on another staff (cross-staff notes of a keyboard voice)
        // are not under or over this slur.
        let physical_range =
            measured_print_active().then(|| slur_physical_staves(score, points, start, end, row1));
        let cross_staves = physical_range.is_some_and(|(first, last)| first != last);
        for other_voice in [false, true] {
            let own_control = slur_control_y(
                above,
                control_ys,
                slur_anchors,
                extreme,
                control,
                8.0 * space,
                space,
            );
            for (key @ (part, staff, measure, voice, index), (x, y, stem_up, row)) in
                points.in_row(start.part, row1)
            {
                if *part != start.part
                    || *staff < start.staff.min(end.staff)
                    || *staff > start.staff.max(end.staff)
                    || *row != row1
                {
                    continue;
                }
                // Voice indices are per staff: a slur joining two staves owns
                // only its start staff's voice and its end staff's voice.
                let own_voice = if measured_print_active() && start.staff != end.staff {
                    (*staff == start.staff && *voice == start.voice)
                        || (*staff == end.staff && *voice == end.voice)
                } else {
                    *voice == start.voice || *voice == end.voice
                };
                if own_voice == other_voice {
                    continue;
                }
                let Some(note) = score
                    .parts
                    .get(*part)
                    .and_then(|p| p.staves.get(*staff))
                    .and_then(|s| s.measures.get(*measure))
                    .and_then(|m| m.voices.get(*voice))
                    .and_then(|v| v.get(*index))
                else {
                    continue;
                };
                if note.is_rest || note.hidden {
                    continue;
                }
                if let Some((first, last)) = physical_range {
                    let physical = note.cross_staff.as_ref().map_or(*staff, |c| c.target_staff);
                    if physical < first || physical > last {
                        continue;
                    }
                }
                if other_voice && measured_print_active() {
                    // A lower voice's authored upward slur may sit between voices.
                    // A distant upper note must not force it over the entire staff.
                    // Only an actual encounter with the provisional curve is an obstacle.
                    let at = |px: f32| {
                        let t = (px - left) / (right - left);
                        (t > 0.0 && t < 1.0).then(|| {
                            (1.0 - t).powi(2) * start_y
                                + 2.0 * t * (1.0 - t) * own_control
                                + t * t * end_y
                        })
                    };
                    let offsets = pitch_offsets_from_anchor(
                        note,
                        score.parts[*part].staves[*staff].tablature.as_ref(),
                        *stem_up,
                        space,
                    );
                    let low = offsets.iter().copied().fold(*y, |a, dy| a.min(y + dy));
                    let high = offsets.iter().copied().fold(*y, |a, dy| a.max(y + dy));
                    let head_hit = at(*x).is_some_and(|curve_y| {
                        curve_y >= low - 0.7 * space && curve_y <= high + 0.7 * space
                    });
                    let stem_x = x + if *stem_up { 1.0 } else { -1.0 }
                        * glyphs::NOTEHEAD_RX_U
                        * 0.92
                        * space;
                    let stem_hit = beam_tip_points.get(key).is_some_and(|tip| {
                        at(stem_x).is_some_and(|curve_y| {
                            curve_y >= low.min(*tip) - 0.2 * space
                                && curve_y <= high.max(*tip) + 0.2 * space
                        })
                    });
                    if !head_hit && !stem_hit {
                        continue;
                    }
                }
                let select = |a: f32, b: f32| if above { a.min(b) } else { a.max(b) };
                if *x >= x1.min(x2) && *x <= x1.max(x2) {
                    let note_y = *y + offset;
                    let value = if *stem_up == above && !(measured_print_active() && note.is_grace)
                    {
                        beam_tip_points
                            .get(key)
                            .map_or(note_y, |tip| select(note_y, tip + offset))
                    } else {
                        note_y
                    };
                    extreme = Some(extreme.map_or(value, |a| select(a, value)));
                }
                if (right - left).abs() < f32::EPSILON {
                    continue;
                }
                // Beam tips sit at the stem, not at the notehead center.
                let clearance_x = if *stem_up == above
                    && !(measured_print_active() && note.is_grace)
                    && beam_tip_points.contains_key(key)
                {
                    x + (if *stem_up { 1.0 } else { -1.0 })
                        * glyphs::NOTEHEAD_RX_U
                        * 0.92
                        * if note.is_grace || note.is_cue {
                            GRACE_SCALE
                        } else {
                            1.0
                        }
                        * space
                } else {
                    *x
                };
                // A long slur climbing across staves is steep: keep it clear
                // of both edges of the head, not only of its center.
                // The slur's own end notes are left to its anchors.
                let half = (glyphs::NOTEHEAD_RX_U + 0.3) * space;
                let edges = if cross_staves
                    && (x2 - x1).abs() > 12.0 * space
                    && clearance_x == *x
                    && (x - x1).abs() > 2.0 * half
                    && (x - x2).abs() > 2.0 * half
                {
                    vec![*x - half, *x, *x + half]
                } else {
                    vec![clearance_x]
                };
                for clearance_x in edges {
                    let t = (clearance_x - left) / (right - left);
                    // Grace and cue heads are drawn smaller; a full-size head's
                    // clearance near a slur endpoint can force a disproportionate bow.
                    let head_scale = if measured_print_active() && (note.is_grace || note.is_cue) {
                        GRACE_SCALE
                    } else {
                        1.0
                    };
                    let desired_note = y + offset + side * 0.8 * head_scale * space;
                    let desired =
                        if *stem_up == above && !(measured_print_active() && note.is_grace) {
                            beam_tip_points.get(key).map_or(desired_note, |tip| {
                                select(desired_note, tip + offset + side * 0.6 * space)
                            })
                        } else {
                            desired_note
                        };
                    if !(t > 0.0 && t < 1.0) {
                        // A stem or beam standing at an end (another voice's
                        // beamed note above a bass note) only constrains where
                        // a climbing slur may leave that end.
                        let margin = space / (right - left).abs().max(space);
                        if t > -margin && t <= 0.0 {
                            clearance_requirements.push((0.0, desired));
                        } else if t >= 1.0 && t < 1.0 + margin {
                            clearance_requirements.push((1.0, desired));
                        }
                        continue;
                    }
                    let remaining = 1.0 - t;
                    let value = (desired - remaining * remaining * start_y - t * t * end_y)
                        / (2.0 * t * remaining);
                    clearance_requirements.push((t, desired));
                    control = Some(control.map_or(value, |a| select(a, value)));
                }
            }
        }
        (extreme, control)
    };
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
    let mut control = slur_control_y(
        above,
        control_ys,
        slur_anchors,
        slur_extreme,
        slur_clearance_control,
        max_bow,
        space,
    );
    // A slur climbing from a note on a lower staff to one on a higher staff
    // (a bass note joined to the top of a rising arpeggio) cannot bow far
    // enough to clear the climb from the bass note itself. Its inner end then
    // leaves the note to rise with the climb, as engravers draw it.
    let mut anchors = slur_anchors;
    let physical = |address: &acorde_layout::NoteAddr| {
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
    if measured_print_active() && start.part == end.part && physical(start) != physical(end) {
        let side = if above { -1.0 } else { 1.0 };
        // The end lying further inside the curve is the one to move.
        let start_inner = (anchors.0 - anchors.1) * side < 0.0;
        // A short climb past an obstacle beside its inner end would need a
        // spike-like bow from the end note itself. Keep the bow gentle and let
        // the inner end rise with the climb instead.
        let outer_anchor = if start_inner { anchors.1 } else { anchors.0 };
        let gentle = outer_anchor + side * (0.4 * (x2 - x1).abs()).max(1.5 * space);
        // Only a short arch climbing from the lower staff to the upper one: a
        // long one lifted at its inner end would float free of its note.
        let spiked = above
            && physical(start) > physical(end)
            && (x2 - x1).abs() <= 8.0 * space
            && (control - outer_anchor) * side > (1.2 * (x2 - x1).abs()).max(6.0 * space);
        let spike = control;
        if spiked {
            control = gentle;
        }
        for &(t, desired) in &clearance_requirements {
            let (t, inner, outer) = if start_inner {
                (t, anchors.0, anchors.1)
            } else {
                (1.0 - t, anchors.1, anchors.0)
            };
            let remaining = 1.0 - t;
            if remaining <= f32::EPSILON {
                continue;
            }
            let needed =
                (desired - 2.0 * t * remaining * control - t * t * outer) / (remaining * remaining);
            // Never past the other end.
            let lifted = if above {
                needed.max(outer)
            } else {
                needed.min(outer)
            };
            if (lifted - inner) * side > 0.0 {
                if start_inner {
                    anchors.0 = lifted;
                } else {
                    anchors.1 = lifted;
                }
            }
        }
        if spiked {
            // Whatever the lifted end cannot clear still bends the curve.
            for &(t, desired) in &clearance_requirements {
                if t > 0.0 && t < 1.0 {
                    let remaining = 1.0 - t;
                    let value = (desired - remaining * remaining * anchors.0 - t * t * anchors.1)
                        / (2.0 * t * remaining);
                    if (value - control) * side > 0.0 {
                        control = value;
                    }
                }
            }
            // Never bow further than before the end was lifted.
            if (control - spike) * side > 0.0 {
                control = spike;
            }
        }
    }
    let direction = if x2 >= x1 { 1.0 } else { -1.0 };
    (
        (x1 + direction * 0.3 * space, anchors.0),
        ((x1 + x2) / 2.0, control),
        (x2 - direction * 0.3 * space, anchors.1),
        above,
    )
}
