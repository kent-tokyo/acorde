use super::*;

mod heights;
mod paginate;
use heights::{balanced_page_capacities, opening_credit_reserve_mm, staff_clearance_mm};
use paginate::{Paginator, SystemPlan};

/// Staff height budget of a two-staff system when packing bars by density.
const TWO_STAFF_BASELINE_HEIGHT_MM: f32 = 40.0;
const TWO_STAFF_DENSITY_HEIGHT_MM: f32 = 50.0;

pub fn compute_print_layout(
    score: &Score,
    config: &PrintConfig,
) -> Result<PrintLayoutResult, PrintLayoutError> {
    compute_print_layout_with_rows(score, config, None, None)
}

/// Balance measured pages without adding pages or changing system order. Prefer
/// eliminating a one-system final page when a chain of legal moves permits it;
/// otherwise retain the result minimizing the largest occupied height.
pub(super) fn balanced_measured_capacities(
    heights: &[f32],
    available: f32,
    opening: f32,
    max_count: usize,
) -> Vec<usize> {
    let capacities = |limit: f64| {
        let mut result = Vec::new();
        let mut used = f64::from(opening);
        let mut count = 0;
        for &height in heights {
            let height = f64::from(height);
            if count > 0 && (used + height > limit || count == max_count) {
                result.push(count);
                count = 0;
                used = 0.0;
            }
            if used + height > limit {
                return None;
            }
            count += 1;
            used += height;
        }
        if count > 0 {
            result.push(count);
        }
        Some(result)
    };
    let Some(original) = capacities(f64::from(available)) else {
        return Vec::new();
    };
    if original.len() < 2 {
        return original;
    }
    let mut low = heights.iter().copied().fold(0.0_f32, f32::max) as f64;
    let mut high = f64::from(available);
    for _ in 0..40 {
        let middle = (low + high) / 2.0;
        if capacities(middle).is_some_and(|c| c.len() <= original.len()) {
            high = middle;
        } else {
            low = middle;
        }
    }
    let balanced = capacities((high + 0.0001).min(f64::from(available))).unwrap_or(original);
    rebalance_final_single_system(heights, available, max_count, &balanced).unwrap_or(balanced)
}

/// Move a boundary backward through consecutive two-system pages until a page
/// with a spare system is reached. Apply the whole chain or none of it.
pub(super) fn rebalance_final_single_system(
    heights: &[f32],
    available: f32,
    max_count: usize,
    capacities: &[usize],
) -> Option<Vec<usize>> {
    if capacities.len() < 2 || capacities.last() != Some(&1) {
        return None;
    }
    let mut candidate = capacities.to_vec();
    let mut starts = Vec::with_capacity(candidate.len() + 1);
    starts.push(0_usize);
    for &count in &candidate {
        starts.push(starts.last().copied()? + count);
    }
    for page in (1..candidate.len()).rev() {
        let donor = candidate[page - 1];
        if donor < 2 || candidate[page] >= max_count {
            return None;
        }
        let moved_index = starts[page].checked_sub(1)?;
        let used = heights
            .get(moved_index..starts[page + 1])?
            .iter()
            .map(|&h| f64::from(h))
            .sum::<f64>();
        if used > f64::from(available) {
            return None;
        }
        candidate[page - 1] -= 1;
        candidate[page] += 1;
        starts[page] -= 1;
        if donor > 2 {
            return Some(candidate);
        }
    }
    None
}

