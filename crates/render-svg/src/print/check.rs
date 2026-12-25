use super::*;
use acorde_layout::PageLayout;

/// Where every page and system of the layout falls on the continuous canvas.
pub(super) struct Sheets {
    pub(super) offsets: Vec<f32>,
    pub(super) offset_mm: f32,
    pub(super) row_tops_mm: Vec<f32>,
    pub(super) min_system_height_mm: f32,
    pub(super) rows: Vec<RowLayout>,
}

/// Check that every page can be drawn and collect its systems.
pub(super) fn collect_sheets(
    layout: &PrintLayoutResult,
    glyphs: &SvgGlyphSource,
) -> Result<Sheets, PrintRenderError> {
    let first = &layout.pages[0];
    let mut offsets = Vec::with_capacity(layout.pages.len());
    let mut offset_mm = 0.0_f32;
    let mut row_tops_mm = Vec::new();
    let mut min_system_height_mm = f32::INFINITY;
    let mut rows = Vec::new();
    for page in &layout.pages {
        check_page(page, first, glyphs)?;
        offsets.push(offset_mm);
        for system in &page.systems {
            min_system_height_mm = min_system_height_mm.min(system.height_mm);
            row_tops_mm.push(offset_mm + system.top_mm);
            rows.push(RowLayout {
                measure_indices: system.measure_indices.clone(),
            });
        }
        offset_mm += page.height_mm;
    }
    if !offset_mm.is_finite() || offset_mm * PX_PER_MM > 1_000_000.0 {
        return Err(PrintRenderError::TooManyPages {
            count: layout.pages.len(),
        });
    }
    Ok(Sheets {
        offsets,
        offset_mm,
        row_tops_mm,
        min_system_height_mm,
        rows,
    })
}

/// Reject a page whose content this renderer cannot draw.
fn check_page(
    page: &PageLayout,
    first: &PageLayout,
    glyphs: &SvgGlyphSource,
) -> Result<(), PrintRenderError> {
    if (page.content_width_mm - first.content_width_mm).abs() > 0.001
        || (page.content_left_mm - first.content_left_mm).abs() > 0.001
    {
        return Err(PrintRenderError::InconsistentPageWidth {
            page_index: page.page_index,
        });
    }
    let resolved = match &page.glyph_resources {
        GlyphResourcePolicy::BuiltInVector => true,
        GlyphResourcePolicy::HostProvided(id) => {
            glyphs.smufl_family().is_some() && *id == glyphs.resource_id()
        }
        _ => false,
    };
    if !resolved {
        return Err(PrintRenderError::UnsupportedResource {
            page_index: page.page_index,
            kind: "glyph resource",
        });
    }
    if !matches!(page.color_policy, PrintColorPolicy::Monochrome) {
        return Err(PrintRenderError::UnsupportedResource {
            page_index: page.page_index,
            kind: "color preservation",
        });
    }
    if !matches!(page.crop_mark_policy, CropMarkPolicy::None) {
        return Err(PrintRenderError::UnsupportedResource {
            page_index: page.page_index,
            kind: "crop marks",
        });
    }
    if !page.publication.image_resources.is_empty() {
        return Err(PrintRenderError::UnsupportedResource {
            page_index: page.page_index,
            kind: "image resource",
        });
    }
    if !page.publication.frames.is_empty() {
        return Err(PrintRenderError::UnsupportedResource {
            page_index: page.page_index,
            kind: "publication frame",
        });
    }
    if !page.publication.score_texts.is_empty() {
        return Err(PrintRenderError::UnsupportedResource {
            page_index: page.page_index,
            kind: "unpositioned score text",
        });
    }
    if page
        .publication
        .text_blocks
        .iter()
        .any(|block| block.text.chars().any(|c| !is_valid_xml_char(c)))
        || page
            .publication
            .title
            .chars()
            .any(|c| !is_valid_xml_char(c))
        || page
            .publication
            .movement_title
            .chars()
            .any(|c| !is_valid_xml_char(c))
        || page
            .publication
            .composer
            .chars()
            .any(|c| !is_valid_xml_char(c))
        || page
            .publication
            .lyricist
            .chars()
            .any(|c| !is_valid_xml_char(c))
        || page
            .publication
            .dedication
            .chars()
            .any(|c| !is_valid_xml_char(c))
        || page.publication.part_labels.iter().any(|label| {
            label
                .name
                .chars()
                .chain(label.short_name.chars())
                .any(|c| !is_valid_xml_char(c))
        })
    {
        return Err(PrintRenderError::InvalidPublicationText {
            page_index: page.page_index,
        });
    }
    Ok(())
}
