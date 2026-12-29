use super::*;

impl TextContext<'_> {
    /// Write entry `text_index` where it was placed.
    pub(super) fn draw(
        &self,
        body: &mut String,
        text_index: usize,
        placement: &acorde_layout::GlyphPlacement,
        used_figured_groups: &mut [Vec<usize>],
    ) {
        let &TextContext {
            measure,
            part,
            staff,
            measure_idx,
            space,
            text_scale,
            interactive,
            tempo_owner,
            ..
        } = self;
        let styled = &self.entries[text_index];
        let text_scale = text_scale * self.emphasis(styled);
        let text_x = placement.x_mm;
        let y = placement.y_mm;
        let class = measure_text_class(styled.style);
        let italic = matches!(
            styled.style,
            acorde_core::TextStyle::Expression | acorde_core::TextStyle::Technique
        );
        let attributes = if interactive {
            format!(
                " data-acorde-kind=\"measure-text\" data-part=\"{part}\" data-staff=\"{staff}\" data-measure=\"{measure_idx}\" data-text-index=\"{text_index}\""
            )
        } else {
            String::new()
        };
        // Rehearsal marks and tempo words are bold, as MuseScore sets them.
        let bold = styled.style == TextStyle::RehearsalMark || tempo_owner == Some(text_index);
        let style = match (italic, bold) {
            (true, _) => " font-style=\"italic\"",
            (_, true) => " font-weight=\"bold\"",
            _ => "",
        };
        let mark = text_metronome_mark(measure, styled, tempo_owner == Some(text_index));
        let sign = is_navigation_sign(&styled.text) || is_accordion_sign(&styled.text);
        let displayed = if sign {
            ""
        } else {
            mark.and_then(|m| m.written.as_ref())
                .map_or(styled.text.as_str(), |w| w.before.as_str())
        };
        // MusicXML rehearsal marks default to a square; an explicit "none"
        // suppresses it. Keep the absent value absent in the score model.
        let shape = styled
            .enclosure
            .as_deref()
            .or_else(|| (styled.style == TextStyle::RehearsalMark).then_some("square"));
        let enclosure = if let Some(shape @ ("rectangle" | "square")) = shape {
            if !measured_print_active() {
                let size = 0.78 * space * text_scale;
                let mut width = print_text_advance(displayed, size) + 0.4 * size;
                let mut height = 1.3 * size;
                let mut left = text_x - 0.2 * size;
                let mut top = y - size;
                if shape == "square" {
                    let side = width.max(height);
                    left -= (side - width) / 2.0;
                    top -= (side - height) / 2.0;
                    width = side;
                    height = side;
                }
                let _ = write!(
                    body,
                    r#"<rect class="acorde-text-enclosure" x="{}" y="{}" width="{}" height="{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(left),
                    f(top),
                    f(width),
                    f(height),
                    f(0.04 * size)
                );
            }
            format!(" data-acorde-enclosure=\"{shape}\"")
        } else {
            String::new()
        };
        let _ = write!(
            body,
            r#"<text class="{class}" x="{x}" y="{y}" text-anchor="start" font-family="serif" font-size="{size}"{style}{attributes}{enclosure}>{text}</text>"#,
            class = class,
            x = f(text_x),
            y = f(y),
            size = f(0.78 * space * text_scale),
            style = style,
            attributes = attributes,
            text = escape_xml(displayed),
        );
        if sign {
            if is_accordion_sign(&styled.text) {
                render_accordion_sign(body, &styled.text, text_x, y, 0.78 * space * text_scale);
            } else {
                render_navigation_sign(body, &styled.text, text_x, y, 0.78 * space * text_scale);
            }
        }
        if let Some(mark) = mark {
            let size = 0.78 * space * text_scale;
            let text_width = print_text_advance(displayed, size);
            let mark_x = text_x
                + text_width
                + if displayed.is_empty() {
                    0.0
                } else {
                    0.4 * size
                };
            render_metronome_mark(body, measure, mark, mark_x, y, size);
        }
        if styled.style == TextStyle::FiguredBass {
            self.draw_figured_extender(body, styled, (text_x, y), used_figured_groups);
        }
    }

    /// The extension line of a figured-bass figure that is held.
    fn draw_figured_extender(
        &self,
        body: &mut String,
        styled: &StyledText,
        (text_x, y): (f32, f32),
        used_figured_groups: &mut [Vec<usize>],
    ) {
        let &TextContext {
            measure,
            part,
            staff,
            measure_idx,
            measure_beats,
            x,
            width,
            space,
            text_scale,
            note_points,
            ..
        } = self;
        // Each figure of a group is its own entry; find the unused figure it shows.
        let matching_figure = (styled.style == TextStyle::FiguredBass)
            .then(|| {
                measure
                    .figured_bass_groups
                    .iter()
                    .enumerate()
                    .filter(|(_, group)| {
                        (group.position_beats - styled.position_beats.unwrap_or(0.0)).abs() < 1e-7
                    })
                    .find_map(|(group_index, group)| {
                        group
                            .figures
                            .iter()
                            .enumerate()
                            .find_map(|(figure_index, figure)| {
                                (!used_figured_groups[group_index].contains(&figure_index)
                                    && figured_bass_figures_display_text(std::slice::from_ref(
                                        figure,
                                    ))
                                    .as_deref()
                                        == Some(styled.text.as_str()))
                                .then_some((group_index, figure_index))
                            })
                    })
            })
            .flatten()
            .map(|(group_index, figure_index)| {
                used_figured_groups[group_index].push(figure_index);
                let group = &measure.figured_bass_groups[group_index];
                (group, &group.figures[figure_index])
            });
        let matching_figured_group = matching_figure.map(|(group, _)| group);
        let figured_extends = matching_figure.map_or_else(
            || {
                measure.figured_bass_groups.is_empty()
                    && measure.figured_bass.iter().any(|figure| {
                        figure.extender
                            && figured_bass_figures_display_text(std::slice::from_ref(figure))
                                .as_deref()
                                == Some(styled.text.as_str())
                    })
            },
            |(_, figure)| figure.extender,
        );
        if figured_extends {
            let line_start = text_x
                + styled.text.chars().count() as f32 * 0.42 * space * text_scale
                + 0.25 * space;
            let line_end = matching_figured_group
                .and_then(|group| {
                    group
                        .duration_beats
                        .map(|duration| group.position_beats + duration)
                })
                .and_then(|beat| {
                    measure_text_beat_x(
                        measure,
                        part,
                        staff,
                        measure_idx,
                        beat,
                        note_points,
                        (measure_beats > 0.0).then_some((measure_beats, x + width - space)),
                    )
                })
                .unwrap_or(x + width - MEASURE_PAD_U * space)
                .max(line_start);
            let _ = write!(
                body,
                r#"<line class="acorde-figured-bass-extender" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(line_start),
                f(y - 0.18 * space * text_scale),
                f(line_end),
                f(y - 0.18 * space * text_scale),
                f(0.06 * space)
            );
        }
    }

    /// The bar's metronome mark when it has no tempo words to carry it.
    pub(super) fn draw_bar_metronome(
        &self,
        body: &mut String,
        placed: &[acorde_layout::GlyphPlacement],
    ) {
        let &TextContext {
            measure,
            content_x0,
            bottom_y,
            space,
            text_scale,
            ..
        } = self;
        if measure.tempo_text.is_none()
            && let Some(mark) = &measure.metronome_mark
        {
            let scale = if measured_print_active() {
                1.0
            } else {
                super::place::SCREEN_MARK_SCALE
            };
            let size = 0.78 * space * text_scale * scale;
            let mut y = bottom_y - 8.0 * space;
            let before = mark.written.as_ref().map_or("", |w| w.before.as_str());
            if !measured_print_active() {
                // Over a rehearsal mark or fingering standing at the same beat; the page
                // pass clears printed text by its real ink.
                let right = content_x0
                    + print_text_advance(before, size)
                    + 0.4 * size
                    + metronome_mark_width(mark, metronome_range_end(measure, mark), size);
                let mut ink: Vec<_> = placed
                    .iter()
                    .map(|p| (p, p.y_mm + p.metrics.top_mm))
                    .filter(|(p, _)| {
                        let left = p.x_mm + p.metrics.left_mm;
                        left < right && left + p.metrics.width_mm > content_x0
                    })
                    .collect();
                ink.sort_by(|a, b| b.1.total_cmp(&a.1));
                for (p, top) in ink {
                    if top < y + 0.3 * size && top + p.metrics.height_mm > y - 1.12 * size {
                        y = top - 0.6 * size;
                    }
                }
            }
            let _ = write!(
                body,
                r#"<text class="acorde-measure-text" x="{}" y="{}" font-family="serif" font-size="{}">{}</text>"#,
                f(content_x0),
                f(y),
                f(size),
                escape_xml(before)
            );
            let mark_x = content_x0
                + print_text_advance(before, size)
                + if before.is_empty() { 0.0 } else { 0.4 * size };
            render_metronome_mark(body, measure, mark, mark_x, y, size);
        }
    }
}