pub(super) fn compute_print_layout_with_rows(
    score: &Score,
    config: &PrintConfig,
    measured_rows: Option<Vec<crate::RowLayout>>,
    measured_heights: Option<&[f32]>,
) -> Result<PrintLayoutResult, PrintLayoutError> {
    let layout_score = score_for_part_layout(score, config.part_layout)?;
    let (width_mm, height_mm, configured_system_height_mm) = validate_print_config(config)?;
    let staff_count = layout_score
        .parts
        .iter()
        .map(|part| part.staves.len())
        .sum::<usize>();
    let dense_ensemble = staff_count >= 5
        && config.measures_per_system > 4
        && config.systems_per_page.is_none_or(|systems| systems <= 2)
        && config.system_break_strategy == PrintSystemBreakStrategy::NotationDensity
        && config.system_height_policy == SystemHeightPolicy::StaffAware
        && !score_has_lyrics(&layout_score);
    let staff_clearance_mm = staff_clearance_mm(&layout_score, staff_count, dense_ensemble);
    let scaled_system_height_mm = match config.system_height_policy {
        SystemHeightPolicy::StaffAware => {
            configured_system_height_mm.max(staff_clearance_mm * config.scale)
        }
        SystemHeightPolicy::Fixed => configured_system_height_mm,
    };
    if !scaled_system_height_mm.is_finite() {
        return Err(PrintLayoutError::InvalidSystemHeight);
    }

    let content_width_mm = width_mm
        - config.margin_left_mm
        - config.margin_right_mm
        - config.safe_left_mm
        - config.safe_right_mm;
    let content_height_mm = height_mm
        - config.margin_top_mm
        - config.margin_bottom_mm
        - config.safe_top_mm
        - config.safe_bottom_mm;
    if content_width_mm <= 0.0 || content_height_mm <= 0.0 {
        return Err(PrintLayoutError::NoUsablePageArea);
    }

    if scaled_system_height_mm > content_height_mm {
        return Err(PrintLayoutError::InvalidSystemHeight);
    }
    let first_system_height = measured_heights
        .and_then(|h| h.first())
        .copied()
        .unwrap_or(scaled_system_height_mm);
    let opening_credit_reserve_mm =
        opening_credit_reserve_mm(score, config, content_height_mm, first_system_height);
    let geometric_capacity = (content_height_mm / scaled_system_height_mm).floor() as usize;
    if config
        .systems_per_page
        .is_some_and(|requested| requested.max(1) > geometric_capacity)
    {
        return Err(PrintLayoutError::InvalidSystemHeight);
    }
    let systems_per_page = config.systems_per_page.unwrap_or(geometric_capacity).max(1);
    let first_row_measures = config.first_system_measures.or_else(|| {
        (matches!(config.pickup_policy, PickupPolicy::DetectFirstMeasure)
            && has_first_measure_pickup(&layout_score))
        .then_some(1)
    });
    let mut layout = compute_layout(
        &layout_score,
        &LayoutConfig {
            measures_per_row: config.measures_per_system.max(1),
            first_row_measures,
            ..LayoutConfig::default()
        },
    );
    if config.system_break_strategy == PrintSystemBreakStrategy::NotationDensity {
        layout.rows = print_density_rows(
            &layout_score,
            &layout.vis_slots,
            config.measures_per_system.max(1),
            first_row_measures,
            content_width_mm,
            if staff_count == 2 {
                (scaled_system_height_mm.min(TWO_STAFF_DENSITY_HEIGHT_MM)
                    / TWO_STAFF_BASELINE_HEIGHT_MM)
                    .max(1.0)
            } else {
                1.0
            },
            dense_ensemble,
        );
    }

    let mut keep_together = config.keep_together.clone();
    if matches!(
        config.notation_break_policy,
        NotationBreakPolicy::KeepVoltaTogether
    ) {
        keep_together.extend(volta_ranges(&layout_score));
    }
    let rows = if let Some(rows) = measured_rows {
        rows
    } else {
        apply_keep_together(
            &layout_score,
            layout.rows,
            &keep_together,
            config.measures_per_system.max(1),
        )?
    };
    validate_publication_sections(&layout_score, &config.publication.sections, &keep_together)?;
    validate_publication_spacers(
        &layout_score,
        &config.publication.spacers,
        &keep_together,
        content_height_mm,
        scaled_system_height_mm,
    )?;
    let rows = split_rows_at_measure_starts(
        rows,
        &config
            .publication
            .sections
            .iter()
            .map(|section| section.first_measure)
            .chain(
                config
                    .publication
                    .spacers
                    .iter()
                    .map(|spacer| spacer.before_measure),
            )
            .collect::<Vec<_>>(),
    );
    let first_spacer_mm = rows
        .first()
        .and_then(|row| row.measure_indices.first())
        .map_or(0.0, |measure_index| {
            spacer_height_before_measure(&config.publication.spacers, *measure_index)
        });
    let opening_credit_reserve_mm = opening_credit_reserve_mm
        .min((content_height_mm - scaled_system_height_mm - first_spacer_mm).max(0.0));

    let explicit_page_breaks: Vec<bool> = rows
        .iter()
        .map(|row| {
            row.measure_indices.last().is_some_and(|&measure_index| {
                layout_score
                    .parts
                    .iter()
                    .flat_map(|part| part.staves.iter())
                    .filter_map(|staff| staff.measures.get(measure_index))
                    .any(|measure| measure.page_break)
            })
        })
        .collect();
    let repeat_system_ranges = if matches!(
        config.notation_break_policy,
        NotationBreakPolicy::KeepRepeatsTogether
    ) {
        repeat_system_ranges(&layout_score, &rows)
    } else {
        Vec::new()
    };
    if repeat_system_ranges.iter().any(|(first, last)| {
        last.saturating_sub(*first).saturating_add(1) > systems_per_page
            || measured_heights.is_some_and(|heights| {
                heights[*first..=*last]
                    .iter()
                    .map(|&v| f64::from(v))
                    .sum::<f64>()
                    > f64::from(content_height_mm)
            })
    }) {
        return Err(PrintLayoutError::RepeatRangeExceedsPageCapacity);
    }
    let page_capacities = if matches!(config.final_page_policy, FinalPagePolicy::Balance)
        && systems_per_page > 1
        && repeat_system_ranges.is_empty()
        && !config
            .publication
            .sections
            .iter()
            .any(|section| section.start_on_new_page)
        && config.publication.spacers.is_empty()
    {
        balanced_page_capacities(
            &explicit_page_breaks,
            measured_heights,
            content_height_mm,
            opening_credit_reserve_mm,
            systems_per_page,
        )
    } else {
        Vec::new()
    };

    let paginator = Paginator {
        score,
        layout_score: &layout_score,
        config,
        width_mm,
        height_mm,
        content_width_mm,
        content_height_mm,
    };
    let mut pages = paginator.paginate(
        &rows,
        &layout.spans,
        &SystemPlan {
            default_height_mm: scaled_system_height_mm,
            measured_heights,
            repeat_system_ranges: &repeat_system_ranges,
            page_capacities: &page_capacities,
            systems_per_page,
            opening_credit_reserve_mm,
        },
    )?;
    if config.publication.title_page {
        paginator.prepend_title_page(&mut pages);
    }

    let result = PrintLayoutResult {
        contract_version: PRINT_LAYOUT_CONTRACT_VERSION,
        pages,
    };
    result.validate()?;
    Ok(result)
}

