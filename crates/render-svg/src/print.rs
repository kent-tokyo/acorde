//! Physical page SVGs from a validated print layout. The notation pass keeps the exact
//! system breaks in `PrintLayoutResult`; page placement never asks the renderer to reflow.

use std::cell::OnceCell;
use std::fmt::{self, Write as _};

use acorde_core::Score;
use acorde_layout::{
    CropMarkPolicy, GlyphResourcePolicy, LayoutConfig, LayoutResult, PrintColorPolicy,
    PrintLayoutError, PrintLayoutResult, PublicationTextAlignment, PublicationTextRole, RowLayout,
    compute_layout, notation_density_units,
};

use crate::render::{self, PrintRowPlacement};
use crate::{RenderError, SvgGlyphSource, SvgRenderConfig, SvgRenderOptions, is_valid_xml_char};

const PX_PER_MM: f32 = 4.0;
const PRINT_STAFF_GAP: f32 = 6.0;
const GRAND_STAFF_PRINT_GAP: f32 = 9.0;
const MULTIVERSE_PRINT_STAFF_GAP: f32 = 9.0;
const PREFERRED_STAFF_SPACE_MM: f32 = 1.8;
const MIN_STAFF_SPACE_MM: f32 = 1.1;
const MAX_PRINT_PAGES: usize = 256;

/// A print-page request that cannot be represented faithfully by the built-in SVG renderer.
#[derive(Debug)]
#[non_exhaustive]
pub enum PrintRenderError {
    Layout(PrintLayoutError),
    Render(RenderError),
    EmptyPages,
    TooManyPages {
        count: usize,
    },
    InconsistentPageWidth {
        page_index: usize,
    },
    InvalidSystemMeasures,
    SystemTooShort {
        height_mm: f32,
        minimum_mm: f32,
    },
    UnsupportedResource {
        page_index: usize,
        kind: &'static str,
    },
    InvalidPublicationText {
        page_index: usize,
    },
    InternalSvg,
}

impl fmt::Display for PrintRenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Layout(error) => write!(f, "invalid print layout: {error}"),
            Self::Render(error) => write!(f, "score rendering failed: {error}"),
            Self::EmptyPages => write!(f, "print layout contains no pages"),
            Self::TooManyPages { count } => write!(
                f,
                "print layout has {count} pages; maximum is {MAX_PRINT_PAGES}"
            ),
            Self::InconsistentPageWidth { page_index } => write!(
                f,
                "page {page_index} has a different notation width or left edge"
            ),
            Self::InvalidSystemMeasures => write!(
                f,
                "print systems do not cover the score's visual measures in order"
            ),
            Self::SystemTooShort {
                height_mm,
                minimum_mm,
            } => write!(
                f,
                "print system height {height_mm:.2} mm cannot fit legible notation; minimum is {minimum_mm:.2} mm"
            ),
            Self::UnsupportedResource { page_index, kind } => {
                write!(f, "page {page_index} requires unsupported {kind}")
            }
            Self::InvalidPublicationText { page_index } => {
                write!(f, "page {page_index} contains invalid XML publication text")
            }
            Self::InternalSvg => write!(f, "renderer returned an unexpected SVG document"),
        }
    }
}

impl std::error::Error for PrintRenderError {}

impl From<PrintLayoutError> for PrintRenderError {
    fn from(value: PrintLayoutError) -> Self {
        Self::Layout(value)
    }
}

impl From<RenderError> for PrintRenderError {
    fn from(value: RenderError) -> Self {
        Self::Render(value)
    }
}

/// Render one SVG per physical page using the exact system breaks and positions in `layout`.
///
/// The SVGs are self-contained and use millimetre dimensions. Built-in notation glyphs are
/// vector paths. Text still needs a font supplied by the viewer or PDF backend. Host glyphs,
/// images, frames, color preservation, and crop marks fail explicitly until those resources have
/// a reproducible print implementation.
pub fn render_print_page_svgs(
    score: &Score,
    layout: &PrintLayoutResult,
) -> Result<Vec<String>, PrintRenderError> {
    render_print_page_svgs_with_glyphs(score, layout, &SvgGlyphSource::Vector)
}

/// [`render_print_page_svgs`] with a selected glyph source. With
/// [`SvgGlyphSource::Smufl`], pages may declare `GlyphResourcePolicy::HostProvided` with exactly
/// the source's resource id (`smufl:<family>`); any other host resource is still rejected.
pub fn render_print_page_svgs_with_glyphs(
    score: &Score,
    layout: &PrintLayoutResult,
    glyphs: &SvgGlyphSource,
) -> Result<Vec<String>, PrintRenderError> {
    render_print_page_svgs_with_geometry(
        score,
        layout,
        glyphs,
        None,
        None,
        None,
        &PrintScoreCache::default(),
    )
}

/// What page rendering derives from the score alone, so that a caller rendering the same
/// score again and again (measured print's reflow) derives it once. A cache serves one
/// score under one set of measured-print settings.
#[derive(Default)]
pub(crate) struct PrintScoreCache {
    logical: OnceCell<LayoutResult>,
    #[cfg(feature = "font-metrics")]
    widths: OnceCell<(Vec<acorde_layout::MeasuredSpacing>, Vec<f32>)>,
}

