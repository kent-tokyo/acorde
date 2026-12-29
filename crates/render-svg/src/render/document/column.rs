use super::*;

/// One measure column of a system: what is shared by every staff drawn in it.
struct Column {
    col: usize,
    measure_idx: usize,
    width: f32,
    /// Width left to the notes when a clef is drawn before the barline.
    notes_width: f32,
    /// Whether staves may align their opening accidentals; turned off for a retry.
    shared_alignment: bool,
}

/// Draw the bar in column `col` on every staff, its text, barlines and bar number.
pub(super) fn render_column(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    state: &mut RenderState<'_>,
    cursor: &mut RowCursor,
    col: usize,
    measure_idx: usize,
) -> Result<(), RenderError> {
    let RenderContext {
        score,
        print_placement,
        space,
        ref staff_refs,
        ..
    } = *ctx;
    let RowPlan {
        row,
        ref row_staff_visible,
        ref courtesy_clefs,
        courtesy_clef_width_u,
        courtesy_key_width_u,
        ref measure_widths,
        row_idx,
        ..
    } = *plan;
    let mx = cursor.mx;
    let mwidth = measure_widths[col];
    // Inside a measured print system, a clef change at the next barline is
    // drawn before it, as engraved music does, in the room the bar reserves for
    // a courtesy clef; the next bar then needs no clef lead of its own.
    let barline_clefs: Vec<Option<Clef>> = if col + 1 == row.measure_indices.len() {
        courtesy_clefs.clone()
    } else if measured_print_active() && print_placement.is_some() {
        staff_refs
            .iter()
            .enumerate()
            .map(|(si_idx, &(pi, si))| {
                let staff = &score.parts[pi].staves[si];
                (row_staff_visible[si_idx]
                    && staff_facts::tablature_at(staff, measure_idx + 1).is_none())
                .then(|| courtesy_clef_after(staff, measure_idx).cloned())
                .flatten()
            })
            .collect()
    } else {
        vec![None; staff_refs.len()]
    };
    // The bar's notes stop short of a clef before its barline.
    let notes_width = if col + 1 == row.measure_indices.len() {
        mwidth - (courtesy_clef_width_u + courtesy_key_width_u) * space
    } else if barline_clefs.iter().any(Option::is_some) {
        mwidth - courtesy_clef_reserve_u(score, measure_idx) * space
    } else {
        mwidth
    };
    state.measure_lefts.insert((row_idx, measure_idx), mx);
    let saved_clefs = cursor.row_clefs.clone();
    let body_checkpoint = state.body.len();
    let obstacle_checkpoint = state.resolved_annotation_obstacles.len();
    let mut column = Column {
        col,
        measure_idx,
        width: mwidth,
        notes_width,
        shared_alignment: true,
    };
    loop {
        let mut deferred_texts = Vec::new();
        for (si_idx, &visible) in row_staff_visible.iter().enumerate() {
            if !visible {
                continue;
            }
            render_column_staff(
                ctx,
                plan,
                state,
                cursor,
                &column,
                &saved_clefs,
                si_idx,
                &mut deferred_texts,
            )?;
        }
        let text_clear = render_column_texts(ctx, plan, state, &column, deferred_texts)?;
        if text_clear || !column.shared_alignment {
            break;
        }
        // If an aligned attempt has no usable lane, restore the previous
        // conservative spacing instead of introducing a new collision.
        state.body.truncate(body_checkpoint);
        state
            .resolved_annotation_obstacles
            .truncate(obstacle_checkpoint);
        cursor.row_clefs.clone_from(&saved_clefs);
        state.note_points.remove_measure(measure_idx);
        state
            .beam_tip_points
            .retain(|&(_, _, measure, _, _), _| measure != measure_idx);
        column.shared_alignment = false;
    }
    render_column_barlines(ctx, plan, &mut state.body, cursor, &column, &barline_clefs)?;
    cursor.previous_barline_clefs = barline_clefs;
    render_bar_number(ctx, plan, &mut state.body, col, measure_idx);
    Ok(())
}

