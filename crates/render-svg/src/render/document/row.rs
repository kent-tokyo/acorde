use super::*;

/// Where drawing has reached inside one system.
pub(super) struct RowCursor {
    /// Left edge of the next measure.
    pub(super) mx: f32,
    /// Clef in force on each staff.
    pub(super) row_clefs: Vec<Clef>,
    /// Clefs drawn before the barline just passed.
    pub(super) previous_barline_clefs: Vec<Option<Clef>>,
    /// Where the system's volta segment starts, with its number if it opens there.
    pub(super) volta_start: Option<(f32, Option<u8>)>,
    /// Finished volta segments: (start, end, number, closing hook).
    pub(super) volta_segments: Vec<(f32, f32, Option<u8>, bool)>,
}

/// A volta (1st/2nd ending) still open at the end of a system; the only thing one system
/// hands to the next while drawing.
#[derive(Clone, Copy, Default)]
pub(super) struct OpenVolta {
    /// Ending number.
    pub(super) number: Option<u8>,
    /// Whether that open ending is unprinted (`print-object="no"`).
    pub(super) hidden: bool,
}

/// Draw one system, continuing `volta` from the system above, and return what stays open.
pub(super) fn render_row(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    state: &mut RenderState<'_>,
    mut volta: OpenVolta,
) -> Result<OpenVolta, RenderError> {
    render_system_start(ctx, plan, &mut state.body)?;
    let mut cursor = RowCursor {
        mx: plan.left_margin_u * ctx.space + plan.header_width_u * ctx.space,
        row_clefs: plan
            .staff_states
            .iter()
            .map(|state| state.clef.clone())
            .collect(),
        previous_barline_clefs: vec![None; ctx.staff_refs.len()],
        volta_start: None,
        volta_segments: Vec::new(),
    };
    state.row_extents[plan.row_idx].0 = cursor.mx;
    for (col, &measure_idx) in plan.row.measure_indices.iter().enumerate() {
        render_column(ctx, plan, state, &mut cursor, col, measure_idx)?;
        track_volta(ctx, plan, &mut cursor, &mut volta, col, measure_idx);
        cursor.mx += plan.measure_widths[col];
    }
    state.row_extents[plan.row_idx].1 = cursor.mx;
    render_volta_brackets(ctx, plan, state, &cursor.volta_segments);
    Ok(volta)
}

/// Staff lines and headers of every staff, the line joining them and the part groups.
fn render_system_start(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    body: &mut String,
) -> Result<(), RenderError> {
    let RenderContext {
        score,
        options,
        space,
        ref staff_refs,
        ref staff_heights_u,
        ..
    } = *ctx;
    let RowPlan {
        row_idx,
        left_margin_u,
        row_content_width,
        ref staff_states,
        ref row_staff_visible,
        draw_time,
        ref previous_keys,
        ref staff_y,
        ref staff_line_ranges,
        ..
    } = *plan;
    // Staff lines + headers for every staff in the system.
    for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
        if !row_staff_visible[si_idx] {
            continue;
        }
        let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
        if options.interactive {
            let _ = write!(
                body,
                r#"<g class="acorde-staff-group" data-acorde-kind="staff-group" data-part="{}" data-staff="{}" data-row="{}">"#,
                pi, si, row_idx
            );
        }
        write_staff_lines(
            body,
            left_margin_u * space,
            left_margin_u * space + row_content_width,
            bottom_y,
            space,
            staff_line_count(&score.parts[pi].staves[si]),
            score.parts[pi].staves[si].presentation.line_distance,
        );
        let state = &staff_states[si_idx];
        let mut hx = left_margin_u * space;
        if let Some(tab) = score.parts[pi].staves[si].tablature.as_ref() {
            // Tablature staves carry a TAB clef and no key signature, as in MuseScore and
            // alphaTab; the key's space stays reserved so columns align across staves.
            hx += write_tab_clef(body, hx, bottom_y, space, tab.lines);
            hx += HEADER_GAP_U * space;
        } else {
            hx += CLEF_INSET_U * space;
            hx += write_clef(body, &state.clef, hx, bottom_y, space)?;
            hx += HEADER_GAP_U * space;
            hx += write_key_cancellations(
                body,
                &state.clef,
                previous_keys[si_idx],
                state.key_fifths,
                hx,
                bottom_y,
                space,
            );
            hx += write_key_signature(body, &state.clef, state.key_fifths, hx, bottom_y, space)?;
            if state.key_fifths != 0 {
                hx += KEY_TIME_GAP_U * space;
            }
        }
        hx += HEADER_GAP_U * space;
        if draw_time && !state.time_sig_hidden {
            write_time_signature(
                body,
                &state.time_sig,
                state.time_symbol,
                hx,
                bottom_y,
                space,
            );
        }
        if options.interactive {
            body.push_str("</g>");
        }
        let _ = (pi, si); // staff-scoped state only; part/staff used below for data-* attrs
    }
    // A system of more than one staff opens with one line joining all of them, whether
    // or not its parts are grouped; without it the staves of one system read as separate
    // systems.
    let visible_ranges: Vec<(f32, f32)> = staff_line_ranges
        .iter()
        .zip(row_staff_visible)
        .filter_map(|(range, &visible)| visible.then_some(*range))
        .collect();
    if let (true, Some(first), Some(last)) = (
        visible_ranges.len() > 1,
        visible_ranges.first(),
        visible_ranges.last(),
    ) {
        let _ = write!(
            body,
            r#"<line class="acorde-system-barline" x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="black" stroke-width="{sw}"/>"#,
            x = f(left_margin_u * space),
            y1 = f(first.0),
            y2 = f(last.1),
            sw = f(glyphs::THIN_BARLINE_U * space)
        );
    }
    if !score.part_groups.is_empty()
        || score
            .parts
            .iter()
            .any(|part| !part.staff_groups.is_empty() || implicit_piano_brace(part))
    {
        render_part_groups(
            body,
            score,
            staff_refs,
            staff_y,
            staff_heights_u,
            row_staff_visible,
            row_idx,
            left_margin_u,
            space,
        );
    }
    Ok(())
}

