use super::*;

impl SpanContext<'_> {
    /// A slur broken over systems: one curve per system it touches.
    pub(super) fn slur_across_rows(&self, body: &mut String, placed: &PlacedSpan<'_>, above: bool) {
        let &SpanContext {
            score,
            layout,
            points,
            beam_tip_points,
            row_tops,
            staff_bottoms,
            measure_lefts,
            row_edges,
            space,
            ..
        } = self;
        let &PlacedSpan {
            index: _span_index,
            span: _,
            start,
            end,
            from: (x1, y1, up1, row1),
            to: (x2, y2, up2, row2),
            slur_above: _,
        } = placed;
        let side = if above { -1.0 } else { 1.0 };
        let select = |a: f32, b: f32| if above { a.min(b) } else { a.max(b) };
        for row in row1..=row2 {
            let offset = self.lane_offset(placed, row);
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

            let control = self.slur_control(placed, above, row, (left, right), anchor);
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
    }

    /// The control height that bows one system's piece of a slur over its notes.
    fn slur_control(
        &self,
        placed: &PlacedSpan<'_>,
        above: bool,
        row: usize,
        (left, right): (f32, f32),
        anchor: f32,
    ) -> f32 {
        let &SpanContext {
            score,
            points,
            beam_tip_points,
            space,
            ..
        } = self;
        let &PlacedSpan {
            start,
            end,
            from,
            to,
            ..
        } = placed;
        let (first, last) = (row == from.3, row == to.3);
        let offset = self.lane_offset(placed, row);
        let side = if above { -1.0 } else { 1.0 };
        let select = |a: f32, b: f32| if above { a.min(b) } else { a.max(b) };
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
            if measured_print_active() && ((first && t < margin) || (last && t > 1.0 - margin)) {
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
            let required =
                (desired - (remaining * remaining + t * t) * anchor) / (2.0 * t * remaining);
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
        control
    }

    /// Any other span broken over systems, drawn as one segment per system.
    pub(super) fn span_across_rows(&self, body: &mut String, placed: &PlacedSpan<'_>) {
        let &SpanContext {
            score,
            points,
            beam_tip_points,
            row_tops,
            staff_bottoms,
            row_edges,
            space,
            ..
        } = self;
        let &PlacedSpan {
            index: _span_index,
            span,
            start: _,
            end: _,
            from: (_, y1, up1, row1),
            to: (x2, y2, up2, row2),
            slur_above,
        } = placed;
        let x1 = self.start_x(placed);
        let row2_left = self.continuation_x(placed, row2);
        let start_offset = self.lane_offset(placed, row1);
        let end_offset = self.lane_offset(placed, row2);
        // In measured print an ottava continuing on a later system clears
        // the ink of its staff on each system, as within one system, and
        // moves with that staff (Medtner, op. 35 no. 4, bars 115-116: an
        // "8vb" hung from a low note was drawn through the staff below).
        let labelled_staff = (measured_print_active() && matches!(span, SpanMark::Ottava { .. }))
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
        let end_y2 = anchored(row2, row2_left, x2, y2);
        if let Some(staff) = labelled_staff {
            let _ = write!(body, r#"<g data-print-anchor-staff="{staff}">"#);
        }
        render_span_segment(
            body,
            span,
            x1,
            self.baseline_y(placed, row1, x1, row_edges[row1].1, start_y1) + start_offset,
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
            row2_left,
            self.baseline_y(placed, row2, row2_left, x2, end_y2) + end_offset,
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
            let middle_left = self.continuation_x(placed, middle_row);
            let y = y1 + row_tops[middle_row] - row_tops[row1];
            render_span_segment(
                body,
                span,
                middle_left,
                self.baseline_y(placed, middle_row, middle_left, row_edges[middle_row].1, y),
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
    }
}
