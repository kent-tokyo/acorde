//! Measured print entry point. Fonts are provided as bytes and geometry remains portable.

use crate::{FontMetricsError, PrintRenderError, RenderError, TextFont};
use acorde_core::Score;
use acorde_layout::{
    LayoutConfig, PartLayoutPolicy, PrintConfig, PrintLayoutResult, PrintMeasurements,
    break_measured_print_systems, break_measured_print_systems_relaxed, compute_layout,
};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MeasuredEngravingError {
    #[error("font outlining failed: {0}")]
    Outline(#[from] crate::OutlineTextError),
    #[error("font measurement failed: {0}")]
    Font(#[from] FontMetricsError),
    #[error("print layout failed: {0}")]
    Layout(#[from] acorde_layout::MeasuredPrintError),
    #[error("notation measurement failed: {0}")]
    Render(#[from] RenderError),
    #[error("page rendering failed: {0}")]
    Page(#[from] PrintRenderError),
    #[error("measured engraving requires a scale from 0.25 to 1.0 (1.0 is a 1.8 mm staff space)")]
    UnsupportedScale,
    #[error("the requested part does not exist")]
    InvalidPart,
    #[error("generated print geometry is inconsistent")]
    InvalidGeneratedGeometry,
    #[error("print collision reflow did not converge within 32 passes")]
    CollisionReflowLimit,
    #[error("a direction is wider than the available system width")]
    DirectionTooWide,
}

/// Page SVGs and the exact physical layout that generated them.
#[derive(Debug, serde::Serialize)]
#[non_exhaustive]
pub struct MeasuredPrintOutput {
    pub layout: PrintLayoutResult,
    pub pages: Vec<String>,
    pub staff_space_mm: f32,
    /// Additional indentation of the opening system beyond its page content inset.
    pub first_system_inset_mm: f32,
    /// Additional inset for each system, in system-index order.
    pub system_insets_mm: Vec<f32>,
    pub measurements: PrintMeasurements,
}

/// Measure caller-supplied lyric font bytes, choose safe system breaks and paginate
/// before rendering. This opt-in path fixes staff space at 1.8 mm and lyric size at
/// 4.05 mm. It returns a typed failure when physical constraints cannot be satisfied.
/// Text is outlined from these same bytes, so SVG and PDF do not depend on installed
/// fonts. Bold and italic requests use synthetic weight/slant of the supplied face.
pub fn engrave_print_pages(
    score: &Score,
    config: &PrintConfig,
    font_bytes: &[u8],
) -> Result<MeasuredPrintOutput, MeasuredEngravingError> {
    engrave_print_pages_with_fallback_fonts(score, config, font_bytes, &[])
}

/// As [`engrave_print_pages`], with fallback font bytes for text the main font cannot
/// set: each character the main font lacks is measured and outlined from the first
/// fallback font that has it, such as a Japanese font for Japanese titles, credits
/// and instrument names under a Latin text font.
pub fn engrave_print_pages_with_fallback_fonts(
    score: &Score,
    config: &PrintConfig,
    font_bytes: &[u8],
    fallback_fonts: &[&[u8]],
) -> Result<MeasuredPrintOutput, MeasuredEngravingError> {
    engrave(score, config, font_bytes, fallback_fonts, Effort::Full)
}

/// A faster engraving for an editing view, with fallback fonts as for
/// [`engrave_print_pages_with_fallback_fonts`]. It engraves the score once: it does not
/// relax lines into more systems, nor close lines up to save a page. Every page is still
/// measured and checked for collisions, but system and page breaks can differ from the
/// full engraving, so export with [`engrave_print_pages`].
pub fn engrave_print_preview_pages(
    score: &Score,
    config: &PrintConfig,
    font_bytes: &[u8],
    fallback_fonts: &[&[u8]],
) -> Result<MeasuredPrintOutput, MeasuredEngravingError> {
    engrave(score, config, font_bytes, fallback_fonts, Effort::Preview)
}

/// How far to search for better system and page breaks.
#[derive(Clone, Copy, PartialEq)]
enum Effort {
    Full,
    Preview,
}

fn engrave(
    score: &Score,
    config: &PrintConfig,
    font_bytes: &[u8],
    fallback_fonts: &[&[u8]],
    effort: Effort,
) -> Result<MeasuredPrintOutput, MeasuredEngravingError> {
    if config.scale != 1.0 {
        if !(crate::print_scale::MIN_SCALE..1.0).contains(&config.scale) {
            return Err(MeasuredEngravingError::UnsupportedScale);
        }
        let mut output = engrave(
            score,
            &crate::print_scale::enlarged_sheet(config),
            font_bytes,
            fallback_fonts,
            effort,
        )?;
        crate::print_scale::shrink_to_paper(&mut output, config.scale);
        return Ok(output);
    }
    let fonts = PrintFonts {
        text: font_bytes,
        fallbacks: fallback_fonts,
    };
    // A score without a title (a chorale exported with only its number and name as
    // directions, as in the v51 Bach chorales) keeps the model's placeholder title;
    // print no heading for it rather than "Untitled Score".
    let untitled;
    let score = if score.metadata.print_title.trim().is_empty()
        && score.metadata.title == acorde_core::ScoreMetadata::default().title
    {
        let mut copy = score.clone();
        copy.metadata.title.clear();
        untitled = copy;
        &untitled
    } else {
        score
    };
    let lowered;
    let score = match pedal_signs_under_lowest_staff(score) {
        Some(copy) => {
            lowered = copy;
            &lowered
        }
        None => score,
    };
    if effort == Effort::Preview {
        return Ok(engrave_print_pages_with(score, config, fonts, false, 1.0)?.0);
    }
    // Lines relaxed into more systems are kept only when they need no more pages than
    // the fewest systems; the system-count estimate behind them can be wrong.
    let (relaxed, changed) = engrave_print_pages_with(score, config, fonts, true, 1.0)?;
    // Nothing can take fewer pages than one, so a one-page score needs no second
    // engraving to compare against.
    let chosen = if !changed || relaxed.layout.pages.len() <= 1 {
        relaxed
    } else {
        let (fewest, _) = engrave_print_pages_with(score, config, fonts, false, 1.0)?;
        if relaxed.layout.pages.len() <= fewest.layout.pages.len() {
            relaxed
        } else {
            fewest
        }
    };
    tighten_to_save_a_page(score, config, fonts, chosen)
}

/// Lines may close up slightly below their measured minimums when that alone saves a
/// page. Chaminade's "Colette" (v66 print holdout) took a sixth page, one third
/// empty, because its last five bars overran one system by one per cent; engravers
/// squeeze such a line rather than turn a page. A closer squeeze is tried only when
/// the slight one saves nothing: Holmès's "Sérénade d'hiver" (v90) needed three per
/// cent to set three bars a system, as Verovio does, instead of a sixth page.
const TIGHT_LINE_FACTORS: [f32; 2] = [0.98, 0.96];
/// Staves at which a score leaves out the empty staves of every system after its first.
const CONDENSE_STAFF_COUNT: usize = 5;

/// The text font and its fallbacks for one engraving.
#[derive(Clone, Copy)]
struct PrintFonts<'a> {
    text: &'a [u8],
    fallbacks: &'a [&'a [u8]],
}

fn tighten_to_save_a_page(
    score: &Score,
    config: &PrintConfig,
    fonts: PrintFonts<'_>,
    chosen: MeasuredPrintOutput,
) -> Result<MeasuredPrintOutput, MeasuredEngravingError> {
    if chosen.layout.pages.len() < 2 {
        return Ok(chosen);
    }
    // Engrave again only when the closer lines need fewer systems at all. Scaling
    // whole measures overstates the saving (lead and padding keep their size), so
    // this never rules out a line the engraving would close up.
    let systems: usize = chosen.layout.pages.iter().map(|p| p.systems.len()).sum();
    let pages = chosen.layout.pages.len();
    let worth_engraving = TIGHT_LINE_FACTORS.into_iter().filter(|&factor| {
        let mut closer = chosen.measurements.clone();
        for measure in &mut closer.measures {
            measure.minimum_mm *= factor;
            measure.preferred_mm *= factor;
        }
        break_measured_print_systems(score, config, &closer).is_ok_and(|rows| rows.len() < systems)
    });
    let engrave = |factor| {
        engrave_print_pages_with(score, config, fonts, false, factor)
            .ok()
            .map(|(tight, _)| tight)
            .filter(|tight| tight.layout.pages.len() < pages)
    };
    Ok(first_that_saves(worth_engraving, engrave).unwrap_or(chosen))
}

/// The result for the first factor, in order, for which `engrave` returns one.
#[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
fn first_that_saves<T>(
    factors: impl Iterator<Item = f32>,
    engrave: impl FnMut(f32) -> Option<T>,
) -> Option<T> {
    factors.filter_map(engrave).next()
}

/// As the sequential form, but every factor is engraved at once, so a score that needs a
/// later factor does not wait for the earlier ones first. An engraving keeps its settings
/// in thread locals that it installs itself, so each thread is independent.
#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
fn first_that_saves<T: Send>(
    factors: impl Iterator<Item = f32>,
    engrave: impl Fn(f32) -> Option<T> + Sync,
) -> Option<T> {
    let factors: Vec<f32> = factors.collect();
    let (&first, rest) = factors.split_first()?;
    let engrave = &engrave;
    std::thread::scope(|scope| {
        let later: Vec<_> = rest
            .iter()
            .map(|&factor| {
                // Without a thread to spare, the factor is engraved here when its turn comes.
                let handle = std::thread::Builder::new()
                    .spawn_scoped(scope, move || engrave(factor))
                    .ok();
                (factor, handle)
            })
            .collect();
        if let Some(found) = engrave(first) {
            // The scope joins the other threads. Their results, and any panic in work
            // the sequential form would not have done, are dropped.
            for (_, handle) in later {
                if let Some(handle) = handle {
                    drop(handle.join());
                }
            }
            return Some(found);
        }
        later.into_iter().find_map(|(factor, handle)| match handle {
            Some(handle) => handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            None => engrave(factor),
        })
    })
}

/// Pedal signs belong under an instrument's lowest staff. An export that writes them
/// for a piano's upper staff ("Ped." and "*" set below the right hand, as in Ferrari's
/// "Lontan dagli occhi") left each sign hunting for room among both hands' notes between
/// the staves, drifting off its beat or escaping under the bass. Returns a copy with
/// those signs moved, or `None` when no sign moves. A hidden pedal (a drawn line's
/// timing) stays where it is.
fn pedal_signs_under_lowest_staff(score: &Score) -> Option<Score> {
    let moves = score.parts.iter().any(|part| {
        part.staves.len() > 1
            && part.staves[..part.staves.len() - 1].iter().any(|staff| {
                staff
                    .measures
                    .iter()
                    .any(|m| m.timed_pedals.iter().any(|pedal| !pedal.hide_sign))
            })
    });
    if !moves {
        return None;
    }
    let mut copy = score.clone();
    for part in &mut copy.parts {
        let Some(lowest) = part.staves.len().checked_sub(1).filter(|&l| l > 0) else {
            continue;
        };
        for staff in 0..lowest {
            for measure_index in 0..part.staves[staff].measures.len() {
                let measure = &mut part.staves[staff].measures[measure_index];
                let (signs, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut measure.timed_pedals)
                    .into_iter()
                    .partition(|pedal| !pedal.hide_sign);
                measure.timed_pedals = kept;
                // The legacy note flags for a moved sign go with it, unless a hidden
                // pedal of the same kind still times a drawn line at that note.
                for sign in &signs {
                    let line_here = measure.timed_pedals.iter().any(|pedal| {
                        pedal.down == sign.down
                            && (pedal.position_beats - sign.position_beats).abs() < 1e-9
                    });
                    if line_here {
                        continue;
                    }
                    for voice in &mut measure.voices {
                        let mut beat = 0.0;
                        for note in voice.iter_mut() {
                            if !note.is_grace
                                && !note.is_cue
                                && (beat - sign.position_beats).abs() < 1e-9
                            {
                                if sign.down {
                                    note.pedal_start = false;
                                } else {
                                    note.pedal_end = false;
                                }
                            }
                            if !note.is_grace && !note.is_cue {
                                beat += note.beats();
                            }
                        }
                    }
                }
                if let Some(target) = part.staves[lowest].measures.get_mut(measure_index) {
                    for mut sign in signs {
                        if target.timed_pedals.iter().any(|pedal| {
                            !pedal.hide_sign
                                && pedal.down == sign.down
                                && (pedal.position_beats - sign.position_beats).abs() < 1e-9
                        }) {
                            continue;
                        }
                        sign.placement = Some("below".to_owned());
                        target.timed_pedals.push(sign);
                    }
                    target
                        .timed_pedals
                        .sort_by(|a, b| a.position_beats.total_cmp(&b.position_beats));
                }
            }
        }
    }
    Some(copy)
}

/// Width the part labels need beside the first system and beside later page starts.
fn part_label_widths(
    render_score: &Score,
    config: &PrintConfig,
    font: &TextFont<'_>,
) -> Result<(f32, f32), MeasuredEngravingError> {
    let mut first_width = 0.0_f32;
    let mut repeated_width = 0.0_f32;
    if config.publication.show_part_names {
        for part in &render_score.parts {
            for word in part.name.split_whitespace().filter(|_| !part.name_hidden) {
                first_width = first_width.max(font.measure(word, 2.7)?.occupied_width_mm() + 0.25);
            }
            let repeated = if part.short_name_hidden {
                ""
            } else {
                &part.short_name
            };
            for word in repeated.split_whitespace() {
                repeated_width =
                    repeated_width.max(font.measure(word, 2.7)?.occupied_width_mm() + 0.25);
            }
        }
    }
    Ok((first_width, repeated_width))
}

/// Column widths and system height for breaking, with the measure width limit that
/// keeps the widest bar inside a system (held for as long as the pages are built).
fn measure_systems(
    render_score: &Score,
    config: &PrintConfig,
    logical: &acorde_layout::LayoutResult,
    first_row_inset_mm: f32,
    repeated_row_inset_mm: f32,
) -> Result<
    (
        PrintMeasurements,
        Option<crate::render::MeasuredMeasureLimitScope>,
    ),
    MeasuredEngravingError,
> {
    let (mut measures, headers_mm) =
        crate::render::measured_print_widths(render_score, logical, 1.8)?;
    // A measure wider than the narrowest system is compressed to fit a system alone.
    let (paper_width, paper_height) = match config.paper_size {
        acorde_layout::PaperSize::Letter => (215.9, 279.4),
        acorde_layout::PaperSize::Legal => (215.9, 355.6),
        acorde_layout::PaperSize::Custom {
            width_mm,
            height_mm,
        } => (width_mm, height_mm),
        _ => (210.0, 297.0),
    };
    let page_width = if matches!(
        config.orientation,
        acorde_layout::PageOrientation::Landscape
    ) {
        paper_height
    } else {
        paper_width
    };
    let content_width_mm = page_width
        - config.margin_left_mm
        - config.margin_right_mm
        - config.safe_left_mm
        - config.safe_right_mm;
    let widest_header_mm = headers_mm.iter().copied().fold(0.0_f32, f32::max)
        + first_row_inset_mm.max(repeated_row_inset_mm);
    // Clef changes, inline key or time signatures and directions widen a measure
    // beyond its note columns; tighten the column limit by any remaining excess.
    let room_mm = content_width_mm - widest_header_mm;
    let mut limit_u = (room_mm / 1.8 - 0.1).max(1.0);
    let mut measure_limit = None;
    for _ in 0..4 {
        let excess_mm = measures
            .iter()
            .map(|m| m.minimum_mm - room_mm)
            .fold(0.0_f32, f32::max);
        if excess_mm <= 0.0 {
            break;
        }
        if measure_limit.is_some() {
            limit_u = (limit_u - excess_mm / 1.8 - 0.1).max(1.0);
        }
        // Restore the previous limit before installing the next one.
        drop(measure_limit.take());
        measure_limit = Some(crate::render::MeasuredMeasureLimitScope::new(limit_u));
        measures = crate::render::measured_print_widths(render_score, logical, 1.8)?.0;
    }
    let multiverse = render_score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .flat_map(|s| &s.measures)
        .flat_map(|m| &m.voices)
        .flatten()
        .any(|n| !n.additional_lyrics.is_empty());
    let grand_staff_text = render_score.parts.len() == 1
        && render_score.parts[0].staves.len() == 2
        && render_score.parts[0].staves[0]
            .measures
            .iter()
            .flat_map(|m| &m.texts)
            .any(|t| {
                t.placement
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case("below"))
            });
    let base_gap = if multiverse || grand_staff_text {
        9.0
    } else {
        6.0
    };
    let gap = crate::render::required_hairpin_staff_gap(render_score, logical, base_gap);
    let gaps = crate::render::required_lyric_staff_gaps(render_score, gap);
    let (top, system, bottom) = crate::render::print_row_metrics(render_score, logical, &gaps)?;
    let measurements = PrintMeasurements {
        measures,
        headers_mm,
        system_height_mm: (top + system + bottom) * 1.8 + 0.001,
    };
    Ok((measurements, measure_limit))
}

/// Grows the reservations that would put a page's first or last staff line outside
/// the margins; `true` when any moved.
fn keep_staves_inside_margins(
    layout: &PrintLayoutResult,
    geometry: &mut [crate::render::MeasuredRowGeometry],
    config: &PrintConfig,
    staff_top_mm: f32,
) -> Result<bool, MeasuredEngravingError> {
    // Keep the first and last staff lines of every page inside the margins.
    // Reservations only grow here, so this converges with the other passes.
    let mut staff_moved = false;
    for page in &layout.pages {
        let staff_bottom_mm = page.height_mm - config.margin_bottom_mm - config.safe_bottom_mm;
        if let Some(first) = page.systems.first() {
            let g = geometry
                .get_mut(first.system_index)
                .ok_or(MeasuredEngravingError::InvalidGeneratedGeometry)?;
            let staff_top = first.top_mm + g.top_u * 1.8;
            if staff_top < staff_top_mm - 0.01 {
                g.top_u += (staff_top_mm - staff_top) / 1.8 + 0.01;
                staff_moved = true;
            }
        }
        if let Some(last) = page.systems.last() {
            let g = geometry
                .get_mut(last.system_index)
                .ok_or(MeasuredEngravingError::InvalidGeneratedGeometry)?;
            let staff_bottom = last.top_mm + (g.top_u + g.system_u) * 1.8;
            if staff_bottom > staff_bottom_mm + 0.01 {
                g.bottom_u += (staff_bottom - staff_bottom_mm) / 1.8 + 0.01;
                staff_moved = true;
            }
        }
    }
    Ok(staff_moved)
}

/// Undoes a gap that has grown `GAP_GROWTH_LIMIT` times; `true` when the pass still
/// changed the geometry enough to run another.
fn limit_gap_growth(
    geometry: &mut [crate::render::MeasuredRowGeometry],
    before: &[crate::render::MeasuredRowGeometry],
    gap_growth: &mut [Vec<u32>],
    mut changed: bool,
) -> bool {
    if changed {
        // Ink that follows the gap it sits in (a mark placed against
        // notes drawn on the other staff) asks for a little more room
        // after every pass. Once a gap has grown this many times, keep
        // it, leaving that ink to the collision review.
        changed = false;
        for ((row, old), grown) in geometry.iter_mut().zip(before).zip(gap_growth) {
            grown.resize(row.gaps_u.len(), 0);
            for ((gap, previous), count) in
                row.gaps_u.iter_mut().zip(&old.gaps_u).zip(grown.iter_mut())
            {
                if *gap > previous + 0.01 {
                    *count += 1;
                    if *count > GAP_GROWTH_LIMIT {
                        row.system_u -= *gap - previous;
                        *gap = *previous;
                    }
                }
            }
            changed |= (row.top_u - old.top_u).abs() > 0.01
                || (row.bottom_u - old.bottom_u).abs() > 0.01
                || (row.system_u - old.system_u).abs() > 0.01
                || row
                    .gaps_u
                    .iter()
                    .zip(&old.gaps_u)
                    .any(|(a, b)| (a - b).abs() > 0.01)
                || row
                    .lyric_baselines_u
                    .iter()
                    .zip(&old.lyric_baselines_u)
                    .any(|(a, b)| (a - b).abs() > 0.01);
        }
    }
    changed
}

/// How much of each row's bottom reservation the next system can reuse.
fn skyline_targets(
    geometry: &[crate::render::MeasuredRowGeometry],
    skylines: &[crate::system_skyline::RowSkyline],
    rows: usize,
) -> Vec<f32> {
    (0..rows)
        .map(|row| {
            let (Some(upper), Some(lower)) = (geometry.get(row), geometry.get(row + 1)) else {
                return 0.0;
            };
            let reserved = upper.bottom_u + lower.top_u;
            let required =
                crate::system_skyline::required_distance_u(&skylines[row], &skylines[row + 1]);
            (reserved - required).clamp(0.0, upper.bottom_u.max(0.0))
        })
        .collect()
}

/// Takes the savings of a skyline measurement; `true` when a saving changed.
fn take_savings(
    savings_u: &mut [f32],
    shrunk_rows: &mut [bool],
    target_u: &[f32],
    first: bool,
) -> bool {
    let mut changed = false;
    for ((saving, target), shrunk) in savings_u.iter_mut().zip(target_u).zip(shrunk_rows) {
        let mut next = if first { *target } else { saving.min(*target) };
        if !first && next < *saving - 0.01 {
            // Ink that moves with the gap (for example a slur
            // crossing to the next system) can ask for the same
            // small amount again after every shrink. A row that
            // needs room a second time keeps its full reservation.
            if *shrunk {
                next = 0.0;
            }
            *shrunk = true;
        }
        changed |= (next - *saving).abs() > 0.01;
        *saving = next;
    }
    changed
}

/// Geometry depends only on the score and the row's physical measures.
/// Page-start discovery can revisit the same rows many times.
#[derive(Default)]
struct RowGeometryCache {
    rows: std::collections::HashMap<Vec<usize>, crate::render::MeasuredRowGeometry>,
    bytes: usize,
}

impl RowGeometryCache {
    // Limit both entries and estimated owned bytes; uncached rows are simply
    // recomputed when an unusually large score exhausts the budget.
    const MAX_ROWS: usize = 4096;
    const MAX_BYTES: usize = 2 * 1024 * 1024;

    fn geometry(
        &mut self,
        source: &crate::render::RowGeometrySource<'_>,
        row: &acorde_layout::RowLayout,
    ) -> Result<crate::render::MeasuredRowGeometry, MeasuredEngravingError> {
        if let Some(cached) = self.rows.get(&row.measure_indices) {
            return Ok(cached.clone());
        }
        let measured = source.geometry(row)?;
        let bytes = std::mem::size_of::<crate::render::MeasuredRowGeometry>()
            .saturating_add(
                row.measure_indices
                    .len()
                    .saturating_mul(std::mem::size_of::<usize>()),
            )
            .saturating_add(
                (measured.gaps_u.len()
                    + measured.minimum_gaps_u.len()
                    + measured.lyric_baselines_u.len())
                .saturating_mul(std::mem::size_of::<f32>()),
            );
        if self.rows.len() < Self::MAX_ROWS && self.bytes.saturating_add(bytes) <= Self::MAX_BYTES {
            self.rows
                .insert(row.measure_indices.clone(), measured.clone());
            self.bytes += bytes;
        }
        Ok(measured)
    }
}

/// The label inset of each system, and whether a newly found page start means the
/// systems must be broken again.
fn label_insets(
    layout: &PrintLayoutResult,
    rows: &[acorde_layout::RowLayout],
    condense: bool,
    first_row_inset_mm: f32,
    repeated_row_inset_mm: f32,
    page_starts: &mut std::collections::BTreeSet<usize>,
) -> Result<(Vec<f32>, bool), MeasuredEngravingError> {
    let mut needs_new_breaks = false;
    let mut system_insets_mm = vec![0.0; rows.len()];
    for page in &layout.pages {
        let labelled = if condense {
            &page.systems[..]
        } else {
            &page.systems[..page.systems.len().min(1)]
        };
        for system in labelled {
            let row = system.system_index;
            let inset = if row == 0 {
                first_row_inset_mm
            } else {
                repeated_row_inset_mm
            };
            system_insets_mm[row] = inset;
            if row != 0 && inset > 0.0 {
                let measure = *rows[row]
                    .measure_indices
                    .first()
                    .ok_or(MeasuredEngravingError::InvalidGeneratedGeometry)?;
                needs_new_breaks |= page_starts.insert(measure);
            }
        }
    }
    Ok((system_insets_mm, needs_new_breaks))
}

fn engrave_print_pages_with(
    score: &Score,
    config: &PrintConfig,
    fonts: PrintFonts<'_>,
    relax: bool,
    line_factor: f32,
) -> Result<(MeasuredPrintOutput, bool), MeasuredEngravingError> {
    let mut relaxed_rows = false;
    let _line_factor = crate::render::MeasuredLineFactorScope::new(line_factor);
    if config.scale != 1.0 {
        return Err(MeasuredEngravingError::UnsupportedScale);
    }
    let selected;
    let render_score = match config.part_layout {
        PartLayoutPolicy::FullScore => score,
        PartLayoutPolicy::ExtractedPart { part_index } => {
            selected = score
                .extract_part(part_index)
                .ok_or(MeasuredEngravingError::InvalidPart)?;
            &selected
        }
        _ => score,
    };
    let font = TextFont::for_print_with_fallbacks(fonts.text, fonts.fallbacks)?;
    let printable = drop_unprintable_characters(render_score, &font)?;
    let render_score = printable.as_ref().unwrap_or(render_score);
    let wrapped = wrap_long_measure_texts(render_score, &font)?;
    let render_score = wrapped.as_ref().unwrap_or(render_score);
    // Staff lines stay inside the configured margins. Ink outside the outer
    // staves (dynamics, ledger notes, slurs, text) may use part of the margin,
    // as it does in conventional engraving; systems are paginated against the
    // narrower ink limits and then checked against the staff limits below.
    let staff_top_mm = config.margin_top_mm + config.safe_top_mm;
    let mut ink_config = config.clone();
    let top_allowance = EXTERIOR_INK_MARGIN_MM.min(config.margin_top_mm);
    let bottom_allowance = EXTERIOR_INK_MARGIN_MM.min(config.margin_bottom_mm);
    ink_config.margin_top_mm -= top_allowance;
    ink_config.margin_bottom_mm -= bottom_allowance;
    // The first system uses full names. Later page-start systems use authored
    // short names only, as published scores do.
    let (first_width, repeated_width) = part_label_widths(render_score, config, &font)?;
    // Keep all label ink inside the configured content margin. Only page-start
    // systems need the label lane, so reserve it through the existing reflow.
    let _text = crate::font_metrics::PrintTextScope::new(render_score, &font)?;
    // The shared system margin (brace) hangs into the page margin. A labelled
    // system is indented by it as well, so the label stays clear of the brace;
    // the negative label width moves the label anchor back by the same amount.
    let logical = compute_layout(render_score, &LayoutConfig::default());
    let side_left_mm = crate::render::measured_side_margins_u(render_score, &logical)?.0 * 1.8;
    let label_width = config.publication.show_part_names.then_some(-side_left_mm);
    let inset_for = |width: f32| {
        if width > 0.0 {
            width + crate::print::PART_LABEL_GAP_MM + side_left_mm
        } else {
            0.0
        }
    };
    let first_row_inset_mm = inset_for(first_width);
    let repeated_row_inset_mm = inset_for(repeated_width);
    let (mut measurements, _measure_limit) = measure_systems(
        render_score,
        config,
        &logical,
        first_row_inset_mm,
        repeated_row_inset_mm,
    )?;
    // A system of every staff taller than the page (an opera scene of many roles)
    // is printed condensed: each system leaves out the staves it has nothing for,
    // as such scores are published. Each staff becomes a cutaway staff whose empty
    // systems give up their slot.
    let (paper_width_mm, paper_height_mm) = config.paper_size.dimensions_mm();
    let page_height_mm = if matches!(
        config.orientation,
        acorde_layout::PageOrientation::Landscape
    ) {
        paper_width_mm
    } else {
        paper_height_mm
    } - ink_config.margin_top_mm
        - ink_config.margin_bottom_mm
        - config.safe_top_mm
        - config.safe_bottom_mm;
    let condensed;
    let _condense_scope;
    let condense = measurements.system_height_mm > page_height_mm;
    // A score of many staves (a choir with solo and piano) leaves out, after its
    // first system, the staves a system has nothing for, as Verovio and published
    // vocal scores do (Stanford, "Sailing at Dawn", v89 print holdout).
    let staff_count: usize = render_score.parts.iter().map(|p| p.staves.len()).sum();
    let condense_after_opening = !condense && staff_count >= CONDENSE_STAFF_COUNT;
    let render_score = if condense_after_opening {
        let mut copy = render_score.clone();
        for staff in copy.parts.iter_mut().flat_map(|part| &mut part.staves) {
            staff.presentation.cutaway = true;
        }
        condensed = copy;
        _condense_scope = crate::render::CondenseEmptyStavesScope::keeping_opening();
        &condensed
    } else if condense {
        let mut copy = render_score.clone();
        for staff in copy.parts.iter_mut().flat_map(|part| &mut part.staves) {
            staff.presentation.cutaway = true;
        }
        condensed = copy;
        _condense_scope = crate::render::CondenseEmptyStavesScope::new();
        measurements.system_height_mm = page_height_mm;
        &condensed
    } else {
        render_score
    };
    // Page starts are discovered after pagination. Remember every start seen so
    // far and reserve its inset in the next break pass. The set only grows, so
    // changing page boundaries cannot cycle indefinitely; old starts may be
    // conservatively narrower in the solver even if they move within a page.
    let mut page_starts = std::collections::BTreeSet::new();
    // A condensed system's staves change from system to system, so every system
    // names its parts: each may start a row with the label lane, and parts without
    // an abbreviation keep their full name.
    let repeated_row_inset_mm = if condense {
        page_starts.extend(1..render_score.measure_count());
        repeated_row_inset_mm.max(first_row_inset_mm)
    } else {
        repeated_row_inset_mm
    };
    let mut geometry_cache = RowGeometryCache::default();
    let row_source = crate::render::RowGeometrySource::new(render_score);
    let print_cache = crate::print::PrintScoreCache::default();
    let mut pass_cache = crate::pass_cache::PassCache::default();
    for _ in 0..=measurements.measures.len() {
        let mut breaking_measurements = measurements.clone();
        if let Some(first_header) = breaking_measurements.headers_mm.first_mut() {
            *first_header += first_row_inset_mm;
        }
        for &measure in &page_starts {
            if let Some(header) = breaking_measurements.headers_mm.get_mut(measure) {
                *header += repeated_row_inset_mm;
            }
        }
        let mut rows = break_measured_print_systems(score, config, &breaking_measurements)?;
        if relax {
            let relaxed =
                break_measured_print_systems_relaxed(score, config, &breaking_measurements)?;
            if relaxed.len() != rows.len()
                || relaxed
                    .iter()
                    .zip(&rows)
                    .any(|(a, b)| a.measure_indices != b.measure_indices)
            {
                relaxed_rows = true;
                rows = relaxed;
            }
        }
        let mut geometry = rows
            .iter()
            .map(|row| geometry_cache.geometry(&row_source, row))
            .collect::<Result<Vec<_>, MeasuredEngravingError>>()?;
        let mut needs_new_breaks = false;
        let mut relaxation_attempted = false;
        // Staff spaces of each row's bottom reservation that the next system may
        // reuse, from the ink skylines of both rows (see `system_skyline`).
        let mut savings_u = vec![0.0_f32; rows.len()];
        let mut skyline_measured = false;
        let mut shrunk_rows = vec![false; rows.len()];
        // Margin passes only grow page-edge reservations, so they converge; on a long
        // score with many pages they can take more passes than the ink reflow, whose
        // budget they do not spend.
        let mut ink_passes = 0;
        let mut gap_growth = vec![Vec::<u32>::new(); rows.len()];
        let mut margin_passes = 0;
        while ink_passes < 32 && margin_passes <= 4 * rows.len() + 32 {
            let (mut layout, applied_u) =
                paginate_with_savings(score, &ink_config, &rows, &geometry, &savings_u)?;
            let staff_moved =
                keep_staves_inside_margins(&layout, &mut geometry, config, staff_top_mm)?;
            if staff_moved {
                margin_passes += 1;
                continue;
            }
            justify_measured_pages(&mut layout, &geometry, config);
            ink_passes += 1;
            let render_geometry = geometry
                .iter()
                .zip(&applied_u)
                .map(|(g, saving)| {
                    let mut g = g.clone();
                    g.bottom_u -= saving;
                    g
                })
                .collect::<Vec<_>>();
            let (system_insets_mm, new_starts) = label_insets(
                &layout,
                &rows,
                condense,
                first_row_inset_mm,
                repeated_row_inset_mm,
                &mut page_starts,
            )?;
            needs_new_breaks |= new_starts;
            if needs_new_breaks {
                break;
            }
            // Publication labels use canonical part indices, while extracted notation
            // is rendered from a one-part projection whose local part index is zero.
            let mut projected_layout;
            let render_layout =
                if let PartLayoutPolicy::ExtractedPart { part_index } = config.part_layout {
                    projected_layout = layout.clone();
                    for page in &mut projected_layout.pages {
                        for label in &mut page.publication.part_labels {
                            if label.part_index == part_index {
                                label.part_index = 0;
                            }
                        }
                    }
                    &projected_layout
                } else {
                    &layout
                };
            let key =
                crate::pass_cache::PassKey::new(&layout, &geometry, &applied_u, &system_insets_mm);
            let before = geometry.clone();
            // Once a gap has grown to its limit, a changed pass can still be the last one:
            // its growth is undone below, and its pages are the result.
            let may_settle = gap_growth
                .iter()
                .flatten()
                .any(|count| *count >= GAP_GROWTH_LIMIT);
            let cached = pass_cache
                .get(&key)
                .filter(|pass| !(pass.changed && may_settle && pass.pages.is_empty()));
            let pass = match cached {
                Some(pass) => {
                    geometry.clone_from(&pass.geometry);
                    pass
                }
                None => {
                    let mut pages = crate::print::render_print_page_svgs_with_geometry(
                        render_score,
                        render_layout,
                        &crate::SvgGlyphSource::Vector,
                        Some(&render_geometry),
                        label_width,
                        Some(&system_insets_mm),
                        &print_cache,
                    )?;
                    let (changed, observed_gaps) = crate::print_preflight::resolve(
                        render_score,
                        &layout,
                        &mut geometry,
                        &mut pages,
                        &font,
                        &system_insets_mm,
                    )?;
                    if changed && !may_settle {
                        pages = Vec::new();
                    }
                    let pass = crate::pass_cache::Pass {
                        geometry: geometry.clone(),
                        changed,
                        observed_gaps,
                        pages: pages.into(),
                        skylines: None,
                    };
                    pass_cache.insert(key.clone(), pass.clone());
                    pass
                }
            };
            let observed_gaps = pass.observed_gaps;
            let changed = limit_gap_growth(&mut geometry, &before, &mut gap_growth, pass.changed);
            if changed {
                continue;
            }
            if !relaxation_attempted {
                // Try shrinking once after the ink has stabilized. Subsequent
                // passes may grow gaps again but never shrink them, preventing
                // the feedback oscillations seen with repeated relaxation.
                relaxation_attempted = true;
                let mut relaxed = false;
                for (row, observed) in geometry.iter_mut().zip(observed_gaps) {
                    for (gap, target) in row.gaps_u.iter_mut().zip(observed) {
                        if target < *gap - 0.01 {
                            row.system_u += target - *gap;
                            *gap = target;
                            relaxed = true;
                        }
                    }
                }
                if relaxed {
                    continue;
                }
            }
            let outline = || {
                pass.pages
                    .iter()
                    .map(|svg| crate::outline_text::outline_page_text(svg, &font))
                    .collect::<Result<Vec<_>, _>>()
            };
            let mut outlined = None;
            let skylines = match pass.skylines.clone() {
                Some(skylines) => skylines,
                None => {
                    let pages = outline()?;
                    let skylines: std::rc::Rc<[_]> = crate::system_skyline::row_skylines(
                        render_score,
                        render_layout,
                        &geometry,
                        &pages,
                    )?
                    .into();
                    outlined = Some(pages);
                    pass_cache.set_skylines(&key, std::rc::Rc::clone(&skylines));
                    skylines
                }
            };
            let target_u = skyline_targets(&geometry, &skylines, rows.len());
            // Measure once, then only give back room. Shrinking a saving after
            // the first measurement keeps the pass count bounded.
            let needs_room = target_u
                .iter()
                .zip(&savings_u)
                .any(|(target, saving)| *target < saving - 0.01);
            if !skyline_measured || needs_room {
                let first = !skyline_measured;
                skyline_measured = true;
                if take_savings(&mut savings_u, &mut shrunk_rows, &target_u, first) {
                    continue;
                }
            }
            return Ok((
                MeasuredPrintOutput {
                    layout,
                    pages: match outlined {
                        Some(pages) => pages,
                        None => outline()?,
                    },
                    staff_space_mm: 1.8,
                    first_system_inset_mm: first_row_inset_mm,
                    system_insets_mm,
                    measurements,
                },
                relaxed_rows,
            ));
        }
        if !needs_new_breaks {
            return Err(MeasuredEngravingError::CollisionReflowLimit);
        }
    }

    Err(MeasuredEngravingError::CollisionReflowLimit)
}

/// Largest space added between two systems when a page is justified, 10 staff spaces.
const MAX_SYSTEM_SPREAD_MM: f32 = 18.0;

/// Spread the systems of each page down its height, as engraved scores do, so a page does
/// not end with an unexplained empty band. Each gap between systems grows by the same
/// amount, at most [`MAX_SYSTEM_SPREAD_MM`]. The last system keeps its staff lines and its
/// reserved ink inside the configured margins. The final page is justified only when it can be filled
/// within that limit, so a short ending stays at the top. Moving systems apart never
/// brings ink closer, so the collision passes are unaffected.
fn justify_measured_pages(
    layout: &mut PrintLayoutResult,
    geometry: &[crate::render::MeasuredRowGeometry],
    config: &PrintConfig,
) {
    let page_count = layout.pages.len();
    for (page_index, page) in layout.pages.iter_mut().enumerate() {
        let systems = page.systems.len();
        let Some(last) = page.systems.last() else {
            continue;
        };
        let Some(g) = geometry.get(last.system_index) else {
            continue;
        };
        if systems < 2 {
            continue;
        }
        let staff_room = page.height_mm
            - config.margin_bottom_mm
            - config.safe_bottom_mm
            - (last.top_mm + (g.top_u + g.system_u) * 1.8);
        // Spreading only uses the page's own margin: the exterior-ink allowance
        // stays for full pages, so a stretched page keeps its last marks clear of
        // the page number. The full reservation counts, because a last system
        // may keep a saving meant for a following system that is not there.
        let ink_room = page.height_mm
            - config.margin_bottom_mm
            - config.safe_bottom_mm
            - (last.top_mm + (g.top_u + g.system_u + g.bottom_u) * 1.8);
        let free = staff_room.min(ink_room);
        let gaps = (systems - 1) as f32;
        if !free.is_finite() || free <= 0.01 {
            continue;
        }
        if page_index + 1 == page_count && free > gaps * MAX_SYSTEM_SPREAD_MM {
            continue;
        }
        let extra = (free / gaps).min(MAX_SYSTEM_SPREAD_MM);
        for (index, system) in page.systems.iter_mut().enumerate() {
            system.top_mm += extra * index as f32;
        }
    }
}

/// Passes in which one staff gap may grow before it is held (see the reflow loop).
const GAP_GROWTH_LIMIT: u32 = 12;

/// Exterior ink may extend this far into the top and bottom page margins. With
/// the default 16 mm margins it stays at least 10 mm from the page edge, above
/// the page number's baseline 6 mm from the bottom edge.
const EXTERIOR_INK_MARGIN_MM: f32 = 6.0;

/// Paginates measured rows with each row's height reduced by its saving. A row
/// that ends a page has no following system to share room with. It keeps its
/// saving only when its full reservation still fits above the bottom margin;
/// otherwise the saving is cancelled and the score paginated again. Returns the
/// savings applied.
fn paginate_with_savings(
    score: &Score,
    config: &PrintConfig,
    rows: &[acorde_layout::RowLayout],
    geometry: &[crate::render::MeasuredRowGeometry],
    savings_u: &[f32],
) -> Result<(PrintLayoutResult, Vec<f32>), MeasuredEngravingError> {
    let mut applied = savings_u.to_vec();
    loop {
        // Cover two sub-threshold (0.01 staff-space) top/bottom changes.
        let heights = geometry
            .iter()
            .zip(&applied)
            .map(|(g, saving)| (g.top_u + g.system_u + g.bottom_u - saving) * 1.8 + 0.05)
            .collect::<Vec<_>>();
        let layout = acorde_layout::paginate_measured_systems(score, config, rows, &heights)?;
        let mut cancelled = false;
        for page in &layout.pages {
            if let Some(last) = page.systems.last() {
                let saving = applied
                    .get_mut(last.system_index)
                    .ok_or(MeasuredEngravingError::InvalidGeneratedGeometry)?;
                let content_bottom_mm =
                    page.height_mm - config.margin_bottom_mm - config.safe_bottom_mm;
                if *saving > 0.0 && last.top_mm + last.height_mm + *saving * 1.8 > content_bottom_mm
                {
                    *saving = 0.0;
                    cancelled = true;
                }
            }
        }
        if !cancelled {
            return Ok((layout, applied));
        }
    }
}

/// SMuFL `lyricsElision`, drawn by the music text font.
const SMUFL_LYRICS_ELISION: char = '\u{e551}';

/// Undertie characters used to write an elision between syllables or words.
fn is_elision(c: char) -> bool {
    matches!(c, '\u{035c}' | '\u{203f}')
}

/// The plain letter or digit behind a superscript (modifier) letter or digit, such as
/// the "t" of the abbreviation "Mouvᵗ" (mouvement) in French directions, printed
/// when the text font has no glyph for the superscript form.
fn superscript_base(c: char) -> Option<char> {
    Some(match c {
        'ᵃ' => 'a',
        'ᵇ' => 'b',
        'ᶜ' => 'c',
        'ᵈ' => 'd',
        'ᵉ' => 'e',
        'ᶠ' => 'f',
        'ᵍ' => 'g',
        'ʰ' => 'h',
        'ⁱ' => 'i',
        'ʲ' => 'j',
        'ᵏ' => 'k',
        'ˡ' => 'l',
        'ᵐ' => 'm',
        'ⁿ' => 'n',
        'ᵒ' => 'o',
        'ᵖ' => 'p',
        'ʳ' => 'r',
        'ˢ' => 's',
        'ᵗ' => 't',
        'ᵘ' => 'u',
        'ᵛ' => 'v',
        'ʷ' => 'w',
        'ˣ' => 'x',
        'ʸ' => 'y',
        'ᶻ' => 'z',
        '⁰' => '0',
        '¹' => '1',
        '²' => '2',
        '³' => '3',
        '⁴' => '4',
        '⁵' => '5',
        '⁶' => '6',
        '⁷' => '7',
        '⁸' => '8',
        '⁹' => '9',
        _ => return None,
    })
}

/// The plain letter or digit behind a styled mathematical one (Unicode's
/// Mathematical Alphanumeric Symbols, whose compatibility form is that letter): the
/// "f" of MATHEMATICAL BOLD ITALIC SMALL F, typed as the dynamic "m\u{1d487}" from a
/// symbol palette in a v112 print holdout chorus (Weill, "Youkali").
fn compatible_form(c: char) -> Option<String> {
    let code = u32::from(c);
    let plain = match code {
        // Thirteen styles of A-Z then a-z.
        0x1D400..=0x1D6A3 => {
            let index = (code - 0x1D400) % 52;
            if index < 26 {
                u32::from('A') + index
            } else {
                u32::from('a') + index - 26
            }
        }
        0x1D6A4 => u32::from('ı'),
        0x1D6A5 => u32::from('ȷ'),
        // Five styles of 0-9.
        0x1D7CE..=0x1D7FF => u32::from('0') + (code - 0x1D7CE) % 10,
        _ => return None,
    };
    char::from_u32(plain).map(String::from)
}

/// Remove decorative and private-use symbols the print font has no glyph for (for
/// example U+2B1B or a legacy Opus code entered as direction words) from measure
/// directions and lyrics, so one
/// unsupported character cannot fail the whole score. A direction left without text is
/// dropped; a syllable keeps its (possibly empty) slot so its note and extender stay.
fn drop_unprintable_characters(
    score: &Score,
    font: &TextFont<'_>,
) -> Result<Option<Score>, MeasuredEngravingError> {
    let mut known: std::collections::HashMap<char, bool> = std::collections::HashMap::new();
    let mut printable = |c: char| -> Result<bool, MeasuredEngravingError> {
        if c.is_whitespace() || c.is_control() {
            return Ok(true);
        }
        if let Some(&ok) = known.get(&c) {
            return Ok(ok);
        }
        // Only decorative symbols (shapes, arrows, dingbats, pictographs) and
        // private-use characters with no glyph in the text or music font (legacy
        // symbol-font codes such as U+F054 in Opus, which carry no standard
        // meaning) may be dropped, and a superscript letter or digit prints as its
        // plain form; any other missing letter is content and still reports the
        // font error.
        let decorative = matches!(
            u32::from(c),
            // Double diacritics (U+035C-U+0362, such as the overtie U+0361) entered
            // alone as direction words draw a tie sign, not a letter.
            0x035C..=0x0362 | 0x2190..=0x2BFF | 0xE000..=0xF8FF | 0x1F000..=0x1FAFF
        ) || is_elision(c)
            || superscript_base(c).is_some();
        let ok = match font.measure(c.encode_utf8(&mut [0; 4]), 1.0) {
            Ok(_) => true,
            Err(crate::font_metrics::FontMetricsError::MissingGlyph { .. }) if decorative => false,
            // A styled letter no face has, whose compatibility form the faces do
            // have, prints as that form (see `compatible_form`).
            Err(crate::font_metrics::FontMetricsError::MissingGlyph { .. })
                if compatible_form(c).is_some_and(|form| font.measure(&form, 1.0).is_ok()) =>
            {
                false
            }
            Err(error) => return Err(error.into()),
        };
        known.insert(c, ok);
        Ok(ok)
    };
    let mut clean = |text: &str| -> Result<Option<String>, MeasuredEngravingError> {
        let mut changed = false;
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if printable(c)? {
                out.push(c);
            } else {
                changed = true;
                // An elision tie the text font cannot draw (U+035C entered as
                // direction words) prints as the SMuFL lyric elision instead.
                if is_elision(c) && printable(SMUFL_LYRICS_ELISION)? {
                    out.push(SMUFL_LYRICS_ELISION);
                }
                // A superscript letter the font lacks prints as its plain letter.
                if let Some(base) = superscript_base(c)
                    && printable(base)?
                {
                    out.push(base);
                } else if let Some(form) = compatible_form(c)
                    && font.measure(&form, 1.0).is_ok()
                {
                    out.push_str(&form);
                }
            }
        }
        Ok(changed.then_some(out))
    };
    let mut result: Option<Score> = None;
    for (p, part) in score.parts.iter().enumerate() {
        for (s, staff) in part.staves.iter().enumerate() {
            for (m, measure) in staff.measures.iter().enumerate() {
                for (t, text) in measure.texts.iter().enumerate() {
                    if let Some(fixed) = clean(&text.text)? {
                        let target = &mut result.get_or_insert_with(|| score.clone()).parts[p]
                            .staves[s]
                            .measures[m];
                        for legacy in [&mut target.tempo_text, &mut target.expression_text] {
                            if legacy.as_deref() == Some(text.text.as_str()) {
                                *legacy = (!fixed.trim().is_empty()).then(|| fixed.clone());
                            }
                        }
                        target.texts[t].text = fixed;
                    }
                }
                for (v, voice) in measure.voices.iter().enumerate() {
                    for (n, note) in voice.iter().enumerate() {
                        let lyrics = note.lyric.iter().map(|l| (None, &l.text)).chain(
                            note.additional_lyrics
                                .iter()
                                .enumerate()
                                .map(|(i, e)| (Some(i), &e.lyric.text)),
                        );
                        for (index, text) in lyrics {
                            if let Some(fixed) = clean(text)? {
                                let target = &mut result.get_or_insert_with(|| score.clone()).parts
                                    [p]
                                    .staves[s]
                                    .measures[m]
                                    .voices[v][n];
                                match index {
                                    None => {
                                        if let Some(lyric) = &mut target.lyric {
                                            lyric.text = fixed;
                                        }
                                    }
                                    Some(i) => target.additional_lyrics[i].lyric.text = fixed,
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(fixed) = &mut result {
        for measure in fixed
            .parts
            .iter_mut()
            .flat_map(|p| p.staves.iter_mut())
            .flat_map(|s| s.measures.iter_mut())
        {
            measure.texts.retain(|text| !text.text.trim().is_empty());
        }
    }
    Ok(result)
}

/// Widest line (staff spaces) of a measure direction in measured print. A longer
/// direction, such as an editorial footnote entered as words, cannot fit a system.
const MAX_MEASURE_TEXT_LINE_U: f32 = 45.0;
/// More lines than this in one measure text run on into one paragraph set wider.
const MAX_MEASURE_TEXT_BLOCK_LINES: usize = 6;
/// The line length of a text block that would take more lines than that.
const MAX_MEASURE_TEXT_BLOCK_LINE_U: f32 = 90.0;

/// Break overlong plain measure directions at spaces (and at authored line breaks)
/// into several directions, so every line fits a system. Above the staff the lines
/// are listed last first: the placement stacks later entries outward, which keeps
/// the reading order top to bottom. Returns `None` when no text needs breaking.
fn wrap_long_measure_texts(
    score: &Score,
    font: &TextFont<'_>,
) -> Result<Option<Score>, MeasuredEngravingError> {
    use acorde_core::TextStyle;
    // Measure directions are set at 0.78 x 3 staff spaces (see `measure_text_width_u`).
    let width_u = |text: &str| -> Result<f32, MeasuredEngravingError> {
        Ok(font.measure(text, 1.0)?.occupied_width_mm() * 0.78 * 3.0)
    };
    let breakable = |text: &acorde_core::StyledText| {
        matches!(
            text.style,
            TextStyle::Generic | TextStyle::Expression | TextStyle::Technique
        ) && text.enclosure.is_none()
    };
    let mut needs = false;
    for text in score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .flat_map(|s| &s.measures)
        .flat_map(|m| &m.texts)
        .filter(|t| breakable(t))
    {
        if text.text.contains('\n') || width_u(&text.text)? > MAX_MEASURE_TEXT_LINE_U {
            needs = true;
            break;
        }
    }
    if !needs {
        return Ok(None);
    }
    let mut wrapped = score.clone();
    for measure in wrapped
        .parts
        .iter_mut()
        .flat_map(|p| p.staves.iter_mut())
        .flat_map(|s| s.measures.iter_mut())
    {
        if !measure.texts.iter().any(&breakable) {
            continue;
        }
        let mut texts = Vec::with_capacity(measure.texts.len());
        for text in std::mem::take(&mut measure.texts) {
            // Tempo words printed around the bar's metronome mark stay one line: the
            // mark is drawn with them, and broken lines would print the words twice.
            let carries_mark = text.style == TextStyle::Generic
                && measure.metronome_mark.is_some()
                && measure.tempo_text.as_deref() == Some(text.text.as_str());
            if !breakable(&text)
                || carries_mark
                || (!text.text.contains('\n') && width_u(&text.text)? <= MAX_MEASURE_TEXT_LINE_U)
            {
                texts.push(text);
                continue;
            }
            let source_lines: Vec<&str> = text
                .text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            // A long block of verse set as one direction is run on, its lines kept
            // apart by slashes, as a printed libretto quotes verse in prose, and is
            // set across the system rather than in a column over its bar. The PDMX
            // Verdi "Coro di Zingari" (v106 print holdout) set its seventeen-line
            // libretto and its translation in one bar; stacked line by line in
            // columns they made the opening system taller than the page.
            let paragraphs = if source_lines.len() > MAX_MEASURE_TEXT_BLOCK_LINES {
                vec![source_lines.join(" / ")]
            } else {
                source_lines.iter().map(|&line| line.to_owned()).collect()
            };
            let wrap = |limit: f32| -> Result<Vec<String>, MeasuredEngravingError> {
                let mut lines = Vec::new();
                for paragraph in &paragraphs {
                    let mut line = String::new();
                    for word in paragraph.split_whitespace() {
                        let candidate = if line.is_empty() {
                            word.to_owned()
                        } else {
                            format!("{line} {word}")
                        };
                        if !line.is_empty() && width_u(&candidate)? > limit {
                            lines.push(std::mem::replace(&mut line, word.to_owned()));
                        } else {
                            line = candidate;
                        }
                    }
                    if !line.is_empty() {
                        lines.push(line);
                    }
                }
                Ok(lines)
            };
            let mut lines = wrap(MAX_MEASURE_TEXT_LINE_U)?;
            if lines.len() > MAX_MEASURE_TEXT_BLOCK_LINES {
                lines = wrap(MAX_MEASURE_TEXT_BLOCK_LINE_U)?;
            }
            // The legacy single-text fields would otherwise restore the whole text.
            for legacy in [&mut measure.tempo_text, &mut measure.expression_text] {
                if legacy.as_deref() == Some(text.text.as_str()) {
                    *legacy = None;
                }
            }
            let below = text
                .placement
                .as_deref()
                .is_some_and(|p| p.eq_ignore_ascii_case("below"));
            if !below {
                lines.reverse();
            }
            for line in lines {
                let mut part = text.clone();
                part.text = line;
                texts.push(part);
            }
        }
        measure.texts = texts;
    }
    Ok(Some(wrapped))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_first_factor_in_order_that_saves_wins() {
        let factors = || [0.98_f32, 0.96, 0.94].into_iter();
        let below = |limit: f32| move |factor: f32| (factor < limit).then_some(factor);
        assert_eq!(super::first_that_saves(factors(), below(0.99)), Some(0.98));
        assert_eq!(super::first_that_saves(factors(), below(0.97)), Some(0.96));
        assert_eq!(super::first_that_saves(factors(), below(0.9)), None);
        assert_eq!(super::first_that_saves([].into_iter(), below(1.0)), None);
    }
}