pub(crate) fn render_print_page_svgs_with_geometry(
    score: &Score,
    layout: &PrintLayoutResult,
    glyphs: &SvgGlyphSource,
    supplied_geometry: Option<&[render::MeasuredRowGeometry]>,
    measured_label_width_mm: Option<f32>,
    system_insets_mm: Option<&[f32]>,
    cache: &PrintScoreCache,
) -> Result<Vec<String>, PrintRenderError> {
    layout.validate()?;
    let grand_staff_has_below_text = score.parts.len() == 1
        && score.parts[0].staves.len() == 2
        && score.parts[0].staves[0].measures.iter().any(|measure| {
            measure.texts.iter().any(|text| {
                text.placement
                    .as_deref()
                    .is_some_and(|placement| placement.eq_ignore_ascii_case("below"))
            })
        });
    let staff_gap = if grand_staff_has_below_text {
        GRAND_STAFF_PRINT_GAP
    } else {
        PRINT_STAFF_GAP
    };
    if layout.pages.is_empty() {
        return Err(PrintRenderError::EmptyPages);
    }
    if layout.pages.len() > MAX_PRINT_PAGES {
        return Err(PrintRenderError::TooManyPages {
            count: layout.pages.len(),
        });
    }
    let first = &layout.pages[0];
    let mut offsets = Vec::with_capacity(layout.pages.len());
    let mut offset_mm = 0.0_f32;
    let mut row_tops_mm = Vec::new();
    let mut min_system_height_mm = f32::INFINITY;
    let mut rows = Vec::new();
    for page in &layout.pages {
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
    let logical = cache
        .logical
        .get_or_init(|| compute_layout(score, &LayoutConfig::default()));
    let mut score_layout = logical.clone();
    let mut physical_indices = score_layout.vis_slots.clone();
    physical_indices.dedup();
    if rows
        .iter()
        .flat_map(|row| row.measure_indices.iter())
        .copied()
        .collect::<Vec<_>>()
        != physical_indices
    {
        return Err(PrintRenderError::InvalidSystemMeasures);
    }
    score_layout.rows = rows;
    let measured_geometry = if let Some(geometry) = supplied_geometry {
        if geometry.len() != score_layout.rows.len() {
            return Err(PrintRenderError::InvalidSystemMeasures);
        }
        Some(geometry.to_vec())
    } else if render::measured_print_active() {
        let source = render::RowGeometrySource::new(score);
        Some(
            score_layout
                .rows
                .iter()
                .map(|row| source.geometry(row))
                .collect::<Result<Vec<_>, _>>()?,
        )
    } else {
        None
    };
    let staff_gap = render::required_hairpin_staff_gap(score, &score_layout, staff_gap);
    let mut staff_gaps = render::required_lyric_staff_gaps(score, staff_gap);
    for (gap, staff) in staff_gaps
        .iter_mut()
        .zip(score.parts.iter().flat_map(|part| &part.staves))
    {
        if staff
            .measures
            .iter()
            .flat_map(|measure| &measure.voices)
            .flatten()
            .any(|note| !note.additional_lyrics.is_empty())
        {
            *gap = gap.max(MULTIVERSE_PRINT_STAFF_GAP);
        }
    }
    let mut pass = 0;
    let (body, staff_offsets, row_tops_px, space_px) = loop {
        let (top_u, system_u, bottom_u) =
            render::print_row_metrics(score, &score_layout, &staff_gaps)?;
        let required_u = top_u + system_u + bottom_u;
        let minimum_mm = required_u
            * if render::measured_print_active() {
                PREFERRED_STAFF_SPACE_MM
            } else {
                MIN_STAFF_SPACE_MM
            };
        if measured_geometry.is_none() && min_system_height_mm < minimum_mm {
            return Err(PrintRenderError::SystemTooShort {
                height_mm: min_system_height_mm,
                minimum_mm,
            });
        }
        if let Some(geometry) = &measured_geometry {
            for (system, row) in layout.pages.iter().flat_map(|p| &p.systems).zip(geometry) {
                let minimum_mm =
                    (row.top_u + row.system_u + row.bottom_u) * PREFERRED_STAFF_SPACE_MM;
                if system.height_mm + 0.001 < minimum_mm {
                    return Err(PrintRenderError::SystemTooShort {
                        height_mm: system.height_mm,
                        minimum_mm,
                    });
                }
            }
        }
        let space_mm = if measured_geometry.is_some() {
            PREFERRED_STAFF_SPACE_MM
        } else {
            (min_system_height_mm / required_u).min(PREFERRED_STAFF_SPACE_MM)
        };
        let space_px = space_mm * PX_PER_MM;
        // Measured print hangs the shared system margins (brace, overhang) into the
        // page margin so the staff lines span exactly the content width.
        let (side_left_u, side_right_u) = if measured_geometry.is_some() {
            render::measured_side_margins_u(score, &score_layout)?
        } else {
            (0.0, 0.0)
        };
        let options = SvgRenderOptions {
            width: first.content_width_mm * PX_PER_MM + (side_left_u + side_right_u) * space_px,
            staff_size: space_px,
            measures_per_system: score_layout
                .rows
                .iter()
                .map(|row| row.measure_indices.len())
                .max()
                .unwrap_or(1)
                .max(1),
            interactive: false,
        };
        let staff_offsets = render::print_staff_offsets(score, &staff_gaps, &[]);
        let config = SvgRenderConfig::new(options)
            .with_staff_gap(staff_gap)
            .with_staff_gaps(staff_gaps.clone())
            .with_measure_text_scale(3.0)
            .with_glyph_source(glyphs.clone());
        let row_tops_px = row_tops_mm
            .iter()
            .enumerate()
            .map(|(index, top)| {
                top * PX_PER_MM
                    + measured_geometry
                        .as_ref()
                        .map_or(top_u, |rows| rows[index].top_u)
                        * space_px
            })
            .collect::<Vec<_>>();
        let mut row_width_factors = print_row_width_factors(
            score,
            logical,
            cache,
            &score_layout.rows,
            first.content_width_mm,
            space_mm,
        )?;
        let mut row_left_offsets_px = vec![-side_left_u * space_px; score_layout.rows.len()];
        if let Some(insets) = system_insets_mm {
            if insets.len() != score_layout.rows.len() {
                return Err(RenderError::InvalidOptions {
                    reason: "system inset count must match the number of systems".into(),
                }
                .into());
            }
            for ((factor, offset), inset) in row_width_factors
                .iter_mut()
                .zip(&mut row_left_offsets_px)
                .zip(insets)
            {
                *factor = factor.min((first.content_width_mm - inset) / first.content_width_mm);
                *offset = inset * PX_PER_MM - side_left_u * space_px;
            }
        }
        let row_staff_gaps = measured_geometry
            .as_ref()
            .map(|rows| rows.iter().map(|r| r.gaps_u.clone()).collect::<Vec<_>>());
        let row_lyric_baselines = measured_geometry.as_ref().map(|rows| {
            rows.iter()
                .map(|r| r.lyric_baselines_u.clone())
                .collect::<Vec<_>>()
        });
        let placement = PrintRowPlacement {
            row_tops_px: &row_tops_px,
            row_width_factors: &row_width_factors,
            row_left_offsets_px: &row_left_offsets_px,
            canvas_height_px: offset_mm * PX_PER_MM,
            row_staff_gaps_u: row_staff_gaps.as_deref(),
            row_lyric_baselines_u: row_lyric_baselines.as_deref(),
        };
        let mut needed = staff_gaps.clone();
        let body = render::build_print_svg_body(
            score,
            &score_layout,
            &config,
            Some(&placement),
            if measured_geometry.is_none() {
                Some(&mut needed)
            } else {
                None
            },
        )?;
        if needed
            .iter()
            .zip(&staff_gaps)
            .all(|(need, gap)| need - gap <= 0.01)
        {
            break (body, staff_offsets, row_tops_px, space_px);
        }
        if pass >= 3 {
            return Err(RenderError::InvalidOptions {
                reason: "resolved lyrics do not fit between adjacent staves".into(),
            }
            .into());
        }
        staff_gaps = needed;
        pass += 1;
    };
    let body = body.as_str();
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
        let has_movement_title = !page.publication.movement_title.trim().is_empty()
            && page.publication.movement_title != page.publication.title;
        if page.page_index == 0
            && !page.publication.is_title_page
            && (!page.publication.title.is_empty() || has_movement_title)
            && page.systems.first().is_some_and(|system| {
                let extra_title =
                    page.publication.title.lines().count().saturating_sub(1) as f32 * 6.0;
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
        // Part labels stand at the page's first system, or at every system of a
        // condensed score, beside the staves that system keeps.
        let labelled = if render::condense_labels_every_system() {
            page.systems.len()
        } else {
            1
        };
        let label_rows: Vec<LabelRow> = page
            .systems
            .iter()
            .take(labelled)
            .map(|system| {
                let offsets = measured_geometry
                    .as_ref()
                    .and_then(|rows| rows.get(system.system_index))
                    .map_or_else(
                        || staff_offsets.clone(),
                        |row| {
                            render::print_staff_offsets(score, &row.gaps_u, &row.hidden)
                                .into_iter()
                                .enumerate()
                                .filter(|(index, _)| {
                                    !row.hidden.get(*index).copied().unwrap_or(false)
                                })
                                .map(|(_, offset)| offset)
                                .collect()
                        },
                    );
                (system.system_index, offsets)
            })
            .collect();
        write_publication(
            &mut svg,
            page,
            PX_PER_MM,
            offset * PX_PER_MM,
            &row_tops_px,
            space_px,
            &label_rows,
            measured_label_width_mm,
            system_insets_mm,
        );
        svg.push_str("</svg>");
        pages.push(svg);
    }
    Ok(pages)
}

/// Leave a short final line ragged according to its notation demand. A single-line
/// score is also a final line: stretching a short pickup across A4 greatly changes
/// note and slur proportions. Earlier full rows remain justified, and a final row
/// with the same number of columns as those rows keeps their full width.
#[cfg_attr(not(feature = "font-metrics"), allow(unused_variables))]
fn print_row_width_factors(
    score: &Score,
    logical: &LayoutResult,
    cache: &PrintScoreCache,
    rows: &[RowLayout],
    content_width_mm: f32,
    space_mm: f32,
) -> Result<Vec<f32>, RenderError> {
    #[cfg(feature = "font-metrics")]
    if render::measured_print_active() {
        // Measured print always draws at its preferred staff space.
        if cache.widths.get().is_none() {
            let widths = render::measured_print_widths(score, logical, space_mm)?;
            let _ = cache.widths.set(widths);
        }
        let Some((measures, headers)) = cache.widths.get() else {
            return Ok(vec![1.0; rows.len()]);
        };
        let mut factors = vec![1.0; rows.len()];
        if let Some(last) = rows.last()
            && let Some(&first) = last.measure_indices.first()
            && let Some(factor) = factors.last_mut()
        {
            let natural = headers[first]
                + last
                    .measure_indices
                    .iter()
                    .map(|&m| measures[m].preferred_mm)
                    .sum::<f32>();
            *factor = (natural / content_width_mm).min(1.0);
        }
        return Ok(factors);
    }
    let full_row_columns = rows
        .iter()
        .map(|row| row.measure_indices.len())
        .max()
        .unwrap_or(1);
    let row_demand = |row: &RowLayout| {
        row.measure_indices
            .iter()
            .map(|&measure| notation_density_units(score, measure))
            .sum::<usize>() as f32
    };
    let prior_demand = rows
        .iter()
        .take(rows.len().saturating_sub(1))
        .map(row_demand)
        .fold(0.0_f32, f32::max);
    let available_spaces = content_width_mm / space_mm;
    Ok(rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if index + 1 != rows.len()
                || (rows.len() > 1 && row.measure_indices.len() == full_row_columns)
            {
                return 1.0;
            }
            let demand = row_demand(row);
            // Six spaces cover the opening clef and closing barline. Two spaces
            // per notation-demand unit provide clearance at Acorde's smaller
            // print staff size without making an isolated bar page-wide.
            let natural = (6.0 + 2.0 * demand) / available_spaces;
            let relative = if prior_demand > 0.0 {
                demand / prior_demand
            } else {
                0.0
            };
            natural.max(relative).clamp(0.08, 1.0)
        })
        .collect())
}