/// Compute print layout for one linked score view without mutating the canonical score.
///
/// The view selects its source parts and may override measures per system plus explicit
/// system/page boundaries. The result describes the projected view; callers that need
/// canonical note addresses can pass it to
/// [`PrintLayoutResult::export_page_render_trees_for_view`] together with the source score.
pub fn compute_print_layout_for_view(
    score: &Score,
    config: &PrintConfig,
    view_id: &str,
) -> Result<PrintLayoutResult, PrintLayoutError> {
    let view = score
        .views
        .iter()
        .find(|view| view.id == view_id)
        .ok_or(PrintLayoutError::InvalidView)?;
    let mut view_config = config.clone();
    if let Some(measures_per_row) = view.layout.measures_per_row {
        view_config.measures_per_system = measures_per_row;
    }

    let mut projected = score
        .resolve_view(view_id)
        .map_err(|_| PrintLayoutError::InvalidView)?;
    for (indices, is_page_break) in [
        (&view.layout.system_breaks, false),
        (&view.layout.page_breaks, true),
    ] {
        for &measure_index in indices {
            let mut found = false;
            for part in &mut projected.parts {
                for staff in &mut part.staves {
                    if let Some(measure) = staff.measures.get_mut(measure_index) {
                        found = true;
                        if is_page_break {
                            measure.page_break = true;
                        } else {
                            measure.system_break = true;
                        }
                    }
                }
            }
            if !found {
                return Err(PrintLayoutError::InvalidView);
            }
        }
    }
    compute_print_layout(&projected, &view_config)
}
