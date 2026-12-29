use super::*;

impl BarAnnotations<'_> {
    pub(super) fn draw(
        &self,
        body: &mut String,
        annotation: SemanticAnnotation<'_>,
        placement: &GlyphPlacement,
    ) {
        let &BarAnnotations {
            part,
            staff,
            measure_idx,
            space,
            lyric_font_size_u,
            chord_size_u,
            ..
        } = self;
        match annotation {
            SemanticAnnotation::Text {
                class,
                text,
                x,
                italic,
            } => {
                if crate::render::measured_print_active() {
                    let address = placement
                        .resource_key
                        .split_once(':')
                        .map_or("", |(_, address)| address);
                    let _ = write!(body, "<g data-print-note-addr=\"{address}\">");
                }
                // Dynamics are drawn as engraved letter shapes when every letter has one.
                let drawn = (class == "acorde-dynamic")
                    .then(|| crate::glyphs::dynamic_mark(class, &text, x, placement.y_mm, space))
                    .flatten();
                match drawn {
                    Some(svg) => body.push_str(&svg),
                    None => write_annotation_text_sized(
                        body,
                        class,
                        &text,
                        x,
                        placement.y_mm,
                        space,
                        italic,
                        if class.starts_with("acorde-lyric") {
                            lyric_font_size_u
                        } else if class == "acorde-chord-symbol" {
                            chord_size_u
                        } else {
                            crate::render::annotation_font_size_u()
                        },
                    ),
                }
                if crate::render::measured_print_active() {
                    body.push_str("</g>");
                }
            }
            SemanticAnnotation::Fingering { label, x, size_u } => {
                let print = crate::render::measured_print_active();
                if print {
                    let address = placement
                        .resource_key
                        .split(':')
                        .skip(1)
                        .take(5)
                        .collect::<Vec<_>>()
                        .join(":");
                    let _ = write!(
                        body,
                        "<g data-part=\"{part}\" data-staff=\"{staff}\" data-measure=\"{measure_idx}\" data-note-addr=\"{address}\">"
                    );
                }
                let y = placement.y_mm;
                write_annotation_text_sized(
                    body,
                    "acorde-fingering",
                    &label.number.to_string(),
                    x,
                    y,
                    space,
                    false,
                    size_u,
                );
                if label.circled {
                    let size = size_u * space;
                    let (radius, centre) =
                        (STRING_RING_EM * size, y - STRING_RING_CENTRE_EM * size);
                    let _ = write!(
                        body,
                        "<g class=\"acorde-string-number\" data-print-left=\"{}\" data-print-right=\"{}\" data-print-top=\"{}\" data-print-bottom=\"{}\"><circle cx=\"{x:.4}\" cy=\"{centre:.4}\" r=\"{radius:.4}\" fill=\"none\" stroke=\"black\" stroke-width=\"{:.4}\"/></g>",
                        x - radius,
                        x + radius,
                        centre - radius,
                        centre + radius,
                        0.06 * size
                    );
                }
                if print {
                    body.push_str("</g>");
                }
            }
            SemanticAnnotation::Articulation {
                articulation,
                x,
                direction,
            } => {
                if crate::render::measured_print_active() {
                    let radius = if articulation_at_notehead(articulation) {
                        0.5
                    } else {
                        1.2
                    } * space;
                    let address = placement
                        .resource_key
                        .split(':')
                        .skip(1)
                        .take(5)
                        .collect::<Vec<_>>()
                        .join(":");
                    let _ = write!(
                        body,
                        "<g data-print-articulation=\"true\" data-print-note-addr=\"{address}\" data-part=\"{part}\" data-staff=\"{staff}\" data-measure=\"{measure_idx}\" data-print-left=\"{}\" data-print-right=\"{}\" data-print-top=\"{}\" data-print-bottom=\"{}\">",
                        x - radius,
                        x + radius,
                        placement.y_mm - radius,
                        placement.y_mm + radius
                    );
                }
                render_articulation(body, articulation, x, placement.y_mm, direction, space);
                if crate::render::measured_print_active() {
                    body.push_str("</g>");
                }
            }
        }
    }
}