/// A labelled system's index and the `(part, offset, height)` of the staves it shows.
type LabelRow = (usize, Vec<(usize, f32, f32)>);

#[allow(clippy::too_many_arguments)]
fn write_publication(
    svg: &mut String,
    page: &acorde_layout::PageLayout,
    scale: f32,
    offset_px: f32,
    row_tops_px: &[f32],
    space_px: f32,
    label_rows: &[LabelRow],
    measured_label_width_mm: Option<f32>,
    system_insets_mm: Option<&[f32]>,
) {
    if page.page_index == 0
        && !page.publication.is_title_page
        && let Some(system) = page.systems.first()
    {
        let has_movement_title = !page.publication.movement_title.trim().is_empty()
            && page.publication.movement_title != page.publication.title;
        let title_extra_mm = page.publication.title.lines().count().saturating_sub(1) as f32 * 6.0;
        let subtitle_extra_mm = if has_movement_title {
            page.publication
                .movement_title
                .lines()
                .count()
                .saturating_sub(1) as f32
                * 5.0
        } else {
            0.0
        };
        // Keep the title inside the top print margin. The former 7.5 mm
        // baseline on a default A4 page placed most of its capitals only
        // 2.5 mm from the paper edge in the pinned Verovio comparison.
        let has_credit =
            !page.publication.composer.is_empty() || !page.publication.lyricist.is_empty();
        let second_line = has_movement_title || (!page.publication.title.is_empty() && has_credit);
        #[allow(unused_mut)] // Mutated by the optional measured-font path below.
        let mut title_y = (system.top_mm
            - if second_line { 6.5 } else { 5.0 }
            - title_extra_mm
            - subtitle_extra_mm)
            * scale;
        #[allow(unused_mut)]
        let mut credit_y = (system.top_mm - if second_line { 0.5 } else { 5.0 }) * scale;
        #[allow(unused_mut)]
        let mut movement_y = credit_y - subtitle_extra_mm * scale;
        #[allow(unused_mut)]
        let mut title_size = 5.5_f32;
        #[cfg(feature = "font-metrics")]
        if render::measured_print_active()
            && let Some(widest) = page
                .publication
                .title
                .lines()
                .map(|line| crate::font_metrics::print_text_width(line, title_size))
                .collect::<Option<Vec<_>>>()
                .map(|widths| widths.into_iter().fold(0.0_f32, f32::max))
            && widest > page.content_width_mm
        {
            // A long collection title (for example a whole anthology name as the
            // work title) shrinks to the content width instead of running off
            // the paper.
            title_size = (title_size * page.content_width_mm / widest).max(3.0);
        }
        #[allow(unused_mut)]
        let mut movement_size = 4.0_f32;
        #[cfg(feature = "font-metrics")]
        if render::measured_print_active()
            && has_movement_title
            && let Some(widest) = page
                .publication
                .movement_title
                .lines()
                .map(|line| crate::font_metrics::print_text_width(line, movement_size))
                .collect::<Option<Vec<_>>>()
                .map(|widths| widths.into_iter().fold(0.0_f32, f32::max))
            && widest > page.content_width_mm
        {
            // A movement title written as a sentence (Couperin's "Le Parnasse"
            // describes each scene) shrinks to the content width instead of
            // reaching the paper's edges.
            movement_size = (movement_size * page.content_width_mm / widest).max(3.0);
        }
        #[cfg(feature = "font-metrics")]
        if render::measured_print_active() {
            let center_text = if has_movement_title {
                &page.publication.movement_title
            } else {
                &page.publication.title
            };
            let center_size = if has_movement_title {
                movement_size
            } else {
                title_size
            };
            // The composer stands at the right margin and the lyricist at the left one; the
            // wider of the two decides whether the centered line clears them.
            let credit_width = [&page.publication.composer, &page.publication.lyricist]
                .into_iter()
                .flat_map(|text| text.lines())
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(|line| crate::font_metrics::print_text_width(line, 4.0))
                .try_fold(None::<f32>, |widest, width| {
                    width.map(|width| Some(widest.map_or(width, |widest| widest.max(width))))
                })
                .flatten();
            if let (Some(center_width), Some(credit_width)) = (
                center_text
                    .lines()
                    .map(|line| crate::font_metrics::print_text_width(line, center_size))
                    .collect::<Option<Vec<_>>>()
                    .map(|widths| widths.into_iter().fold(0.0_f32, f32::max)),
                credit_width,
            ) && page.width_mm / 2.0 + center_width / 2.0 + 2.0
                > page.content_left_mm + page.content_width_mm - credit_width
            {
                credit_y = (system.top_mm - 0.5) * scale;
                if has_movement_title {
                    movement_y = (system.top_mm - 5.5 - subtitle_extra_mm) * scale;
                    title_y = (system.top_mm - 11.5 - subtitle_extra_mm - title_extra_mm) * scale;
                }
            }
        }
        // A dedication stands above the title, small and italic, in the lane the layout
        // reserved for it.
        let dedication_lines = page
            .publication
            .dedication
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        for (line_index, line) in dedication_lines.iter().enumerate() {
            let y =
                title_y - (dedication_lines.len() - line_index) as f32 * 4.5 * scale - 1.5 * scale;
            let _ = write!(
                svg,
                "<text class=\"acorde-print-dedication\" x=\"{:.3}\" y=\"{y:.3}\" text-anchor=\"middle\" font-family=\"serif\" font-style=\"italic\" font-size=\"{:.3}\">{}</text>",
                page.width_mm * scale / 2.0,
                3.0 * scale,
                escape_xml(line)
            );
        }
        if !page.publication.title.is_empty() {
            for (line_index, line) in page.publication.title.lines().enumerate() {
                let y = title_y + line_index as f32 * 6.0 * scale;
                let _ = write!(
                    svg,
                    "<text class=\"acorde-print-title\" x=\"{:.3}\" y=\"{y:.3}\" text-anchor=\"middle\" font-family=\"serif\" font-weight=\"bold\" font-size=\"{:.3}\">{}</text>",
                    page.width_mm * scale / 2.0,
                    title_size * scale,
                    escape_xml(line)
                );
            }
        }
        if has_movement_title {
            for (line_index, line) in page.publication.movement_title.lines().enumerate() {
                let y = movement_y + line_index as f32 * 5.0 * scale;
                let _ = write!(
                    svg,
                    "<text class=\"acorde-print-movement-title\" x=\"{:.3}\" y=\"{y:.3}\" text-anchor=\"middle\" font-family=\"serif\" font-size=\"{:.3}\">{}</text>",
                    page.width_mm * scale / 2.0,
                    movement_size * scale,
                    escape_xml(line)
                );
            }
        }
        // A composer credit written over several lines ("Frédéric François Chopin",
        // "(1810 - 1849)") stacks upward like the lyricist's, its last line on the baseline.
        let composer_lines = page
            .publication
            .composer
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        for (line_index, line) in composer_lines.iter().enumerate() {
            let y = credit_y - (composer_lines.len() - 1 - line_index) as f32 * 4.5 * scale;
            let _ = write!(
                svg,
                "<text class=\"acorde-print-composer\" x=\"{:.3}\" y=\"{y:.3}\" text-anchor=\"end\" font-family=\"serif\" font-size=\"{:.3}\">{}</text>",
                (page.content_left_mm + page.content_width_mm) * scale,
                4.0 * scale,
                escape_xml(line)
            );
        }
        // A lyricist credit written over several lines stacks upward so its last line keeps
        // the composer's baseline.
        #[allow(unused_mut)]
        let mut lyricist_lines = page
            .publication
            .lyricist
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        #[allow(unused_mut)]
        let mut lyricist_size = 4.0_f32;
        #[cfg(feature = "font-metrics")]
        if render::measured_print_active() {
            (lyricist_lines, lyricist_size) = fit_lyricist_credit(
                lyricist_lines,
                &page.publication.composer,
                page.content_width_mm,
            );
        }
        for (line_index, line) in lyricist_lines.iter().enumerate() {
            let y = credit_y
                - (lyricist_lines.len() - 1 - line_index) as f32 * 4.5 * lyricist_size / 4.0
                    * scale;
            let _ = write!(
                svg,
                "<text class=\"acorde-print-lyricist\" x=\"{:.3}\" y=\"{y:.3}\" text-anchor=\"start\" font-family=\"serif\" font-size=\"{:.3}\">{}</text>",
                page.content_left_mm * scale,
                lyricist_size * scale,
                escape_xml(line)
            );
        }
    }
    for (system_index, staff_offsets) in label_rows {
        let system_index = *system_index;
        let Some(&row_top) = row_tops_px.get(system_index) else {
            continue;
        };
        for label in &page.publication.part_labels {
            let Some((_, first_top, _)) = staff_offsets
                .iter()
                .find(|(part, _, _)| *part == label.part_index)
            else {
                continue;
            };
            let Some((_, last_top, last_height)) = staff_offsets
                .iter()
                .rfind(|(part, _, _)| *part == label.part_index)
            else {
                continue;
            };
            let first_inset = system_insets_mm
                .and_then(|insets| insets.get(system_index))
                .copied()
                .unwrap_or(0.0);
            let text = if system_index > 0 && label.short_name_hidden {
                ""
            } else if system_index > 0 && !label.short_name.is_empty() {
                &label.short_name
            } else if system_index > 0
                && render::measured_print_active()
                && !render::condense_labels_every_system()
            {
                // As in published scores, later systems carry only an authored
                // abbreviation; without one the full name stays on the first system.
                ""
            } else if label.name_hidden {
                ""
            } else {
                &label.name
            };
            if text.is_empty() {
                continue;
            }
            let part_middle = (*first_top + *last_top + *last_height) / 2.0;
            let available_mm = measured_label_width_mm
                .map(|width| (width + first_inset - PART_LABEL_GAP_MM).max(0.0))
                .unwrap_or(page.content_left_mm - PART_LABEL_GAP_MM - PART_LABEL_PAPER_MM);
            let measured_lines =
                render::measured_print_active().then(|| measured_label_lines(text, available_mm));
            let lines = measured_lines.as_ref().map_or_else(
                || part_label_lines(text),
                |lines| lines.iter().map(String::as_str).collect(),
            );
            if lines.is_empty() {
                continue;
            }
            let longest = lines
                .iter()
                .map(|line| line.chars().count())
                .max()
                .unwrap_or(1);
            // Glyphs average up to 0.6 em; keep 3 mm of paper outside the label.
            let size_mm = ((page.content_left_mm - PART_LABEL_GAP_MM - PART_LABEL_PAPER_MM)
                / (0.6 * longest.max(1) as f32))
                .min(3.0);
            let size_mm = if measured_lines.is_some() {
                (available_mm
                    / lines
                        .iter()
                        .map(|line| measured_label_width(line))
                        .fold(0.01_f32, f32::max))
                .min(3.0)
            } else {
                size_mm
            };
            let available_width_px = available_mm * scale;
            let leading = size_mm * 1.15;
            let first_baseline = part_middle * space_px + size_mm * scale * 0.25
                - (lines.len() - 1) as f32 * leading * scale / 2.0;
            for (index, line) in lines.iter().enumerate() {
                // Non-ASCII glyphs can be much wider than the Latin average used for
                // font sizing. Constrain those runs so they cannot cross the paper edge.
                let width_limit = if measured_lines.is_none()
                    && !line.is_ascii()
                    && size_mm * line.chars().count() as f32 * scale > available_width_px
                {
                    format!(" textLength=\"{available_width_px:.3}\" lengthAdjust=\"spacing\"")
                } else {
                    String::new()
                };
                let _ = write!(
                    svg,
                    "<text class=\"acorde-print-part-label\" x=\"{:.3}\" y=\"{:.3}\" text-anchor=\"end\" font-family=\"serif\" font-size=\"{:.3}\"{width_limit}>{}</text>",
                    (page.content_left_mm
                        + first_inset
                        + measured_label_width_mm.unwrap_or(0.0).min(0.0)
                        - PART_LABEL_GAP_MM)
                        * scale,
                    row_top - offset_px + first_baseline + index as f32 * leading * scale,
                    size_mm * scale,
                    escape_xml(line)
                );
            }
        }
    }
    for block in &page.publication.text_blocks {
        let (x, anchor) = match block.alignment {
            PublicationTextAlignment::Left => (block.x_mm, "start"),
            PublicationTextAlignment::Center => (block.x_mm + block.width_mm / 2.0, "middle"),
            PublicationTextAlignment::Right => (block.x_mm + block.width_mm, "end"),
            _ => (block.x_mm, "start"),
        };
        let weight = if matches!(block.role, PublicationTextRole::Title) {
            "bold"
        } else {
            "normal"
        };
        let size = block.height_mm * 0.75 * scale;
        for (line_index, line) in block.text.lines().enumerate() {
            let _ = write!(
                svg,
                "<text class=\"acorde-publication\" x=\"{:.3}\" y=\"{:.3}\" text-anchor=\"{anchor}\" font-family=\"serif\" font-weight=\"{weight}\" font-size=\"{size:.3}\">{}</text>",
                x * scale,
                (block.y_mm + block.height_mm * (0.8 + line_index as f32)) * scale,
                escape_xml(line)
            );
        }
    }
    if let Some(number) = page.page_number
        && !page
            .publication
            .text_blocks
            .iter()
            .any(|block| block.text == number.to_string())
    {
        let _ = write!(
            svg,
            "<text class=\"acorde-page-number\" x=\"{:.3}\" y=\"{:.3}\" text-anchor=\"middle\" font-family=\"serif\" font-size=\"{:.3}\">{number}</text>",
            page.width_mm * scale / 2.0,
            (page.height_mm - 6.0) * scale,
            3.0 * scale
        );
    }
}

