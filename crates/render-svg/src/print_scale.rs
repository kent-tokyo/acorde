//! Reduced-size engraving: engrave on a proportionally larger sheet, then shrink it to the paper.

use acorde_layout::{PaperSize, PrintConfig};

use crate::measured_print::MeasuredPrintOutput;

/// Smallest content scale: below this the 1.8 mm staff space is no longer readable.
pub(crate) const MIN_SCALE: f32 = 0.25;

/// The configuration of a sheet `1 / scale` times as large, engraved at full size.
pub(crate) fn enlarged_sheet(config: &PrintConfig) -> PrintConfig {
    let mut sheet = config.clone();
    let k = 1.0 / config.scale;
    let (width_mm, height_mm) = config.paper_size.dimensions_mm();
    sheet.paper_size = PaperSize::Custom {
        width_mm: width_mm * k,
        height_mm: height_mm * k,
    };
    for length in [
        &mut sheet.margin_top_mm,
        &mut sheet.margin_right_mm,
        &mut sheet.margin_bottom_mm,
        &mut sheet.margin_left_mm,
        &mut sheet.bleed_top_mm,
        &mut sheet.bleed_right_mm,
        &mut sheet.bleed_bottom_mm,
        &mut sheet.bleed_left_mm,
        &mut sheet.safe_top_mm,
        &mut sheet.safe_right_mm,
        &mut sheet.safe_bottom_mm,
        &mut sheet.safe_left_mm,
        &mut sheet.publication.line_height_mm,
    ] {
        *length *= k;
    }
    for image in &mut sheet.publication.image_resources {
        image.x_mm *= k;
        image.y_mm *= k;
        image.width_mm *= k;
        image.height_mm *= k;
    }
    for frame in &mut sheet.publication.frames {
        frame.x_mm *= k;
        frame.y_mm *= k;
        frame.width_mm *= k;
        frame.height_mm *= k;
        frame.stroke_width_mm *= k;
    }
    for spacer in &mut sheet.publication.spacers {
        spacer.height_mm *= k;
    }
    sheet.scale = 1.0;
    sheet
}

/// Bring the enlarged sheet's physical geometry back to the real paper.
pub(crate) fn shrink_to_paper(output: &mut MeasuredPrintOutput, scale: f32) {
    for page in &mut output.layout.pages {
        for length in [
            &mut page.width_mm,
            &mut page.height_mm,
            &mut page.content_left_mm,
            &mut page.content_width_mm,
            &mut page.content_height_mm,
            &mut page.bleed_top_mm,
            &mut page.bleed_right_mm,
            &mut page.bleed_bottom_mm,
            &mut page.bleed_left_mm,
        ] {
            *length *= scale;
        }
        for system in &mut page.systems {
            system.top_mm *= scale;
            system.height_mm *= scale;
        }
        let publication = &mut page.publication;
        for block in &mut publication.text_blocks {
            block.x_mm *= scale;
            block.y_mm *= scale;
            block.width_mm *= scale;
            block.height_mm *= scale;
        }
        for image in &mut publication.image_resources {
            image.x_mm *= scale;
            image.y_mm *= scale;
            image.width_mm *= scale;
            image.height_mm *= scale;
        }
        for frame in &mut publication.frames {
            frame.x_mm *= scale;
            frame.y_mm *= scale;
            frame.width_mm *= scale;
            frame.height_mm *= scale;
            frame.stroke_width_mm *= scale;
        }
        for spacer in &mut publication.spacers {
            spacer.height_mm *= scale;
        }
    }
    for (svg, page) in output.pages.iter_mut().zip(&output.layout.pages) {
        set_physical_size(svg, page.width_mm, page.height_mm);
    }
    output.staff_space_mm *= scale;
    output.first_system_inset_mm *= scale;
    for inset in &mut output.system_insets_mm {
        *inset *= scale;
    }
    for spacing in &mut output.measurements.measures {
        spacing.minimum_mm *= scale;
        spacing.preferred_mm *= scale;
    }
    for header in &mut output.measurements.headers_mm {
        *header *= scale;
    }
    output.measurements.system_height_mm *= scale;
}

/// Rewrite the root `width`/`height`; the `viewBox` keeps the drawing's own units.
fn set_physical_size(svg: &mut String, width_mm: f32, height_mm: f32) {
    let root_end = svg.find('>').unwrap_or(0);
    for (name, value) in [(" width=\"", width_mm), (" height=\"", height_mm)] {
        let Some(start) = svg[..root_end].find(name).map(|at| at + name.len()) else {
            continue;
        };
        if let Some(length) = svg[start..].find('"') {
            svg.replace_range(start..start + length, &format!("{value:.3}mm"));
        }
    }
}
