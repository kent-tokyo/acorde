use super::*;

mod across;
mod same_row;
mod typed;

type PointAt = (f32, f32, bool, usize);

/// What drawing every span of the page reads.
struct SpanContext<'a> {
    score: &'a Score,
    layout: &'a LayoutResult,
    points: &'a NotePoints,
    beam_tip_points: &'a NoteTipMap,
    row_tops: &'a [f32],
    staff_bottoms: &'a HashMap<(usize, usize, usize), f32>,
    measure_lefts: &'a HashMap<(usize, usize), f32>,
    row_edges: &'a [(f32, f32)],
    space: f32,
    lane_offsets: HashMap<(usize, usize), f32>,
}

/// One span with the drawn positions of its two ends.
#[derive(Clone, Copy)]
struct PlacedSpan<'a> {
    index: usize,
    span: &'a SpanMark,
    start: &'a acorde_layout::NoteAddr,
    end: &'a acorde_layout::NoteAddr,
    from: PointAt,
    to: PointAt,
    slur_above: Option<bool>,
}

impl SpanContext<'_> {
    fn lane_offset(&self, placed: &PlacedSpan<'_>, row: usize) -> f32 {
        self.lane_offsets
            .get(&(placed.index, row))
            .copied()
            .unwrap_or_default()
    }

    /// Where the span's baseline runs on `row`; `fallback` for spans that keep their ends.
    fn baseline_y(
        &self,
        placed: &PlacedSpan<'_>,
        row: usize,
        left: f32,
        right: f32,
        fallback: f32,
    ) -> f32 {
        let &SpanContext {
            score,
            layout,
            points,
            beam_tip_points,
            staff_bottoms,
            space,
            ..
        } = self;
        let &PlacedSpan {
            index: span_index,
            span,
            start,
            ..
        } = placed;
        let row1 = placed.from.3;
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
        } else if matches!(span, SpanMark::TrillLine { .. }) {
            self.trill_line_y(start, row, (left, right), fallback)
        } else {
            fallback
        }
    }

    /// Middle of a trill's wavy line: level with the "tr" before it, outside the staff and every
    /// note it covers. A lower voice's trill runs under the staff.
    fn trill_line_y(
        &self,
        start: &acorde_layout::NoteAddr,
        row: usize,
        (left, right): (f32, f32),
        fallback: f32,
    ) -> f32 {
        let space = self.space;
        let voices = self
            .score
            .parts
            .get(start.part)
            .and_then(|part| part.staves.get(start.staff))
            .and_then(|staff| staff.measures.get(start.measure))
            .map_or(1, |bar| bar.voices.iter().filter(|v| !v.is_empty()).count());
        let below = voices > 1 && start.voice % 2 == 1;
        let side = if below { 1.0 } else { -1.0 };
        let clear_of_staff = self
            .staff_bottoms
            .get(&(start.part, start.staff, row))
            .map_or(fallback, |bottom| {
                bottom - if below { 0.0 } else { 4.0 * space }
            })
            + side * 1.4 * space;
        self.points
            .iter()
            .filter(|((part, staff, _, voice, _), (x, .., r))| {
                *part == start.part
                    && *staff == start.staff
                    && (!below || *voice == start.voice)
                    && *r == row
                    && *x >= left - 0.5 * space
                    && *x <= right + 0.5 * space
            })
            .map(|(key, &(_, y, stem_up, _))| {
                let edge = if stem_up == below {
                    y + side * 0.5 * space
                } else {
                    let tip = self.beam_tip_points.get(key).copied();
                    tip.unwrap_or(y + side * 3.5 * space)
                };
                edge + side * space
            })
            .fold(clear_of_staff, if below { f32::max } else { f32::min })
    }

    /// Left end of a span that continues on `row`: a trill's wavy line starts over the first note,
    /// not over the clef.
    fn continuation_x(&self, placed: &PlacedSpan<'_>, row: usize) -> f32 {
        let (edge, start) = (self.row_edges[row].0, placed.start);
        if !matches!(placed.span, SpanMark::TrillLine { .. }) {
            return edge;
        }
        self.points
            .iter()
            .filter(|((part, staff, ..), (.., r))| {
                *part == start.part && *staff == start.staff && *r == row
            })
            .map(|(_, (x, ..))| x - 0.7 * self.space)
            .reduce(f32::min)
            .map_or(edge, |x| x.max(edge))
    }

    /// Where the span starts: a trill's wavy line follows its "tr".
    fn start_x(&self, placed: &PlacedSpan<'_>) -> f32 {
        let (x, start) = (placed.from.0, placed.start);
        let after_trill = matches!(placed.span, SpanMark::TrillLine { .. })
            && self
                .score
                .parts
                .get(start.part)
                .and_then(|part| part.staves.get(start.staff))
                .and_then(|staff| staff.measures.get(start.measure))
                .and_then(|measure| measure.voices.get(start.voice))
                .and_then(|voice| voice.get(start.note))
                .is_some_and(|note| {
                    note.visible_articulations()
                        .any(|mark| matches!(mark, acorde_core::Articulation::Trill))
                });
        if after_trill { x + 0.8 * self.space } else { x }
    }
}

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
    let context = SpanContext {
        score,
        layout,
        points,
        beam_tip_points,
        row_tops,
        staff_bottoms,
        measure_lefts,
        row_edges,
        space,
        lane_offsets,
    };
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
        let placed = PlacedSpan {
            index: span_index,
            span,
            start,
            end,
            from: (x1, y1, up1, row1),
            to: (x2, y2, up2, row2),
            slur_above,
        };
        if row1 != row2
            && start.part == end.part
            && row1 < row2
            && let Some(above) = slur_above
        {
            context.slur_across_rows(body, &placed, above);
        } else if row1 != row2 {
            context.span_across_rows(body, &placed);
        } else {
            context.span_on_row(body, &placed, &articulation_obstacles);
        }
        if interactive {
            body.push_str("</g>");
        }
    }
    typed::render_dashes(
        body,
        score,
        layout,
        points,
        row_tops,
        staff_bottoms,
        row_edges,
        space,
    );
    if interactive {
        typed::render_span_metadata(body, layout);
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