pub(crate) const PART_LABEL_GAP_MM: f32 = 1.5;
const PART_LABEL_PAPER_MM: f32 = 3.0;

/// Lines of a part label: its own line breaks, else a long two-word name split at the space
/// nearest its middle so it can keep a readable size in the left margin.
fn part_label_lines(text: &str) -> Vec<&str> {
    let lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    if lines.len() != 1 || lines[0].chars().count() <= 8 {
        return lines;
    }
    let line = lines[0];
    let middle = line.len() / 2;
    line.match_indices(' ')
        .map(|(index, _)| index)
        .min_by_key(|index| index.abs_diff(middle))
        .map_or(lines, |index| {
            vec![line[..index].trim_end(), line[index + 1..].trim_start()]
        })
}

fn measured_label_width(text: &str) -> f32 {
    #[cfg(feature = "font-metrics")]
    {
        let words = text.split_whitespace().collect::<Vec<_>>();
        let space = crate::font_metrics::print_text_width(" ", 1.0).unwrap_or(0.3);
        words
            .iter()
            .map(|word| {
                crate::font_metrics::print_text_width(word, 1.0)
                    .unwrap_or(word.chars().count() as f32 * 0.6)
            })
            .sum::<f32>()
            + space * words.len().saturating_sub(1) as f32
    }
    #[cfg(not(feature = "font-metrics"))]
    {
        text.chars().count() as f32 * 0.6
    }
}

