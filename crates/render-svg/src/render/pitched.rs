use super::*;

pub(super) fn render_rest(
    body: &mut String,
    duration: &Duration,
    dot_count: u8,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    lines: u8,
) {
    // Rests centre on the staff: the whole rest hangs from the line above the central space (the
    // 4th line of five), so `mid_y` is one space below that line. A six-line tab staff therefore
    // keeps its rests in the middle space too.
    let lines = lines.max(2);
    let top_y = staff_bottom_y - f32::from(lines - 1) * space;
    let mid_y = top_y + f32::from((lines - 2) / 2 + 1) * space;
    let (flags, glyph) = match duration {
        Duration::Whole => (0, glyphs::rest_whole(x, mid_y, space)),
        Duration::Half => (0, glyphs::rest_half(x, mid_y, space)),
        Duration::Quarter => (0, glyphs::rest_quarter(x, mid_y, space)),
        Duration::Eighth => (1, glyphs::rest_short(x, mid_y, space, 1)),
        Duration::Sixteenth => (2, glyphs::rest_short(x, mid_y, space, 2)),
        Duration::ThirtySecond => (3, glyphs::rest_short(x, mid_y, space, 3)),
        Duration::SixtyFourth => (4, glyphs::rest_short(x, mid_y, space, 4)),
        Duration::HundredTwentyEighth => (5, glyphs::rest_short(x, mid_y, space, 5)),
        // Long rests fill the space above the middle line. The class keeps their semantic value
        // available to CSS-capable hosts even though this minimal glyph uses the same block shape.
        Duration::Breve | Duration::Longa => (
            0,
            format!(
                r#"<rect class="acorde-rest-{}" x="{}" y="{}" width="{}" height="{}" fill="black"/>"#,
                if matches!(duration, Duration::Longa) {
                    "longa"
                } else {
                    "breve"
                },
                f(x - 0.25 * space),
                f(mid_y - space),
                f(0.5 * space),
                f(space)
            ),
        ),
        _ => (0, glyphs::rest_quarter(x, mid_y, space)),
    };
    let _ = flags;
    match smufl::rest(duration, x, mid_y, space) {
        Some(smufl_glyph) => body.push_str(&smufl_glyph),
        None => body.push_str(&glyph),
    }
    for d in 0..dot_count {
        body.push_str(&glyphs::augmentation_dot(
            x + (0.55 + 0.25 * d as f32) * space,
            mid_y - 0.25 * space,
            space,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_pitched_note(
    body: &mut String,
    note: &Note,
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    note_idx: usize,
    clef: &Clef,
    clef_bottom: i32,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    stem_up: bool,
    beam_tip: Option<f32>,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    opening_accidental_offset: f32,
) -> Result<(), RenderError> {
    let filled = matches!(
        note.duration,
        Duration::Quarter
            | Duration::Eighth
            | Duration::Sixteenth
            | Duration::ThirtySecond
            | Duration::SixtyFourth
            | Duration::HundredTwentyEighth
    );
    let has_stem = !matches!(
        note.duration,
        Duration::Whole | Duration::Breve | Duration::Longa
    );
    let flag_count = match note.duration {
        Duration::Eighth => 1,
        Duration::Sixteenth => 2,
        Duration::ThirtySecond => 3,
        Duration::SixtyFourth => 4,
        Duration::HundredTwentyEighth => 5,
        _ => 0,
    };

    let mut positions: Vec<i32> = Vec::with_capacity(note.pitches.len());
    for pitch in &note.pitches {
        positions.push(geometry::staff_position(
            &pitch.step,
            pitch.octave,
            clef_bottom,
        ));
    }
    let min_pos = *positions.iter().min().unwrap_or(&0);
    let max_pos = *positions.iter().max().unwrap_or(&0);
    let notehead_offsets = chord_notehead_offsets(&positions, stem_up);
    let has_accidentals: Vec<bool> = note
        .pitches
        .iter()
        .enumerate()
        .map(|(pitch_index, _)| {
            let key: AccKey = (part, staff, measure_idx, voice_idx, note_idx, pitch_index);
            mandatory.contains_key(&key) || courtesy.contains_key(&key)
        })
        .collect();
    let accidental_widths: Vec<f32> = note
        .pitches
        .iter()
        .enumerate()
        .map(|(pitch_index, pitch)| {
            let key: AccKey = (part, staff, measure_idx, voice_idx, note_idx, pitch_index);
            mandatory
                .get(&key)
                .or_else(|| courtesy.get(&key))
                .copied()
                .or((pitch.alter != 0).then_some(pitch.alter))
                .map_or(0.0, glyphs::accidental_width_u)
        })
        .collect();
    let mut accidental_offsets =
        chord_accidental_offsets(&positions, &has_accidentals, &accidental_widths);
    for offset in &mut accidental_offsets {
        *offset += opening_accidental_offset;
    }

    render_pitched_note_heads(
        body,
        note,
        &positions,
        &notehead_offsets,
        &accidental_offsets,
        part,
        staff,
        measure_idx,
        voice_idx,
        note_idx,
        x,
        staff_bottom_y,
        space,
        filled,
        mandatory,
        courtesy,
    )?;

    let mut stem_context = PitchedNoteStemContext {
        body,
        min_pos,
        max_pos,
        x,
        staff_bottom_y,
        space,
        stem_up,
        beam_tip,
        has_stem,
        flag_count,
    };
    render_pitched_note_stem_and_flags(&mut stem_context);
    let body = stem_context.body;
    render_pitched_note_dots(body, &positions, note.dot_count, x, staff_bottom_y, space);

    let _ = clef; // clef only needed indirectly via clef_bottom, kept for signature clarity
    Ok(())
}

/// Draw the stem and un-beamed flags shared by all pitches in a chord.
pub(super) struct PitchedNoteStemContext<'a> {
    pub(super) body: &'a mut String,
    pub(super) min_pos: i32,
    pub(super) max_pos: i32,
    pub(super) x: f32,
    pub(super) staff_bottom_y: f32,
    pub(super) space: f32,
    pub(super) stem_up: bool,
    pub(super) beam_tip: Option<f32>,
    pub(super) has_stem: bool,
    pub(super) flag_count: u8,
}

pub(super) fn unbeamed_stem_tip(
    far_pos: i32,
    staff_bottom: f32,
    space: f32,
    stem_up: bool,
    flag_count: u8,
) -> f32 {
    let far_y = staff_bottom + geometry::position_y(far_pos, space);
    let length = (3.5 + 0.75 * f32::from(flag_count.saturating_sub(2))) * space;
    if stem_up {
        (far_y - length).min(staff_bottom - 2.0 * space)
    } else {
        (far_y + length).max(staff_bottom - 2.0 * space)
    }
}

pub(super) fn render_pitched_note_stem_and_flags(context: &mut PitchedNoteStemContext<'_>) {
    if !context.has_stem {
        return;
    }
    let notehead_y = if context.stem_up {
        context.staff_bottom_y + geometry::position_y(context.min_pos, context.space)
    } else {
        context.staff_bottom_y + geometry::position_y(context.max_pos, context.space)
    };
    if let Some(tip_y) = context.beam_tip {
        context.body.push_str(&glyphs::stem_to(
            context.x,
            notehead_y,
            tip_y,
            context.space,
            context.stem_up,
        ));
        return;
    }

    // An unbeamed stem runs 3.5 spaces past the chord's stem-side note, a further 0.75 per flag
    // beyond two, and reaches the middle line from notes far outside the staff.
    let far_pos = if context.stem_up {
        context.max_pos
    } else {
        context.min_pos
    };
    let tip_y = unbeamed_stem_tip(
        far_pos,
        context.staff_bottom_y,
        context.space,
        context.stem_up,
        context.flag_count,
    );
    let stem_svg = glyphs::stem_to(context.x, notehead_y, tip_y, context.space, context.stem_up);
    context.body.push_str(&stem_svg);
    let x_off = glyphs::NOTEHEAD_RX_U * context.space * 0.92;
    let stem_x = if context.stem_up {
        context.x + x_off
    } else {
        context.x - x_off
    };
    if let Some(glyph) = smufl::flags(
        stem_x,
        tip_y,
        context.space,
        context.stem_up,
        usize::from(context.flag_count),
    ) {
        context.body.push_str(&glyph);
        return;
    }
    for i in 0..context.flag_count {
        let fy = tip_y
            + if context.stem_up {
                i as f32 * 0.75 * context.space
            } else {
                -(i as f32) * 0.75 * context.space
            };
        let x_off = glyphs::NOTEHEAD_RX_U * context.space * 0.92;
        let stem_x = if context.stem_up {
            context.x + x_off
        } else {
            context.x - x_off
        };
        context
            .body
            .push_str(&glyphs::flag(stem_x, fy, context.space, context.stem_up));
    }
}

/// Draw augmentation dots for every pitch row in a chord.
pub(super) fn render_pitched_note_dots(
    body: &mut String,
    positions: &[i32],
    dot_count: u8,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
) {
    if dot_count == 0 {
        return;
    }
    let dot_x = x + (glyphs::NOTEHEAD_RX_U + 0.35) * space;
    for &position in positions {
        let y = staff_bottom_y + geometry::position_y(position, space);
        // Dots sit in a space, never directly on a line — nudge up half a step if needed.
        let dot_y = if position % 2 == 0 {
            y - 0.5 * space
        } else {
            y
        };
        for dot_index in 0..dot_count {
            body.push_str(&glyphs::augmentation_dot(
                dot_x + dot_index as f32 * 0.3 * space,
                dot_y,
                space,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_pitched_note_heads(
    body: &mut String,
    note: &Note,
    positions: &[i32],
    notehead_offsets: &[f32],
    accidental_offsets: &[f32],
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    note_idx: usize,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    filled: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> Result<(), RenderError> {
    // Ledger lines (union across the chord's noteheads).
    let mut ledgers: Vec<i32> = Vec::new();
    for &p in positions {
        for lp in geometry::ledger_positions(p) {
            if !ledgers.contains(&lp) {
                ledgers.push(lp);
            }
        }
    }
    for lp in ledgers {
        let y = staff_bottom_y + geometry::position_y(lp, space);
        body.push_str(&glyphs::ledger_line(x, y, space));
    }

    // Accidentals (mandatory takes precedence over courtesy; unsupported |alter|>2 errors).
    // Heads displaced left of a down stem push the accidental column further left.
    let head_left_u = -notehead_offsets.iter().copied().fold(0.0_f32, f32::min);
    for (pitch_idx, _pitch) in note.pitches.iter().enumerate() {
        if note.is_unpitched {
            // Unpitched display-step/display-octave values locate the notehead only; an
            // alter value must not turn a percussion event into a pitched accidental.
            continue;
        }
        let key: AccKey = (part, staff, measure_idx, voice_idx, note_idx, pitch_idx);
        let y = staff_bottom_y + geometry::position_y(positions[pitch_idx], space);
        // Centre the accidental half its width plus a small gap left of the notehead.
        let alter_for_width = mandatory
            .get(&key)
            .or_else(|| courtesy.get(&key))
            .copied()
            .unwrap_or(0);
        let acc_x = x
            - (glyphs::NOTEHEAD_RX_U
                + 0.18
                + glyphs::accidental_width_u(alter_for_width) / 2.0
                + head_left_u
                + accidental_offsets[pitch_idx]
                // Clear a ghost note's left parenthesis.
                + if note.is_parenthesized(pitch_idx) { 0.4 } else { 0.0 })
                * space;
        if let Some(&alter) = mandatory.get(&key) {
            if alter.unsigned_abs() > 2 {
                return Err(RenderError::UnsupportedAccidental { alter });
            }
            body.push_str(&glyphs::accidental(alter, acc_x, y, space));
        } else if let Some(&alter) = courtesy.get(&key) {
            if alter.unsigned_abs() > 2 {
                return Err(RenderError::UnsupportedAccidental { alter });
            }
            body.push_str(&courtesy_wrapped(alter, acc_x - 0.15 * space, y, space));
        }
    }

    // Noteheads.
    for (pitch_index, &p) in positions.iter().enumerate() {
        let y = staff_bottom_y + geometry::position_y(p, space);
        let head_x = x + notehead_offsets[pitch_index] * space;
        let smufl_head = smufl::notehead(&note.note_head, &note.duration, filled, head_x, y, space);
        let drew_smufl_head = smufl_head.is_some();
        body.push_str(
            &smufl_head.unwrap_or_else(|| {
                glyphs::notehead_shape(&note.note_head, head_x, y, space, filled)
            }),
        );
        if pitch_index == 0 {
            render_chord_lines(body, note, x + notehead_offsets[0] * space, y, space);
        }
        // SMuFL's `noteheadDoubleWhole` already carries the breve's bars.
        if !drew_smufl_head && matches!(note.duration, Duration::Breve | Duration::Longa) {
            // A longa uses the same bounded fallback as a breve: a whole-note head between bars.
            let cx = x + notehead_offsets[pitch_index] * space;
            for side in [-1.0_f32, 1.0] {
                for offset in [0.12_f32, 0.28] {
                    let bar_x = cx + side * (glyphs::NOTEHEAD_RX_U + offset) * space;
                    let _ = write!(
                        body,
                        r#"<line class="acorde-{}-bar" x1="{bx}" y1="{}" x2="{bx}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                        if matches!(note.duration, Duration::Longa) {
                            "longa"
                        } else {
                            "breve"
                        },
                        f(y - 0.6 * space),
                        f(y + 0.6 * space),
                        f(0.1 * space),
                        bx = f(bar_x)
                    );
                }
            }
        }
        if note.is_parenthesized(pitch_index) {
            body.push_str(&notehead_parentheses(
                x + notehead_offsets[pitch_index] * space,
                y,
                space,
            ));
        }
    }

    // Preserve exact microtonal intent visibly instead of silently reducing it to the
    // diatonic notehead/accidental subset. Hosts with a richer glyph set can replace or augment
    // this explicit marker without changing the canonical pitch data.
    for (pitch_index, pitch) in note.pitches.iter().enumerate() {
        if pitch.microtone_cents != 0 {
            let y =
                staff_bottom_y + geometry::position_y(positions[pitch_index], space) - 1.25 * space;
            write_microtone_marker(
                body,
                x + (0.65 + pitch_index as f32 * 0.55) * space,
                y,
                space,
                pitch_index,
                pitch.microtone_cents,
            );
        }
    }
    Ok(())
}

/// Horizontally separate adjacent diatonic chord tones (seconds) while leaving wider intervals
/// vertically aligned. The source pitch order is not trusted; offsets are assigned by sorted
/// staff position and then mapped back to the original pitch indexes.
///
/// As engravers do, the stem side decides the direction: with the stem up the upper head of a
/// second moves right of the stem; with the stem down the lower head moves left of it.
pub(super) fn chord_notehead_offsets(positions: &[i32], stem_up: bool) -> Vec<f32> {
    let mut offsets = vec![0.0; positions.len()];
    let mut ordered: Vec<usize> = (0..positions.len()).collect();
    ordered.sort_by_key(|&index| positions[index]);
    if !stem_up {
        ordered.reverse();
    }
    let shift = if stem_up {
        CHORD_SECOND_SHIFT_U
    } else {
        -CHORD_SECOND_SHIFT_U
    };
    let mut shifted = false;
    for pair in ordered.windows(2) {
        if (positions[pair[1]] - positions[pair[0]]).abs() <= 1 {
            shifted = !shifted;
            offsets[pair[1]] = if shifted { shift } else { 0.0 };
        } else {
            shifted = false;
        }
    }
    offsets
}

/// Add leftward columns for vertically adjacent chord accidentals. Wide intervals retain the
/// ordinary single accidental column, while a cluster gets deterministic spacing without
/// changing pitch order or the notehead/stem anchor.
pub(super) fn chord_accidental_offsets(
    positions: &[i32],
    has_accidentals: &[bool],
    accidental_widths: &[f32],
) -> Vec<f32> {
    let mut offsets = vec![0.0; positions.len()];
    let mut ordered: Vec<usize> = (0..positions.len()).collect();
    ordered.sort_by_key(|&index| positions[index]);
    for (ordered_index, &pitch_index) in ordered.iter().enumerate() {
        if !has_accidentals.get(pitch_index).copied().unwrap_or(false) {
            continue;
        }
        let mut column = 0usize;
        for &previous in ordered[..ordered_index].iter().rev() {
            if !has_accidentals.get(previous).copied().unwrap_or(false) {
                continue;
            }
            if (positions[pitch_index] - positions[previous]).abs() <= 1 {
                let previous_width = accidental_widths.get(previous).copied().unwrap_or(0.0);
                let current_width = accidental_widths.get(pitch_index).copied().unwrap_or(0.0);
                let required = offsets[previous] + (previous_width + current_width) / 2.0 + 0.18;
                offsets[pitch_index] = offsets[pitch_index].max(required);
                column = column.max((offsets[pitch_index] / 0.65_f32).ceil() as usize);
            } else {
                break;
            }
        }
        offsets[pitch_index] = offsets[pitch_index].max(column as f32 * 0.65);
    }
    offsets
}

/// Jazz slides at a notehead: a scoop or plop curving in from the left (below or above), a
/// doit or fall-off curving out to the right (up or down).
pub(super) fn render_chord_lines(body: &mut String, note: &Note, cx: f32, cy: f32, space: f32) {
    for articulation in note.visible_articulations() {
        let (class, from_left, rise) = match articulation {
            acorde_core::Articulation::Scoop => ("acorde-scoop", true, 1.0_f32),
            acorde_core::Articulation::Plop => ("acorde-plop", true, -1.0),
            acorde_core::Articulation::Doit => ("acorde-doit", false, -1.0),
            acorde_core::Articulation::Falloff => ("acorde-falloff", false, 1.0),
            _ => continue,
        };
        let edge = (glyphs::NOTEHEAD_RX_U + 0.2) * space;
        let (near_x, far_x) = if from_left {
            (cx - edge, cx - edge - 1.6 * space)
        } else {
            (cx + edge, cx + edge + 1.6 * space)
        };
        // SVG y grows downward: a scoop starts below, a doit ends above.
        let far_y = cy + rise * 1.3 * space;
        let (control_x, control_y) = if from_left {
            (near_x - 0.4 * space, cy + rise * 0.1 * space)
        } else {
            (near_x + 0.9 * space, cy)
        };
        let _ = write!(
            body,
            r#"<path class="acorde-articulation {class}" d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
            f(far_x),
            f(far_y),
            f(control_x),
            f(control_y),
            f(near_x),
            f(cy),
            f(0.1 * space)
        );
    }
}

/// Parentheses around a ghost note's notehead.
pub(super) fn notehead_parentheses(cx: f32, cy: f32, space: f32) -> String {
    let half_w = (glyphs::NOTEHEAD_RX_U + 0.22) * space;
    let half_h = 0.6 * space;
    let bulge = 0.18 * space;
    let sw = f(0.08 * space);
    let arc = |x: f32, bow: f32| {
        format!(
            r#"<path d="M {x1},{y1} Q {xc},{yc} {x1},{y2}" fill="none" stroke="black" stroke-width="{sw}"/>"#,
            x1 = f(x),
            y1 = f(cy - half_h),
            xc = f(x + bow),
            yc = f(cy),
            y2 = f(cy + half_h)
        )
    };
    format!(
        r#"<g class="acorde-ghost">{}{}</g>"#,
        arc(cx - half_w, -bulge),
        arc(cx + half_w, bulge)
    )
}

pub(super) fn courtesy_wrapped(alter: i8, cx: f32, cy: f32, space: f32) -> String {
    let glyph = glyphs::accidental(alter, cx, cy, space);
    let half_w = (glyphs::accidental_width_u(alter) / 2.0 + 0.15) * space;
    let half_h = 0.9 * space;
    let sw = f(0.07 * space);
    let left = format!(
        r#"<path d="M {x1},{y1} Q {xc},{yc} {x1},{y2}" fill="none" stroke="black" stroke-width="{sw}"/>"#,
        x1 = f(cx - half_w),
        y1 = f(cy - half_h),
        xc = f(cx - half_w - 0.15 * space),
        yc = f(cy),
        y2 = f(cy + half_h)
    );
    let right = format!(
        r#"<path d="M {x1},{y1} Q {xc},{yc} {x1},{y2}" fill="none" stroke="black" stroke-width="{sw}"/>"#,
        x1 = f(cx + half_w),
        y1 = f(cy - half_h),
        xc = f(cx + half_w + 0.15 * space),
        yc = f(cy),
        y2 = f(cy + half_h)
    );
    format!(r#"<g class="acorde-courtesy">{left}{glyph}{right}</g>"#)
}
