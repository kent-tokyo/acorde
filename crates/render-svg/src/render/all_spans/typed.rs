use super::*;

/// Dashed continuation lines ("cresc. - - -") are typed spanners only: draw them from
/// just after the start note to the end note on its system, below (or above) the notes.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_dashes(
    body: &mut String,
    score: &Score,
    layout: &LayoutResult,
    points: &NotePoints,
    row_tops: &[f32],
    staff_bottoms: &HashMap<(usize, usize, usize), f32>,
    row_edges: &[(f32, f32)],
    space: f32,
) {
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
}

/// Empty groups that let a host find the typed spanners.
pub(super) fn render_span_metadata(body: &mut String, layout: &LayoutResult) {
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