fn measured_label_lines(text: &str, available_mm: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && measured_label_width(&candidate) * 2.7 > available_mm {
                lines.push(std::mem::take(&mut line));
                line.push_str(word);
            } else {
                line = candidate;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// Split rendered SVG markup into its top-level elements. `None` for unbalanced markup.
fn top_level_fragments(body: &str) -> Option<Vec<&str>> {
    let mut fragments = Vec::new();
    let (mut depth, mut start, mut cursor) = (0usize, 0usize, 0usize);
    while let Some(relative) = body[cursor..].find('<') {
        let open = cursor + relative;
        let close = open + body[open..].find('>')?;
        let tag = &body[open + 1..close];
        if tag.starts_with('/') {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                fragments.push(&body[start..=close]);
            }
        } else if tag.ends_with('/') {
            if depth == 0 {
                fragments.push(&body[open..=close]);
            }
        } else {
            if depth == 0 {
                start = open;
            }
            depth += 1;
        }
        cursor = close + 1;
    }
    (depth == 0).then_some(fragments)
}

/// Vertical extent of one element in the stacked-page coordinate space. Print bodies use
/// absolute coordinates (`M`/`L`/`C`/`Q` path pairs, polygon points, positioned shapes);
/// their only transforms rotate a glyph about its own point. Text is padded by its size.
fn fragment_y_extent(fragment: &str) -> Option<(f32, f32)> {
    let mut extent: Option<(f32, f32)> = None;
    let mut add = |top: f32, bottom: f32| {
        if top.is_finite() && bottom.is_finite() {
            extent = Some(extent.map_or((top, bottom), |(t, b)| (t.min(top), b.max(bottom))));
        }
    };
    for tag in fragment.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or_default();
        if tag.starts_with('/') {
            continue;
        }
        // Each value is the text after the first ` name="` in the tag, up to the next
        // quote, read for every name in one pass over the tag.
        let values = tag_attribute_values(tag);
        let attribute = |name: ExtentAttribute| values[name as usize];
        let number =
            |name: ExtentAttribute| attribute(name).and_then(|value| value.parse::<f32>().ok());
        let pad = number(ExtentAttribute::FontSize).unwrap_or(0.0);
        for name in [ExtentAttribute::Y, ExtentAttribute::Y1, ExtentAttribute::Y2] {
            if let Some(y) = number(name) {
                add(y - pad, y + pad);
            }
        }
        if let (Some(y), Some(height)) =
            (number(ExtentAttribute::Y), number(ExtentAttribute::Height))
        {
            add(y, y + height);
        }
        if let Some(cy) = number(ExtentAttribute::Cy) {
            let radius = number(ExtentAttribute::Ry)
                .or_else(|| number(ExtentAttribute::R))
                .unwrap_or(0.0);
            add(cy - radius, cy + radius);
        }
        // Absolute path commands: `A` carries seven values with y last, the others x,y pairs.
        for name in [ExtentAttribute::D, ExtentAttribute::Points] {
            let (mut arity, mut y_slot, mut slot) = (2, 1, 0);
            for token in attribute(name)
                .into_iter()
                .flat_map(|value| value.split(|c: char| c == ',' || c.is_whitespace()))
                .filter(|token| !token.is_empty())
            {
                if let Ok(value) = token.parse::<f32>() {
                    if slot == y_slot {
                        add(value, value);
                    }
                    slot = (slot + 1) % arity;
                } else {
                    (arity, y_slot, slot) = if token == "A" { (7, 6, 0) } else { (2, 1, 0) };
                }
            }
        }
    }
    extent
}

