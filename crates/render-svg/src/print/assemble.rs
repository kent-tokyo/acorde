use super::*;
use acorde_layout::PageLayout;

/// The fitted notation of all pages, drawn once on one canvas.
pub(super) struct PrintBody {
    pub(super) body: String,
    pub(super) staff_offsets: Vec<(usize, f32, f32)>,
    pub(super) row_tops_px: Vec<f32>,
    pub(super) space_px: f32,
}

/// Cut the canvas into one SVG document per page.
pub(super) fn assemble_pages(
    score: &Score,
    layout: &PrintLayoutResult,
    offsets: Vec<f32>,
    print: &PrintBody,
    measured_geometry: Option<&[render::MeasuredRowGeometry]>,
    measured_label_width_mm: Option<f32>,
    system_insets_mm: Option<&[f32]>,
) -> Result<Vec<String>, PrintRenderError> {
    let body = print.body.as_str();
    // A fragment owned by a system row goes to that row's page; any other fragment
    // goes to each page its vertical extent reaches. Both are read once per fragment.
    let fragment_row = |fragment: &str| {
        fragment
            .split('>')
            .next()
            .and_then(|tag| tag.split_once(" data-row=\""))
            .and_then(|(_, tail)| tail.split('"').next())
            .and_then(|v| v.parse::<usize>().ok())
    };
    let fragments = top_level_fragments(body)
        .map(|fragments| {
            fragments
                .into_iter()
                .map(|fragment| {
                    let owned_row = fragment_row(fragment);
                    let extent = if owned_row.is_none() {
                        fragment_y_extent(fragment)
                    } else {
                        None
                    };
                    (fragment, owned_row, extent)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec![(body, fragment_row(body), None)]);
    let mut pages = Vec::with_capacity(layout.pages.len());
    for (page, offset) in layout.pages.iter().zip(offsets) {
        check_page_margins(page)?;
        let mut svg = String::new();
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.3}mm\" height=\"{:.3}mm\" viewBox=\"0 0 {:.3} {:.3}\" role=\"img\"><title>{}</title>",
            page.width_mm,
            page.height_mm,
            page.width_mm * PX_PER_MM,
            page.height_mm * PX_PER_MM,
            escape_xml(&page.publication.title)
        );
        let _ = write!(
            svg,
            "<g class=\"acorde-print-notation acorde-score\" transform=\"translate({:.3} {:.3})\">",
            page.content_left_mm * PX_PER_MM,
            -offset * PX_PER_MM
        );
        // Each page carries only the notation that reaches it, not every other page's
        // content hidden outside its viewBox.
        let (page_top, page_bottom) = (offset * PX_PER_MM, (offset + page.height_mm) * PX_PER_MM);
        for (fragment, owned_row, extent) in &fragments {
            if owned_row.map_or_else(
                || extent.is_none_or(|(top, bottom)| bottom >= page_top && top <= page_bottom),
                |row| page.systems.iter().any(|system| system.system_index == row),
            ) {
                svg.push_str(fragment);
            }
        }
        svg.push_str("</g>");
        let label_rows = label_rows(score, page, measured_geometry, &print.staff_offsets);
        write_publication(
            &mut svg,
            page,
            PX_PER_MM,
            offset * PX_PER_MM,
            &print.row_tops_px,
            print.space_px,
            &label_rows,
            measured_label_width_mm,
            system_insets_mm,
        );
        svg.push_str("</svg>");
        pages.push(svg);
    }
    Ok(pages)
}

/// Titles and part labels need room the layout must have left for them.
fn check_page_margins(page: &PageLayout) -> Result<(), PrintRenderError> {
    let has_movement_title = !page.publication.movement_title.trim().is_empty()
        && page.publication.movement_title != page.publication.title;
    if page.page_index == 0
        && !page.publication.is_title_page
        && (!page.publication.title.is_empty() || has_movement_title)
        && page.systems.first().is_some_and(|system| {
            let extra_title = page.publication.title.lines().count().saturating_sub(1) as f32 * 6.0;
            let extra_subtitle = if has_movement_title {
                page.publication
                    .movement_title
                    .lines()
                    .count()
                    .saturating_sub(1) as f32
                    * 5.0
            } else {
                0.0
            };
            system.top_mm
                < (if has_movement_title { 16.0 } else { 10.0 }) + extra_title + extra_subtitle
        })
    {
        return Err(PrintRenderError::UnsupportedResource {
            page_index: 0,
            kind: "title margin",
        });
    }
    if !page.publication.part_labels.is_empty() && page.content_left_mm < 8.0 {
        return Err(PrintRenderError::UnsupportedResource {
            page_index: page.page_index,
            kind: "part-label margin",
        });
    }
    Ok(())
}

/// The staff offsets of each system that carries part labels.
fn label_rows(
    score: &Score,
    page: &PageLayout,
    measured_geometry: Option<&[render::MeasuredRowGeometry]>,
    staff_offsets: &[(usize, f32, f32)],
) -> Vec<LabelRow> {
    // Part labels stand at the page's first system, or at every system of a
    // condensed score, beside the staves that system keeps.
    let labelled = if render::condense_labels_every_system() {
        page.systems.len()
    } else {
        1
    };
    page.systems
        .iter()
        .take(labelled)
        .map(|system| {
            let offsets = measured_geometry
                .as_ref()
                .and_then(|rows| rows.get(system.system_index))
                .map_or_else(
                    || staff_offsets.to_vec(),
                    |row| {
                        render::print_staff_offsets(score, &row.gaps_u, &row.hidden)
                            .into_iter()
                            .enumerate()
                            .filter(|(index, _)| !row.hidden.get(*index).copied().unwrap_or(false))
                            .map(|(_, offset)| offset)
                            .collect()
                    },
                );
            (system.system_index, offsets)
        })
        .collect()
}