/// Follow the endings through the bar in column `col`, collecting the bracket segments of
/// this system.
fn track_volta(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    cursor: &mut RowCursor,
    volta: &mut OpenVolta,
    col: usize,
    measure_idx: usize,
) {
    let RenderContext {
        score,
        space,
        ref staff_refs,
        ..
    } = *ctx;
    let row = plan.row;
    let mwidth = plan.measure_widths[col];
    let measure = &score.parts[staff_refs[0].0].staves[staff_refs[0].1].measures[measure_idx];
    // Volta brackets over the top staff: opened with their number, closed with a
    // hook at an ending's last bar, carried unlabelled into the next system. Drawn
    // once the system's notes are placed, clear of the highest of them.
    let begins = measure
        .volta
        .as_ref()
        .filter(|volta| matches!(volta.kind.as_str(), "begin" | "begin_end"));
    if let Some(bracket) = begins {
        volta.number = Some(bracket.number);
        volta.hidden = measure.volta_hidden;
        cursor.volta_start =
            (!volta.hidden).then_some((cursor.mx + 0.2 * space, Some(bracket.number)));
    } else if col == 0 && volta.number.is_some() && !volta.hidden {
        cursor.volta_start = Some((cursor.mx, None));
    }
    // An ending whose source never stops it closes at the repeat that sends the
    // music back (Grandval, "Les clochettes": a first ending left open ran
    // over every later system to the end of the song).
    let ends = measure
        .volta
        .as_ref()
        .is_some_and(|volta| matches!(volta.kind.as_str(), "end" | "begin_end"))
        || (volta.number.is_some()
            && matches!(
                measure.barline_right,
                acorde_core::Barline::RepeatEnd | acorde_core::Barline::RepeatBoth
            ));
    if ends && cursor.volta_start.is_none() {
        volta.number = None;
        volta.hidden = false;
    }
    let row_ends = col + 1 == row.measure_indices.len();
    if let Some((start_x, label)) = cursor.volta_start
        && (ends || row_ends)
    {
        cursor
            .volta_segments
            .push((start_x, cursor.mx + mwidth - 0.2 * space, label, ends));
        cursor.volta_start = None;
        if ends {
            volta.number = None;
        }
    }
}

/// Draw the volta segments of a system once its notes are placed, clear of the highest one.
fn render_volta_brackets(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    state: &mut RenderState<'_>,
    volta_segments: &[(f32, f32, Option<u8>, bool)],
) {
    let space = ctx.space;
    let row_idx = plan.row_idx;
    let system_top_y = plan.row_top_y;
    let staff_refs = &ctx.staff_refs;
    let RenderState {
        body, note_points, ..
    } = state;
    if let Some(&(top_part, top_staff)) = staff_refs.first() {
        for &(start_x, end_x, label, closes) in volta_segments {
            // Clear the top staff's notes under the bracket (their anchors plus a stem).
            let highest_note = note_points
                .iter()
                .filter(|(key, point)| {
                    key.0 == top_part
                        && key.1 == top_staff
                        && point.3 == row_idx
                        && point.0 >= start_x - space
                        && point.0 <= end_x + space
                })
                .map(|(_, point)| point.1 - 3.8 * space)
                .fold(f32::INFINITY, f32::min);
            // Fingerings stand between the notes and the bracket; under its start they
            // clear the ending's number as well.
            let highest_fingering = note_points
                .iter()
                .filter(|(key, point)| {
                    key.0 == top_part
                        && key.1 == top_staff
                        && point.3 == row_idx
                        && point.0 >= start_x
                        && point.0 <= end_x
                })
                .filter_map(|(key, point)| {
                    let note = ctx.score.parts[key.0].staves[key.1]
                        .measures
                        .get(key.2)?
                        .voices
                        .get(key.3)?
                        .get(key.4)?;
                    let labels = crate::annotations::finger_labels(note).len();
                    (labels > 0).then(|| {
                        let head = point.1 - if point.2 { 3.5 } else { 1.0 } * space;
                        let under_number = label.is_some() && point.0 < start_x + 3.5 * space;
                        head.min(system_top_y)
                            - (0.35 + 1.75 * labels as f32) * space
                            - if under_number { 2.2 } else { 0.4 } * space
                    })
                })
                .fold(f32::INFINITY, f32::min);
            let y = (system_top_y - 2.4 * space)
                .min(highest_note)
                .min(highest_fingering);
            let hook = 1.8 * space;
            let mut d = if label.is_some() {
                format!("M {} {} L {} {}", f(start_x), f(y + hook), f(start_x), f(y))
            } else {
                format!("M {} {}", f(start_x), f(y))
            };
            let _ = write!(d, " L {} {}", f(end_x), f(y));
            if closes {
                let _ = write!(d, " L {} {}", f(end_x), f(y + hook));
            }
            let _ = write!(
                body,
                r#"<path class="acorde-volta" d="{d}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(0.1 * space)
            );
            if let Some(number) = label {
                let _ = write!(
                    body,
                    r#"<text class="acorde-volta-number" x="{}" y="{}" font-family="serif" font-size="{}">{number}.</text>"#,
                    f(start_x + 0.3 * space),
                    f(y + 1.3 * space),
                    f(if measured_print_active() {
                        1.5 * space
                    } else {
                        1.3 * space
                    })
                );
            }
        }
    }
}
