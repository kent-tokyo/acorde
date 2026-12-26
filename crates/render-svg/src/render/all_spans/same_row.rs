use super::*;

impl SpanContext<'_> {
    /// A span whose two ends are on one system.
    pub(super) fn span_on_row(
        &self,
        body: &mut String,
        placed: &PlacedSpan<'_>,
        articulation_obstacles: &[ArticulationObstacle<'_>],
    ) {
        let &SpanContext {
            score,
            points,
            beam_tip_points,
            space,
            ..
        } = self;
        let &PlacedSpan {
            index: _span_index,
            span,
            start,
            end,
            from: (_, y1, up1, row1),
            to: (x2, y2, up2, _row2),
            slur_above,
        } = placed;
        let x1 = self.start_x(placed);
        let offset = self.lane_offset(placed, row1);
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
                    slur_articulation_shift(&curve, (start, end), articulation_obstacles, space);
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
        let span_y1 = self.span_start_y(placed);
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
            self.baseline_y(placed, row1, x1, x2, span_y1) + offset,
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
    }

    /// Height the span starts at: clear of the ink for labelled spans, else its first note's.
    fn span_start_y(&self, placed: &PlacedSpan<'_>) -> f32 {
        let &SpanContext {
            score,
            points,
            beam_tip_points,
            staff_bottoms,
            space,
            ..
        } = self;
        let &PlacedSpan {
            span,
            start,
            from: (x1, y1, _, row1),
            to: (x2, y2, ..),
            ..
        } = placed;
        match span {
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
        }
    }
}