/// Attributes [`fragment_y_extent`] reads, in the order of [`EXTENT_ATTRIBUTE_NAMES`].
#[derive(Clone, Copy)]
enum ExtentAttribute {
    FontSize,
    Y,
    Y1,
    Y2,
    Height,
    Cy,
    Ry,
    R,
    D,
    Points,
}

const EXTENT_ATTRIBUTE_NAMES: [&str; 10] = [
    "font-size",
    "y",
    "y1",
    "y2",
    "height",
    "cy",
    "ry",
    "r",
    "d",
    "points",
];

/// For each of [`EXTENT_ATTRIBUTE_NAMES`], the text after the first ` name="` in `tag`
/// up to the next quote. Every such prefix ends in `="`, so its first occurrence ends at
/// the first `="` preceded by ` name`; one pass over those positions finds them all.
fn tag_attribute_values(tag: &str) -> [Option<&str>; 10] {
    let mut values = [None; 10];
    let bytes = tag.as_bytes();
    let mut remaining = values.len();
    for (equals, _) in tag.match_indices("=\"") {
        let before = &bytes[..equals];
        for (value, name) in values.iter_mut().zip(EXTENT_ATTRIBUTE_NAMES) {
            if value.is_none()
                && before.ends_with(name.as_bytes())
                && before.len() > name.len()
                && before[before.len() - name.len() - 1] == b' '
            {
                let rest = &tag[equals + 2..];
                *value = Some(rest.split('"').next().unwrap_or(rest));
                remaining -= 1;
            }
        }
        if remaining == 0 {
            break;
        }
    }
    values
}