/// Clef, key and time signature changes written at the start of one staff's bar. Returns
/// the room a new clef takes ahead of the notes, in staff spaces.
fn render_inline_signatures(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    body: &mut String,
    cursor: &mut RowCursor,
    column: &Column,
    si_idx: usize,
    bottom_y: f32,
) -> Result<f32, RenderError> {
    let RenderContext {
        score,
        space,
        ref staff_refs,
        ..
    } = *ctx;
    let RowPlan {
        ref inline_keys,
        ref inline_key_widths_u,
        ref inline_meters,
        ..
    } = *plan;
    let (pi, si) = staff_refs[si_idx];
    let &Column {
        col, measure_idx, ..
    } = column;
    let staff_ref = &score.parts[pi].staves[si];
    let mut clef_lead_u = 0.0;
    if col > 0
        && staff_facts::tablature_at(staff_ref, measure_idx).is_none()
        && let Some(change) = staff_ref.measures[measure_idx].clef.as_ref()
        && *change != cursor.row_clefs[si_idx]
        && cursor.previous_barline_clefs[si_idx].as_ref() == Some(change)
    {
        cursor.row_clefs[si_idx] = change.clone();
    } else if col > 0
        && staff_facts::tablature_at(staff_ref, measure_idx).is_none()
        && let Some(change) = staff_ref.measures[measure_idx].clef.as_ref()
        && *change != cursor.row_clefs[si_idx]
    {
        geometry::clef_bottom_line(change)?;
        let clef_x = cursor.mx + 0.4 * space;
        let mut glyph = String::new();
        let width = write_clef(&mut glyph, change, clef_x, bottom_y, space)?;
        let _ = write!(
            body,
            r#"<g class="acorde-clef-change" transform="translate({x} {y}) scale(0.75) translate({nx} {ny})">{glyph}</g>"#,
            x = f(clef_x),
            y = f(bottom_y),
            nx = f(-clef_x),
            ny = f(-bottom_y)
        );
        clef_lead_u = 0.4 + width / space * 0.75;
        cursor.row_clefs[si_idx] = change.clone();
    }
    // The dots of a forward repeat stand between the barline and the signatures; the
    // bar's lead already holds room for them.
    let repeat_u = if matches!(
        staff_ref.measures[measure_idx].barline_left,
        acorde_core::Barline::RepeatStart | acorde_core::Barline::RepeatBoth
    ) {
        0.8
    } else {
        0.0
    };
    if let Some((old, new)) = inline_keys[col][si_idx] {
        let key_x = cursor.mx + (clef_lead_u + repeat_u + 0.4) * space;
        let width = write_key_cancellations(
            body,
            &cursor.row_clefs[si_idx],
            old,
            new,
            key_x,
            bottom_y,
            space,
        );
        write_key_signature(
            body,
            &cursor.row_clefs[si_idx],
            new,
            key_x + width,
            bottom_y,
            space,
        )?;
    }
    if let Some((time, symbol)) = inline_meters[col][si_idx].as_ref() {
        let time_x = cursor.mx + (clef_lead_u + repeat_u + inline_key_widths_u[col] + 0.4) * space;
        let _ = write!(
            body,
            r#"<g class="acorde-time-sig-change" data-part="{pi}" data-staff="{si}" data-measure="{measure_idx}">"#
        );
        write_time_signature(body, time, *symbol, time_x, bottom_y, space);
        body.push_str("</g>");
    }
    Ok(clef_lead_u)
}

