use super::*;

/// Render all resolved spans after note coordinates for every row are known. A span crossing a
/// system is represented by one continuation from its start to the right edge and another from
/// the left edge to its end; this avoids drawing through unrelated systems or silently dropping
/// the notation.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_all_spans(
    body: &mut String,
    score: &Score,
    layout: &LayoutResult,
    points: &NotePoints,
    beam_tip_points: &NoteTipMap,
    row_tops: &[f32],
    staff_bottoms: &HashMap<(usize, usize, usize), f32>,
    measure_lefts: &HashMap<(usize, usize), f32>,
    row_edges: &[(f32, f32)],
    space: f32,
    interactive: bool,
    resolved_annotation_obstacles: &[acorde_layout::GlyphPlacement],
) {
    let mut lane_offsets = spans::resolve_lane_offsets(
        score,
        layout,
        points,
        beam_tip_points,
        staff_bottoms,
        measure_lefts,
        row_edges,
        space,
        resolved_annotation_obstacles,
    );
    // In measured print a slur stays on the notes it joins: the print pass sets
    // dynamics and text outside the final curves, and the slur clears its own
    // notes' articulations itself (below). A lane escape around every mark tore a
    // short slur off its notes and hung it under the dynamics (Mozart, K. 464/ii,
    // violin 2, bar 1: the slur dropped beneath the "f" and the "p").
    if measured_print_active() {
        lane_offsets.retain(|&(span_index, _), _| {
            !matches!(layout.spans.get(span_index), Some(SpanMark::Slur { .. }))
        });
    }
    render_ties(body, score, points, measure_lefts, row_edges, space);
    // Articulation addresses are read once here, not once per slur.
    let articulation_obstacles = articulation_obstacles(resolved_annotation_obstacles);
    for (span_index, span) in layout.spans.iter().enumerate() {
        let (start, end) = span.endpoints();
        PEDAL_LINE_UNSIGNED.set(
            matches!(span, SpanMark::Pedal { .. })
                && score.spanners.iter().any(|spanner| {
                    spanner.kind == acorde_core::NotationSpannerKind::Pedal
                        && spanner.start == *start
                        && spanner.text.as_deref() == Some("")
                }),
        );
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
            hairpin_note_end_x(
                score,
                points,
                measure_lefts,
                end,
                (x1, x2, row2),
                row_edges[row1].1,
                space,
            )
        } else {
            x2
        };
        let span_class = match span {
            SpanMark::Hairpin { .. } => "hairpin",
            SpanMark::Ottava { .. } => "ottava",
            SpanMark::Pedal { .. } => "pedal",
            SpanMark::Slur { .. } => "slur",
            SpanMark::TrillLine { .. } => "trill-line",
            SpanMark::Glissando { .. } => "glissando",
            SpanMark::Harmony { .. } => "harmony",
            _ => "span",
        };
        let slur_above = matches!(span, SpanMark::Slur { .. })
            .then(|| spans::slur_above(score, layout, points, start, end, up1, up2, span_index));
        if interactive {
            let _ = write!(
                body,
                r#"<g class="acorde-span" data-acorde-kind="span" data-acorde-span="{}" data-start-note-addr="{}:{}:{}:{}:{}" data-end-note-addr="{}:{}:{}:{}:{}">"#,
                span_class,
                start.part,
                start.staff,
                start.measure,
                start.voice,
                start.note,
                end.part,
                end.staff,
                end.measure,
                end.voice,
                end.note
            );
        }
        let hairpin_y = |row: usize, left: f32, right: f32, fallback: f32| {
            if matches!(span, SpanMark::Hairpin { .. }) {
                spans::hairpin_baseline(
                    score,
                    layout,
                    span_index,
                    points,
                    beam_tip_points,
                    staff_bottoms,
                    start,
                    row,
                    (left, right),
                    fallback,
                    space,
                )
                .0
            } else if measured_print_active() && spans::is_labelled_span(span) {
                let right = if row == row1 {
                    spans::label_extent_right(span, left, right, space)
                } else {
                    right
                };
                spans::labelled_span_anchor(
                    score,
                    points,
                    beam_tip_points,
                    staff_bottoms,
                    span,
                    row,
                    (left, right),
                    fallback,
                    space,
                )
            } else {
                fallback
            }
        };
        if row1 != row2
            && start.part == end.part
            && row1 < row2
            && let Some(above) = slur_above
        {
            let side = if above { -1.0 } else { 1.0 };
            let select = |a: f32, b: f32| if above { a.min(b) } else { a.max(b) };
            for row in row1..=row2 {
                let offset = lane_offsets
                    .get(&(span_index, row))
                    .copied()
                    .unwrap_or_default();
                let first = row == row1;
                let last = row == row2;
                // A continuation keeps the height it had over its own staff. Moving it by
                // the systems' top difference alone assumes both systems space their
                // staves alike; a condensed system that leaves out other staves does not,
                // and the piece then floated in a gap that grew to clear it on every pass
                // (Nielsen, wind quintet op. 43: a 278 mm system, v109 print holdout).
                let staff_shift = staff_bottoms
                    .get(&(start.part, start.staff, row))
                    .zip(staff_bottoms.get(&(start.part, start.staff, row1)))
                    .map(|(here, there)| here - there);
                let (source_y, source_up, address) = if last {
                    (y2, up2, end)
                } else {
                    (
                        y1 + staff_shift.unwrap_or(row_tops[row] - row_tops[row1]),
                        up1,
                        start,
                    )
                };
                let mut anchor = source_y + offset + side * 0.65 * space;
                if first || last {
                    let key = (
                        address.part,
                        address.staff,
                        address.measure,
                        address.voice,
                        address.note,
                    );
                    if source_up == above
                        && let Some(tip) = beam_tip_points.get(&key)
                    {
                        anchor = select(anchor, tip + offset + side * 0.5 * space);
                    }
                }
                let left = if first {
                    x1 + 0.3 * space
                } else {
                    row_edges[row].0
                };
                // A slur carried over a system break resumes after the new system's
                // clef and key signature, as engravers set it, not across them (a
                // continuation drawn through a tenor clef's "8" in a Schütz motet).
                // The curve keeps its shape from the staff's edge and is cut there,
                // so it never rises higher than before.
                let resume = (!first)
                    .then(|| {
                        layout
                            .rows
                            .get(row)
                            .and_then(|r| r.measure_indices.first())
                            .and_then(|&measure| measure_lefts.get(&(row, measure)))
                            .copied()
                    })
                    .flatten()
                    .filter(|&x| x > left);
                let right = if last {
                    x2 - 0.3 * space
                } else {
                    row_edges[row].1
                };
                if right <= left {
                    continue;
                }
                let baseline_control = anchor + side * 1.8 * space;
                let mut control = baseline_control;
                for (key @ (part, staff, measure, voice, index), (x, y, stem_up, point_row)) in
                    points.in_row(start.part, row)
                {
                    if *part != start.part
                        || *staff < start.staff.min(end.staff)
                        || *staff > start.staff.max(end.staff)
                        || *point_row != row
                    {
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
                    let stem_x = if *stem_up == above && beam_tip_points.contains_key(key) {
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
                    let t = (stem_x - left) / (right - left);
                    if !(t > 0.0 && t < 1.0) {
                        continue;
                    }
                    // The slur's own end notes (and a chord's other notes beside them)
                    // are cleared by its anchor. Within a space of that end, a note a
                    // fraction of a space past the anchor could otherwise demand a
                    // bow of a dozen spaces (Butterworth, "The lads in their
                    // hundreds", bar 7, a continuing slur rose to the voice's lyrics).
                    let margin = space / (right - left);
                    if measured_print_active()
                        && ((first && t < margin) || (last && t > 1.0 - margin))
                    {
                        continue;
                    }
                    let note_limit = y + offset + side * 0.8 * space;
                    let desired = if *stem_up == above {
                        beam_tip_points.get(key).map_or(note_limit, |tip| {
                            select(note_limit, tip + offset + side * 0.6 * space)
                        })
                    } else {
                        note_limit
                    };
                    let remaining = 1.0 - t;
                    let required = (desired - (remaining * remaining + t * t) * anchor)
                        / (2.0 * t * remaining);
                    // Bound near-edge curvature in tightly packed notation as in same-row slurs.
                    control = select(
                        control,
                        if above {
                            // The control may lie above the viewport while the quadratic
                            // itself stays inside it. Leave at least half a space at its apex.
                            required.max((space - anchor).max(baseline_control - 12.0 * space))
                        } else {
                            required.min(baseline_control + 12.0 * space)
                        },
                    );
                }
                if measured_print_active() {
                    write_measured_slur_owner(body, score, points, start, end, row);
                }
                let (start_x, start_y, control_x, control_y) = match resume {
                    // Cut before the apex, the piece keeps its arch; a short slur
                    // cut past it is drawn whole from the resume point instead.
                    Some(x) if x < left + 0.4 * (right - left) => {
                        let t = (x - left) / (right - left);
                        let middle = (left + right) / 2.0;
                        (
                            x,
                            (1.0 - t) * (1.0 - t) * anchor
                                + 2.0 * t * (1.0 - t) * control
                                + t * t * anchor,
                            (1.0 - t) * middle + t * right,
                            (1.0 - t) * control + t * anchor,
                        )
                    }
                    Some(x) if x < right - 0.5 * space => (x, anchor, (x + right) / 2.0, control),
                    _ => (left, anchor, (left + right) / 2.0, control),
                };
                render_slur_ribbon(
                    body, start_x, start_y, control_x, control_y, right, anchor, above, space,
                );
                if measured_print_active() {
                    body.push_str("</g>");
                }
            }
            if interactive {
                body.push_str("</g>");
            }
            continue;
        }
        if row1 != row2 {
            let start_offset = lane_offsets
                .get(&(span_index, row1))
                .copied()
                .unwrap_or_default();
            let end_offset = lane_offsets
                .get(&(span_index, row2))
                .copied()
                .unwrap_or_default();
            // In measured print an ottava continuing on a later system clears
            // the ink of its staff on each system, as within one system, and
            // moves with that staff (Medtner, op. 35 no. 4, bars 115-116: an
            // "8vb" hung from a low note was drawn through the staff below).
            let labelled_staff = (measured_print_active()
                && matches!(span, SpanMark::Ottava { .. }))
            .then(|| spans::labelled_span_staff(score, span))
            .flatten();
            let anchored = |row: usize, left: f32, right: f32, y: f32| {
                if labelled_staff.is_some() {
                    spans::labelled_span_anchor(
                        score,
                        points,
                        beam_tip_points,
                        staff_bottoms,
                        span,
                        row,
                        (left, right),
                        y,
                        space,
                    )
                } else {
                    y
                }
            };
            let start_y1 = anchored(
                row1,
                x1,
                spans::label_extent_right(span, x1, row_edges[row1].1, space),
                y1,
            );
            let end_y2 = anchored(row2, row_edges[row2].0, x2, y2);
            if let Some(staff) = labelled_staff {
                let _ = write!(body, r#"<g data-print-anchor-staff="{staff}">"#);
            }
            render_span_segment(
                body,
                span,
                x1,
                hairpin_y(row1, x1, row_edges[row1].1, start_y1) + start_offset,
                up1,
                slur_above,
                row_edges[row1].1,
                space,
                true,
                (0.0, 1.0 / (row2 - row1 + 1) as f32),
            );
            if labelled_staff.is_some() {
                body.push_str("</g>");
                let _ = write!(
                    body,
                    r#"<g data-print-anchor-staff="{}">"#,
                    labelled_staff.unwrap_or_default()
                );
            }
            render_span_segment(
                body,
                span,
                row_edges[row2].0,
                hairpin_y(row2, row_edges[row2].0, x2, end_y2) + end_offset,
                up2,
                slur_above,
                x2,
                space,
                false,
                ((row2 - row1) as f32 / (row2 - row1 + 1) as f32, 1.0),
            );
            if labelled_staff.is_some() {
                body.push_str("</g>");
            }
            for middle_row in row1.saturating_add(1)..row2 {
                let y = y1 + row_tops[middle_row] - row_tops[row1];
                render_span_segment(
                    body,
                    span,
                    row_edges[middle_row].0,
                    hairpin_y(
                        middle_row,
                        row_edges[middle_row].0,
                        row_edges[middle_row].1,
                        y,
                    ),
                    up1,
                    slur_above,
                    row_edges[middle_row].1,
                    space,
                    false,
                    (
                        (middle_row - row1) as f32 / (row2 - row1 + 1) as f32,
                        (middle_row - row1 + 1) as f32 / (row2 - row1 + 1) as f32,
                    ),
                );
            }
            if interactive {
                body.push_str("</g>");
            }
            continue;
        }
        let offset = lane_offsets
            .get(&(span_index, row1))
            .copied()
            .unwrap_or_default();
        let slur_geometry = slur_above.map(|above| {
            let geometry = |offset: f32| {
                same_row_slur_geometry(
                    score,
                    points,
                    beam_tip_points,
                    (start, end),
                    (x1, y1, up1),
                    (x2, y2, up2),
                    row1,
                    above,
                    offset,
                    space,
                )
            };
            let curve = geometry(offset);
            if measured_print_active() && matches!(span, SpanMark::Slur { .. }) {
                let shift =
                    slur_articulation_shift(&curve, (start, end), &articulation_obstacles, space);
                if shift != 0.0 {
                    return geometry(offset + shift);
                }
            }
            curve
        });
        let measured_slur = measured_print_active() && matches!(span, SpanMark::Slur { .. });
        if measured_slur {
            write_measured_slur_owner(body, score, points, start, end, row1);
        }
        // An ottava above starts over the highest ink it covers on its staff,
        // not a fixed distance from its first note.
        let span_y1 = match span {
            _ if measured_print_active() && spans::is_labelled_span(span) => {
                spans::labelled_span_anchor(
                    score,
                    points,
                    beam_tip_points,
                    staff_bottoms,
                    span,
                    row1,
                    (
                        x1.min(x2),
                        spans::label_extent_right(span, x1.min(x2), x1.max(x2), space),
                    ),
                    (y1 + y2) / 2.0,
                    space,
                )
            }
            SpanMark::Ottava {
                kind: acorde_core::OttavaKind::Va8 | acorde_core::OttavaKind::Ma15,
                ..
            } => {
                let (left, right) = (x1.min(x2), x1.max(x2));
                let top = points
                    .iter()
                    .filter(|((part, staff, ..), (x, _, _, row))| {
                        *part == start.part
                            && *staff == start.staff
                            && *row == row1
                            && *x >= left - 0.5 * space
                            && *x <= right + 0.5 * space
                    })
                    .map(|(_, (_, y, stem_up, _))| {
                        if *stem_up {
                            y - 3.5 * space
                        } else {
                            y - 0.6 * space
                        }
                    })
                    .fold(y1.min(y2), f32::min);
                // The label baseline sits at least 1.2 staff spaces above that
                // ink and 3 above the span's end notes, which keeps it off the
                // staff when those notes lie inside it.
                let baseline = (top - 1.2 * space).min(y1.min(y2) - 3.0 * space);
                baseline + 5.8 * space
            }
            // An ottava below hangs its label under the lowest ink it covers.
            SpanMark::Ottava { .. } => {
                let (left, right) = (x1.min(x2), x1.max(x2));
                let bottom = points
                    .iter()
                    .filter(|((part, staff, ..), (x, _, _, row))| {
                        *part == start.part
                            && *staff == start.staff
                            && *row == row1
                            && *x >= left - 0.5 * space
                            && *x <= right + 0.5 * space
                    })
                    .map(|(_, (_, y, stem_up, _))| {
                        if *stem_up {
                            y + 0.6 * space
                        } else {
                            y + 3.5 * space
                        }
                    })
                    .fold(y1.max(y2), f32::max);
                // The label's cap height is about 1.3 staff spaces; keep its
                // top 1.0 below that ink.
                let baseline = (bottom + 2.3 * space).max(y1.max(y2) + 1.5 * space);
                baseline - 1.5 * space
            }
            _ => y1,
        };
        // Measured print keeps a pedal or ottava with the staff its lane was cleared on.
        let labelled_staff = (measured_print_active() && spans::is_labelled_span(span))
            .then(|| spans::labelled_span_staff(score, span))
            .flatten();
        if let Some(staff) = labelled_staff {
            let _ = write!(body, r#"<g data-print-anchor-staff="{staff}">"#);
        }
        render_same_row_span(
            body,
            span,
            x1,
            hairpin_y(row1, x1, x2, span_y1) + offset,
            up1,
            x2,
            y2 + offset,
            up2,
            space,
            slur_above,
            slur_geometry,
        );
        if labelled_staff.is_some() {
            body.push_str("</g>");
        }
        if measured_slur {
            body.push_str("</g>");
        }
        if interactive {
            body.push_str("</g>");
        }
    }
    // Dashed continuation lines ("cresc. - - -") are typed spanners only: draw them from
    // just after the start note to the end note on its system, below (or above) the notes.
    for span in &layout.typed_spanners {
        if span.kind != acorde_core::NotationSpannerKind::Dashes {
            continue;
        }
        let (Some(&(x1, y1, _, row1)), Some(&(x2, y2, _, row2))) = (
            points.get(&(
                span.start.part,
                span.start.staff,
                span.start.measure,
                span.start.voice,
                span.start.note,
            )),
            points.get(&(
                span.end.part,
                span.end.staff,
                span.end.measure,
                span.end.voice,
                span.end.note,
            )),
        ) else {
            continue;
        };
        let above = span.placement.as_deref() == Some("above");
        // A start note written across to the other staff is drawn there, and the word may
        // stand on either staff; measured print looks for it on the drawn one as well.
        let drawn_staff = measured_print_active()
            .then(|| spans::physical_staff(score, &span.start))
            .flatten()
            .filter(|&staff| staff != span.start.staff);
        for row in row1..=row2 {
            let anchor_y = if row == row1 {
                y1
            } else if row == row2 {
                y2
            } else {
                // Over its own staff, which a condensed system may move (see the slurs).
                y1 + staff_bottoms
                    .get(&(span.start.part, span.start.staff, row))
                    .zip(staff_bottoms.get(&(span.start.part, span.start.staff, row1)))
                    .map_or(row_tops[row] - row_tops[row1], |(here, there)| here - there)
            };
            let y = anchor_y + if above { -3.0 * space } else { 3.0 * space };
            let start_x = if row == row1 {
                x1 + 1.5 * space
            } else {
                row_edges[row].0
            };
            let end_x = if row == row2 {
                x2 + glyphs::NOTEHEAD_RX_U * space
            } else {
                row_edges[row].1
            };
            if end_x - start_x < space {
                continue;
            }
            let _ = write!(
                body,
                r#"<line class="acorde-dashes" data-acorde-span-id="{}" data-part="{}" data-staff="{}"{} data-print-above="{}" data-row="{}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}" stroke-dasharray="{},{}"/>"#,
                escape_xml(&span.id),
                span.start.part,
                span.start.staff,
                drawn_staff.map_or_else(String::new, |staff| format!(
                    r#" data-drawn-staff="{staff}""#
                )),
                above,
                row,
                f(start_x),
                f(y),
                f(end_x),
                f(y),
                f(0.1 * space),
                f(0.5 * space),
                f(0.5 * space)
            );
        }
    }
    if interactive {
        for span in &layout.typed_spanners {
            let kind = match span.kind {
                acorde_core::NotationSpannerKind::Slur => "slur",
                acorde_core::NotationSpannerKind::Glissando => "glissando",
                acorde_core::NotationSpannerKind::TrillLine => "trill-line",
                acorde_core::NotationSpannerKind::Pedal => "pedal",
                acorde_core::NotationSpannerKind::Ottava => "ottava",
                acorde_core::NotationSpannerKind::HairpinCrescendo
                | acorde_core::NotationSpannerKind::HairpinDecrescendo => "hairpin",
                acorde_core::NotationSpannerKind::Dashes => "dashes",
                _ => "spanner",
            };
            let _ = write!(
                body,
                r#"<g class="acorde-span-metadata" data-acorde-kind="span" data-acorde-span-id="{}" data-acorde-span="{}" data-start-note-addr="{}:{}:{}:{}:{}" data-end-note-addr="{}:{}:{}:{}:{}"/>"#,
                escape_xml(&span.id),
                kind,
                span.start.part,
                span.start.staff,
                span.start.measure,
                span.start.voice,
                span.start.note,
                span.end.part,
                span.end.staff,
                span.end.measure,
                span.end.voice,
                span.end.note,
            );
        }
    }
}

/// Allocate deterministic escape lanes for spans sharing a system.  This uses the same
/// class-aware constrained resolver as text and annotation lanes, while keeping each span's
/// endpoint ownership and horizontal geometry unchanged.  A cross-system span receives one
/// independently resolved lane per visible segment.
#[cfg(test)]
pub(super) fn resolve_span_lane_offsets(
    layout: &LayoutResult,
    points: &NotePointMap,
    width: f32,
    left_margin_u: f32,
    right_margin_u: f32,
    space: f32,
    resolved_annotation_obstacles: &[acorde_layout::GlyphPlacement],
) -> HashMap<(usize, usize), f32> {
    let mut keys = Vec::new();
    let mut original_y = Vec::new();
    let obstacle_count = resolved_annotation_obstacles.len();
    let (mut placements, mut classes, mut directions) =
        collision::fixed_obstacles(resolved_annotation_obstacles);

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
        let mut add_segment = |row: usize, left: f32, right: f32, anchor_y: f32, stem_up: bool| {
            let (baseline, above) = span_lane_baseline(span, anchor_y, stem_up, space);
            keys.push((span_index, row));
            original_y.push(baseline);
            placements.push({
                let mut value = acorde_layout::GlyphPlacement::default();
                value.resource_key = format!("span:{span_index}:{row}");
                value.metrics = {
                    let mut value = acorde_layout::GlyphMetrics::default();
                    value.advance_mm = 0.0;
                    value.left_mm = left.min(right);
                    value.top_mm = -0.4 * space;
                    value.width_mm = (right - left).abs().max(0.1 * space);
                    value.height_mm = 0.8 * space;
                    value
                };
                value.x_mm = 0.0;
                value.y_mm = baseline;
                value.priority = 1;
                value
            });
            classes.push(acorde_layout::GlyphCollisionClass::Annotation);
            directions.push(if above {
                acorde_layout::GlyphCollisionDirection::Up
            } else {
                acorde_layout::GlyphCollisionDirection::Down
            });
        };
        if row1 == row2 {
            add_segment(row1, x1, x2, (y1 + y2) / 2.0, up1 || up2);
        } else {
            add_segment(row1, x1, width - right_margin_u * space, y1, up1);
            add_segment(row2, left_margin_u * space, x2, y2, up2);
        }
    }
    if keys.is_empty() {
        return HashMap::new();
    }
    if acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .is_err()
    {
        return HashMap::new();
    }
    keys.into_iter()
        .zip(original_y)
        .zip(placements.into_iter().skip(obstacle_count))
        .map(|((key, original_y), placement)| (key, placement.y_mm - original_y))
        .collect()
}

#[cfg(test)]
pub(super) fn span_lane_baseline(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn write_hairpin_wedge(
    body: &mut String,
    x1: f32,
    x2: f32,
    y: f32,
    halves: (f32, f32),
    space: f32,
    continuation: bool,
    ownership: (&acorde_layout::NoteAddr, &acorde_layout::NoteAddr),
) {
    let (left_half, right_half) = halves;
    let continuation_attr = if continuation {
        r#" data-continuation="true""#
    } else {
        ""
    };
    let owner_attr = if measured_print_active() {
        let (a, b) = ownership;
        format!(
            " data-start-note-addr=\"{}:{}:{}:{}:{}\" data-end-note-addr=\"{}:{}:{}:{}:{}\"",
            a.part,
            a.staff,
            a.measure,
            a.voice,
            a.note,
            b.part,
            b.staff,
            b.measure,
            b.voice,
            b.note
        )
    } else {
        String::new()
    };
    let _ = write!(
        body,
        r#"<path class="acorde-hairpin"{}{owner_attr} d="M {},{} L {},{} M {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
        continuation_attr,
        f(x1),
        f(y - left_half),
        f(x2),
        f(y - right_half),
        f(x1),
        f(y + left_half),
        f(x2),
        f(y + right_half),
        f(0.08 * space)
    );
}

/// A drawn slur as a quadratic: start, control and end points, and whether it bows upward.
pub(crate) type SlurCurve = ((f32, f32), (f32, f32), (f32, f32), bool);

pub(super) fn write_measured_slur_owner(
    body: &mut String,
    score: &Score,
    points: &NotePoints,
    start: &acorde_layout::NoteAddr,
    end: &acorde_layout::NoteAddr,
    row: usize,
) {
    let (first_staff, last_staff) = slur_physical_staves(score, points, start, end, row);
    let _ = write!(
        body,
        "<g data-print-slur=\"true\" data-row=\"{row}\" data-part=\"{}\" data-staff=\"{first_staff}\" data-end-staff=\"{last_staff}\" data-start-note-addr=\"{}:{}:{}:{}:{}\" data-end-note-addr=\"{}:{}:{}:{}:{}\">",
        start.part,
        start.part,
        start.staff,
        start.measure,
        start.voice,
        start.note,
        end.part,
        end.staff,
        end.measure,
        end.voice,
        end.note
    );
}