fn escape_xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

/// The lyricist credit's lines and font size in measured print. It stands at the
/// left margin on the composer's baseline; a credit too long to clear the composer
/// is set smaller, down to half size, then broken between words (Zumsteeg's "Des
/// Kaufmanns Liebeswerbung", v97 print holdout: a source note as lyricist ran over
/// the composer's name and off the page).
#[cfg(feature = "font-metrics")]
fn fit_lyricist_credit(
    lines: Vec<String>,
    composer: &str,
    content_width_mm: f32,
) -> (Vec<String>, f32) {
    const SIZE: f32 = 4.0;
    let width = |text: &str, size: f32| crate::font_metrics::print_text_width(text, size);
    let composer_width = composer
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| width(line, SIZE))
        .try_fold(0.0_f32, |widest, line| line.map(|line| widest.max(line)));
    let Some(composer_width) = composer_width else {
        return (lines, SIZE);
    };
    let available =
        content_width_mm - composer_width - if composer_width > 0.0 { 4.0 } else { 0.0 };
    let Some(widest) = lines
        .iter()
        .map(|line| width(line, SIZE))
        .try_fold(0.0_f32, |widest, line| line.map(|line| widest.max(line)))
    else {
        return (lines, SIZE);
    };
    if widest <= available || available <= 0.0 {
        return (lines, SIZE);
    }
    let size = (SIZE * available / widest).max(SIZE / 2.0);
    let Some(space) = width(" ", size) else {
        return (lines, size);
    };
    let mut wrapped = Vec::new();
    for line in lines {
        if width(&line, size).is_some_and(|line_width| line_width <= available) {
            wrapped.push(line);
            continue;
        }
        if line
            .split_whitespace()
            .any(|word| width(word, size).is_none())
        {
            wrapped.push(line);
            continue;
        }
        let mut current = String::new();
        let mut current_width = 0.0;
        for word in line.split_whitespace() {
            let word_width = width(word, size).unwrap_or_default();
            if !current.is_empty() && current_width + space + word_width > available {
                wrapped.push(std::mem::take(&mut current));
                current_width = 0.0;
            }
            if !current.is_empty() {
                current.push(' ');
                current_width += space;
            }
            current.push_str(word);
            current_width += word_width;
        }
        if !current.is_empty() {
            wrapped.push(current);
        }
    }
    (wrapped, size)
}