/// Where this part's other staves sit, for notes written across to them, and the clefs
/// those notes read there: the staff's clef at this bar's start, then its changes inside
/// the bar. The cursor's clefs cannot say: a staff drawn later has not applied this bar's
/// clef change yet, and one drawn earlier has already moved on to its last mid-bar clef.
fn cross_staff_frames(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    column: &Column,
    saved_clefs: &[Clef],
    pi: usize,
    si: usize,
) -> HashMap<usize, CrossFrame> {
    let RenderContext {
        score,
        space,
        ref staff_refs,
        ref staff_heights_u,
        ..
    } = *ctx;
    let RowPlan {
        ref row_staff_visible,
        ref staff_y,
        ..
    } = *plan;
    let &Column {
        col, measure_idx, ..
    } = column;
    let mut cross_frames: HashMap<usize, CrossFrame> = HashMap::new();
    for (other_idx, &(other_pi, other_si)) in staff_refs.iter().enumerate() {
        let other_measure = score.parts[other_pi].staves[other_si]
            .measures
            .get(measure_idx);
        let other_clef = other_measure
            .and_then(|m| m.clef.as_ref())
            .filter(|_| col > 0)
            .unwrap_or(&saved_clefs[other_idx]);
        if other_pi == pi
            && other_si != si
            && row_staff_visible[other_idx]
            && let Ok(bottom_line) = geometry::clef_bottom_line(other_clef)
        {
            let changes = other_measure
                .map(|m| {
                    m.mid_clefs
                        .iter()
                        .filter_map(|change| {
                            Some((
                                change.offset.beats()?,
                                geometry::clef_bottom_line(&change.clef).ok()?,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
            cross_frames.insert(
                other_si,
                CrossFrame {
                    bottom_line,
                    changes,
                    bottom_y: staff_y[other_idx] + staff_heights_u[other_idx] * space,
                },
            );
        }
    }
    cross_frames
}

/// Draw one staff's bar, leaving its text queued until every staff's notes are placed.
#[allow(clippy::too_many_arguments)]
fn render_column_staff(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    state: &mut RenderState<'_>,
    cursor: &mut RowCursor,
    column: &Column,
    saved_clefs: &[Clef],
    si_idx: usize,
    deferred_texts: &mut Vec<DeferredMeasureText>,
) -> Result<(), RenderError> {
    let RenderContext {
        score,
        layout,
        options,
        print_placement,
        space,
        ref staff_refs,
        ref mandatory,
        ref courtesy,
        ref staff_heights_u,
        ref ottava_shifts,
        ..
    } = *ctx;
    let RowPlan {
        row_idx,
        header_width_u,
        ref inline_key_widths_u,
        ref inline_meter_widths_u,
        ref staff_y,
        ..
    } = *plan;
    let &Column {
        col,
        measure_idx,
        notes_width,
        shared_alignment,
        ..
    } = column;
    let lyric_room_u = |col: usize| {
        lyric_room_u(
            col,
            header_width_u,
            inline_meter_widths_u,
            inline_key_widths_u,
        )
    };
    let (pi, si) = staff_refs[si_idx];
    let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
    let staff_ref = &score.parts[pi].staves[si];
    let clef_lead_u =
        render_inline_signatures(ctx, plan, &mut state.body, cursor, column, si_idx, bottom_y)?;
    let clef = &cursor.row_clefs[si_idx];
    let cross_frames = cross_staff_frames(ctx, plan, column, saved_clefs, pi, si);
    let mut measure_body = String::new();
    render_measure(MeasureArgs {
        body: &mut measure_body,
        score,
        layout,
        part: pi,
        staff: si,
        measure_idx,
        row_idx,
        follows_barline: col > 0,
        clef,
        x: cursor.mx,
        bottom_y,
        width: notes_width,
        clef_lead_u: clef_lead_u + inline_meter_widths_u[col] + inline_key_widths_u[col],
        lyric_room_u: lyric_room_u(col),
        cross_frames: &cross_frames,
        space,
        lyric_font_size_u: if print_placement.is_some() {
            print_lyric_font_size_u().max(12.0 / space)
        } else {
            LYRIC_FONT_SIZE_U
        },
        lyric_char_width_u: if print_placement.is_some() {
            PRINT_LYRIC_CHAR_WIDTH_U
        } else {
            LYRIC_CHAR_WIDTH_U
        },
        lyric_baseline_y: state.lyric_baselines.get(&(pi, si, row_idx)).copied(),
        lyric_above_baseline_y: state.upper_lyric_baselines.get(&(pi, si, row_idx)).copied(),
        lyric_baselines: &state.lyric_baselines,
        upper_lyric_baselines: &state.upper_lyric_baselines,
        chord_size_u: CHORD_FONT_SIZE_U,
        interactive: options.interactive,
        mandatory,
        courtesy,
        note_points: &mut state.note_points,
        beam_tip_points: &mut state.beam_tip_points,
        resolved_annotation_obstacles: &mut state.resolved_annotation_obstacles,
        deferred_texts,
        allow_shared_alignment: shared_alignment,
        ottava_shifts,
    })?;
    if let Some(gap) = state
        .lyric_space_after
        .as_deref_mut()
        .and_then(|g| g.get_mut(si_idx))
        && let Some(text) = deferred_texts.last()
    {
        // Collision resolution can move a syllable below its nominal verse line.
        for lyric in text
            .semantic_placements
            .iter()
            .filter(|p| p.resource_key.starts_with("lyric:"))
        {
            let bottom = lyric.y_mm + lyric.metrics.top_mm + lyric.metrics.height_mm;
            *gap = gap.max((bottom - bottom_y) / space + 0.5);
        }
    }
    deferred_texts
        .last_mut()
        .expect("each measure queues its text")
        .measure_body = measure_body;
    if staff_facts::tablature_at(staff_ref, measure_idx).is_none()
        && let Some(change) = staff_ref.measures[measure_idx].mid_clefs.last()
    {
        cursor.row_clefs[si_idx] = change.clef.clone();
    }
    Ok(())
}

/// Place the text of a column once every staff's notes are known. Returns whether all of it
/// found a clear lane.
fn render_column_texts(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    state: &mut RenderState<'_>,
    column: &Column,
    deferred_texts: Vec<DeferredMeasureText>,
) -> Result<bool, RenderError> {
    let RenderContext {
        score,
        layout,
        config,
        options,
        print_placement,
        space,
        ref staff_refs,
        ..
    } = *ctx;
    let row = plan.row;
    let shared_alignment = column.shared_alignment;
    let RenderState {
        body,
        note_points,
        beam_tip_points,
        ..
    } = state;
    let mut text_clear = true;
    // Notes on every staff must be placed before inter-staff text collision checks.
    let row_end_x = deferred_texts
        .iter()
        .map(|text| text.x + text.width)
        .fold(f32::NEG_INFINITY, f32::max);
    let _row_end = RowTextEndScope::new(row_end_x);
    for text in deferred_texts {
        let mut neighbor_heads = Vec::new();
        for &(pi, si) in staff_refs {
            let Some(measure) = score.parts[pi].staves[si].measures.get(text.measure) else {
                continue;
            };
            for (vi, voice) in measure.voices.iter().enumerate() {
                for (ni, note) in voice.iter().enumerate() {
                    let Some(&(head_x, head_y, stem_up, row)) =
                        note_points.get(&(pi, si, text.measure, vi, ni))
                    else {
                        continue;
                    };
                    if row != text.row || note.is_rest {
                        continue;
                    }
                    let positions: Vec<_> = note
                        .pitches
                        .iter()
                        .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
                        .collect();
                    let reference = if stem_up {
                        positions.iter().min()
                    } else {
                        positions.iter().max()
                    };
                    if let Some(reference) = reference {
                        let offsets = chord_notehead_offsets(&positions, stem_up);
                        for (position, offset) in positions.iter().zip(offsets) {
                            neighbor_heads.push((
                                head_x + offset * space,
                                head_y - ((*position - *reference) as f32 * 0.5) * space,
                            ));
                        }
                    }
                }
            }
        }
        body.push_str(
            text.measure_body
                .strip_suffix("</g>")
                .expect("measure group closes"),
        );
        let measure = &score.parts[text.part].staves[text.staff].measures[text.measure];
        let above_escape = if shared_alignment
            && print_placement.is_none()
            && layout.rows.len() == 1
            && row.measure_indices.len() == 1
            && score.parts.len() == 1
            && score.parts[0].staves.len() == 1
            && staff_facts::tablature_at(&score.parts[text.part].staves[text.staff], text.measure)
                .is_none()
            && simple_above_text_escape(score, measure)
            && text.semantic_placements.is_empty()
        {
            let top = neighbor_heads
                .iter()
                .map(|&(_, y)| y)
                .chain(beam_tip_points.iter().filter_map(|(&(p, s, m, _, _), &y)| {
                    (p == text.part && s == text.staff && m == text.measure).then_some(y)
                }))
                .fold(
                    text.bottom_y - staff_height_u(score, text.part, text.staff) * space,
                    f32::min,
                );
            Some((top - 2.0 * space, options.width))
        } else {
            None
        };
        text_clear &= render_measure_text(
            body,
            &score.parts[text.part].staves[text.staff].measures[text.measure],
            text.part,
            text.staff,
            text.measure,
            text.total_beats,
            text.content_x0,
            text.x,
            text.bottom_y,
            text.width,
            space,
            options.interactive,
            config.measure_text_scale(),
            note_points,
            &text.semantic_placements,
            &neighbor_heads,
            above_escape,
            &placed_slur_curves(
                score,
                layout,
                note_points,
                beam_tip_points,
                text.measure,
                text.x + text.width,
                space,
            ),
            default_expression_below(score, text.part, text.staff, measure),
        )?;
        body.push_str("</g>");
    }
    Ok(text_clear)
}

/// Courtesy clefs and the barlines at both ends of a column.
fn render_column_barlines(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    body: &mut String,
    cursor: &RowCursor,
    column: &Column,
    barline_clefs: &[Option<Clef>],
) -> Result<(), RenderError> {
    let RenderContext {
        score,
        space,
        ref staff_refs,
        ref staff_heights_u,
        ..
    } = *ctx;
    let RowPlan {
        ref row_staff_visible,
        ref staff_y,
        ref staff_line_ranges,
        ref courtesy_keys,
        courtesy_key_width_u,
        row,
        ..
    } = *plan;
    let &Column {
        col,
        measure_idx,
        width: mwidth,
        notes_width,
        ..
    } = column;
    // A courtesy key signature follows the system's last barline.
    let ends_system = col + 1 == row.measure_indices.len();
    let key_room = if ends_system {
        courtesy_key_width_u * space
    } else {
        0.0
    };
    let bar_x = cursor.mx + mwidth - key_room;
    {
        for (si_idx, change) in barline_clefs.iter().enumerate() {
            let Some(change) = change else { continue };
            let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
            let clef_x = cursor.mx + notes_width + 0.3 * space;
            let mut glyph = String::new();
            write_clef(&mut glyph, change, clef_x, bottom_y, space)?;
            let _ = write!(
                body,
                r#"<g class="acorde-clef-change acorde-courtesy-clef" transform="translate({x} {y}) scale(0.75) translate({nx} {ny})">{glyph}</g>"#,
                x = f(clef_x),
                y = f(bottom_y),
                nx = f(-clef_x),
                ny = f(-bottom_y)
            );
        }
    }
    if ends_system {
        for (si_idx, change) in courtesy_keys.iter().enumerate() {
            let Some((old, new)) = *change else { continue };
            let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
            // A clef that changes at the same barline already applies to it.
            let clef = barline_clefs
                .get(si_idx)
                .and_then(Option::as_ref)
                .unwrap_or(&cursor.row_clefs[si_idx]);
            let key_x = bar_x + 0.3 * space;
            body.push_str(r#"<g class="acorde-courtesy-key">"#);
            let width = write_key_cancellations(body, clef, old, new, key_x, bottom_y, space);
            write_key_signature(body, clef, new, key_x + width, bottom_y, space)?;
            body.push_str("</g>");
        }
    }
    write_grouped_barlines(
        body,
        score,
        staff_refs,
        row_staff_visible,
        staff_line_ranges,
        measure_idx,
        false,
        bar_x,
        space,
    )?;
    // A bar's own left barline (a forward repeat) is drawn over the previous bar's
    // right one inside a system too, not only at its start.
    write_grouped_barlines(
        body,
        score,
        staff_refs,
        row_staff_visible,
        staff_line_ranges,
        measure_idx,
        true,
        cursor.mx,
        space,
    )?;
    Ok(())
}

/// The bar number at the start of every system after the first.
fn render_bar_number(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    body: &mut String,
    col: usize,
    measure_idx: usize,
) {
    let RenderContext {
        score,
        space,
        ref staff_refs,
        ..
    } = *ctx;
    let RowPlan {
        row_idx,
        row_top_y: system_top_y,
        left_margin_u,
        ..
    } = *plan;
    let measure = &score.parts[staff_refs[0].0].staves[staff_refs[0].1].measures[measure_idx];
    // Bar number at the start of every system after the first.
    if col == 0 && row_idx > 0 {
        let label = measure.number.max(1).to_string();
        let measured = measured_print_active();
        let beside = measured && left_margin_u > annotation_text_width_u(&label) + 1.0;
        let number_x = (left_margin_u - if beside { 0.45 } else { 0.0 }) * space;
        let number_y = system_top_y
            - match (measured, beside) {
                (true, false) => 3.5,
                (true, true) => 1.2,
                // Over the clef, which rises about two spaces above the staff.
                (false, _) => 2.2,
            } * space;
        let _ = write!(
            body,
            r#"<text class="acorde-measure-number" data-part="{}" data-staff="{}" data-measure="{}" x="{}" y="{}" text-anchor="{}" font-family="serif" font-style="italic" font-size="{}">{label}</text>"#,
            staff_refs[0].0,
            staff_refs[0].1,
            measure_idx,
            f(number_x),
            f(number_y),
            if beside { "end" } else { "start" },
            f(if measured { 1.5 * space } else { 1.2 * space })
        );
    }
}