#[cfg(test)]
mod tests {
    use super::{fragment_y_extent, top_level_fragments};

    #[test]
    fn page_split_reads_arc_and_text_extents() {
        let body = r#"<g class="acorde-articulation acorde-fermata"><path d="M 229.24,1869.22 A 4.04,3.84 0 0 1 237.33,1869.22"/></g><text x="1" y="40" font-size="8">a</text><line x1="0" y1="5" x2="9" y2="5"/>"#;
        let fragments = top_level_fragments(body).expect("balanced markup");
        assert_eq!(fragments.len(), 3);
        assert_eq!(fragment_y_extent(fragments[0]), Some((1869.22, 1869.22)));
        assert_eq!(fragment_y_extent(fragments[1]), Some((32.0, 48.0)));
        assert_eq!(fragment_y_extent(fragments[2]), Some((5.0, 5.0)));
        assert!(top_level_fragments("<g><g></g>").is_none());
    }

    #[test]
    fn page_split_reads_shape_bounds_without_matching_similar_attributes() {
        assert_eq!(
            fragment_y_extent(r#"<rect y="4" height="11"/>"#),
            Some((4.0, 15.0))
        );
        assert_eq!(
            fragment_y_extent(r#"<circle cy="20" r="3"/>"#),
            Some((17.0, 23.0))
        );
        assert_eq!(
            fragment_y_extent(r#"<ellipse cy="30" ry="5"/>"#),
            Some((25.0, 35.0))
        );
        assert_eq!(
            fragment_y_extent(r#"<polygon points="0,4 2,11 3,7"/>"#),
            Some((4.0, 11.0))
        );
        assert_eq!(
            fragment_y_extent(r#"<g data-y="99" data-height="7"/>"#),
            None
        );
    }

    #[test]
    fn long_part_labels_wrap_at_breaks_or_the_middle_space() {
        assert_eq!(
            super::part_label_lines("Gesang\nVoice"),
            ["Gesang", "Voice"]
        );
        assert_eq!(super::part_label_lines("Γούντ Μπλόκ"), ["Γούντ", "Μπλόκ"]);
        assert_eq!(super::part_label_lines("Violoncello"), ["Violoncello"]);
        assert_eq!(super::part_label_lines("Piano"), ["Piano"]);
        assert!(super::part_label_lines(" \n ").is_empty());
    }
}
