use super::*;

/// Compute physical page and system placement without rendering or host integration.
/// Physical measurements supplied by a renderer, indexed by physical measure.
/// Widths exclude the system header but include any inline signatures and end padding.
/// Heights and widths already include the desired content scale.
#[derive(Debug, Clone, Serialize)]
pub struct PrintMeasurements {
    pub measures: Vec<crate::MeasuredSpacing>,
    pub headers_mm: Vec<f32>,
    pub system_height_mm: f32,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MeasuredPrintError {
    #[error("invalid print configuration: {0}")]
    Layout(#[from] PrintLayoutError),
    #[error("measured system spacing failed: {0}")]
    Spacing(#[from] crate::SpacingError),
    #[error(
        "system measurements must cover every physical measure once, with legal breaks and positive finite heights"
    )]
    SystemMeasurements,
}

/// Repaginate already selected systems with their measured physical heights.
/// This retains semantic/publication layout ownership in this crate; renderers
/// supply measurements and do not adjust page coordinates themselves.
pub fn paginate_measured_systems(
    score: &Score,
    config: &PrintConfig,
    rows: &[crate::RowLayout],
    heights_mm: &[f32],
) -> Result<PrintLayoutResult, MeasuredPrintError> {
    let layout_score = score_for_part_layout(score, config.part_layout)?;
    validate_print_config(config)?;
    if rows.len() != heights_mm.len()
        || heights_mm.is_empty()
        || heights_mm.iter().any(|h| !h.is_finite() || *h <= 0.0)
    {
        return Err(MeasuredPrintError::SystemMeasurements);
    }
    let mut indices = compute_layout(&layout_score, &LayoutConfig::default()).vis_slots;
    indices.dedup();
    if rows
        .iter()
        .flat_map(|r| r.measure_indices.iter().copied())
        .collect::<Vec<_>>()
        != indices
        || rows.iter().enumerate().any(|(row, r)| {
            let capacity = if row == 0 {
                config
                    .first_system_measures
                    .or_else(|| {
                        (config.pickup_policy == PickupPolicy::DetectFirstMeasure
                            && has_first_measure_pickup(&layout_score))
                        .then_some(1)
                    })
                    .unwrap_or(config.measures_per_system)
                    .max(1)
            } else {
                config.measures_per_system.max(1)
            };
            let columns = r
                .measure_indices
                .iter()
                .map(|&index| {
                    layout_score
                        .parts
                        .first()
                        .and_then(|p| p.staves.first())
                        .and_then(|s| s.measures.get(index))
                        .map_or(1, |m| usize::from(m.multi_rest_count.unwrap_or(1).max(1)))
                })
                .sum::<usize>();
            r.measure_indices.is_empty() || (r.measure_indices.len() > 1 && columns > capacity)
        })
    {
        return Err(MeasuredPrintError::SystemMeasurements);
    }
    let mut ranges = config.keep_together.clone();
    if config.notation_break_policy == NotationBreakPolicy::KeepVoltaTogether {
        ranges.extend(volta_ranges(&layout_score));
    }
    apply_keep_together(
        &layout_score,
        rows.to_vec(),
        &ranges,
        config.measures_per_system.max(1),
    )?;
    for row in rows {
        if row
            .measure_indices
            .iter()
            .take(row.measure_indices.len().saturating_sub(1))
            .any(|&index| {
                layout_score
                    .parts
                    .iter()
                    .flat_map(|p| &p.staves)
                    .filter_map(|s| s.measures.get(index))
                    .any(|m| m.system_break || m.page_break)
            })
        {
            return Err(MeasuredPrintError::SystemMeasurements);
        }
        if config
            .publication
            .sections
            .iter()
            .map(|s| s.first_measure)
            .chain(config.publication.spacers.iter().map(|s| s.before_measure))
            .any(|start| row.measure_indices.iter().skip(1).any(|&i| i == start))
        {
            return Err(MeasuredPrintError::SystemMeasurements);
        }
    }
    if ranges.iter().any(|range| {
        !rows.iter().any(|row| {
            row.measure_indices.contains(&range.first_measure)
                && row.measure_indices.contains(&range.last_measure)
        })
    }) {
        return Err(MeasuredPrintError::SystemMeasurements);
    }
    let mut measured_config = config.clone();
    measured_config.system_height_mm =
        heights_mm.iter().copied().fold(f32::INFINITY, f32::min) / config.scale;
    measured_config.system_height_policy = SystemHeightPolicy::Fixed;
    compute_print_layout_with_rows(
        score,
        &measured_config,
        Some(rows.to_vec()),
        Some(heights_mm),
    )
    .map_err(Into::into)
}

/// Choose breaks from physical measurements before paginating. Hard authored breaks,
/// keep-together ranges and publication boundaries retain their normal meaning.
/// Impossible widths return an error; the minimums are never scaled down.
pub fn compute_measured_print_layout(
    score: &Score,
    config: &PrintConfig,
    measurements: &PrintMeasurements,
) -> Result<PrintLayoutResult, MeasuredPrintError> {
    let rows = break_measured_print_systems(score, config, measurements)?;
    let mut measured_config = config.clone();
    measured_config.system_height_mm = measurements.system_height_mm / config.scale;
    measured_config.system_height_policy = SystemHeightPolicy::Fixed;
    compute_print_layout_with_rows(score, &measured_config, Some(rows), None).map_err(Into::into)
}

/// Select measured systems before their individual heights are known. Renderers can
/// measure each selected row and then call `paginate_measured_systems`, avoiding a
/// provisional whole-score maximum that may never occur in any actual system.
pub fn break_measured_print_systems(
    score: &Score,
    config: &PrintConfig,
    measurements: &PrintMeasurements,
) -> Result<Vec<crate::RowLayout>, MeasuredPrintError> {
    break_measured_print_systems_with(score, config, measurements, false)
}

/// Like [`break_measured_print_systems`], but when the fewest systems would squeeze
/// their lines while the pages they need have room for more, let the lines relax into
/// the systems that `measurements.system_height_mm` suggests those pages hold. The
/// estimate can be wrong; a caller that paginates should keep these breaks only when
/// they need no more pages than the fewest systems.
pub fn break_measured_print_systems_relaxed(
    score: &Score,
    config: &PrintConfig,
    measurements: &PrintMeasurements,
) -> Result<Vec<crate::RowLayout>, MeasuredPrintError> {
    break_measured_print_systems_with(score, config, measurements, true)
}

pub(super) fn break_measured_print_systems_with(
    score: &Score,
    config: &PrintConfig,
    measurements: &PrintMeasurements,
    relax: bool,
) -> Result<Vec<crate::RowLayout>, MeasuredPrintError> {
    use crate::{BreakConstraint, SpacingError};
    let layout_score = score_for_part_layout(score, config.part_layout)?;
    let (page_width, page_height, _) = validate_print_config(config)?;
    let content_width = page_width
        - config.margin_left_mm
        - config.margin_right_mm
        - config.safe_left_mm
        - config.safe_right_mm;
    let content_height = page_height
        - config.margin_top_mm
        - config.margin_bottom_mm
        - config.safe_top_mm
        - config.safe_bottom_mm;
    let logical = compute_layout(&layout_score, &LayoutConfig::default());
    let mut indices = logical.vis_slots;
    indices.dedup();
    let measure_count = indices.last().map_or(0, |index| index + 1);
    if measurements.measures.len() != measure_count
        || measurements.headers_mm.len() != measure_count
    {
        return Err(SpacingError::MeasurementCount.into());
    }
    let mut ranges = config.keep_together.clone();
    if config.notation_break_policy == NotationBreakPolicy::KeepVoltaTogether {
        ranges.extend(volta_ranges(&layout_score));
    }
    // Reuse the public contract checks without imposing its fixed-count row choices.
    apply_keep_together(
        &layout_score,
        logical.rows,
        &ranges,
        config.measures_per_system.max(1),
    )?;
    validate_publication_sections(&layout_score, &config.publication.sections, &ranges)?;
    validate_publication_spacers(
        &layout_score,
        &config.publication.spacers,
        &ranges,
        content_height,
        0.0,
    )?;
    let mut constraints = vec![BreakConstraint::Allowed; indices.len()];
    for (column, &index) in indices.iter().enumerate() {
        let bar_break = layout_score
            .parts
            .iter()
            .flat_map(|part| &part.staves)
            .filter_map(|staff| staff.measures.get(index))
            .any(|bar| bar.page_break || bar.system_break);
        if bar_break {
            constraints[column] = BreakConstraint::Required;
        }
        if ranges
            .iter()
            .any(|r| r.first_measure <= index && index < r.last_measure)
        {
            constraints[column] = BreakConstraint::Forbidden;
        }
    }
    for start in config
        .publication
        .sections
        .iter()
        .map(|s| s.first_measure)
        .chain(config.publication.spacers.iter().map(|s| s.before_measure))
    {
        if let Some(column) = indices.iter().position(|index| *index == start)
            && column > 0
        {
            constraints[column - 1] = BreakConstraint::Required;
        }
    }
    let first_capacity = config.first_system_measures.or_else(|| {
        (config.pickup_policy == PickupPolicy::DetectFirstMeasure
            && has_first_measure_pickup(&layout_score))
        .then_some(1)
    });
    let columns: Vec<_> = indices
        .iter()
        .map(|&index| {
            layout_score
                .parts
                .first()
                .and_then(|p| p.staves.first())
                .and_then(|s| s.measures.get(index))
                .map_or(1, |m| usize::from(m.multi_rest_count.unwrap_or(1).max(1)))
        })
        .collect();
    let widths = indices
        .iter()
        .map(|&i| measurements.measures[i])
        .collect::<Vec<_>>();
    let headers = indices
        .iter()
        .map(|&i| measurements.headers_mm[i])
        .collect::<Vec<_>>();
    let solve = |line_penalty| {
        crate::spacing::break_measured_systems_with_columns(
            &widths,
            &headers,
            &constraints,
            content_width,
            content_width,
            config.measures_per_system.max(1),
            first_capacity.unwrap_or(config.measures_per_system).max(1),
            &columns,
            line_penalty,
        )
    };
    let mut systems = solve(None)?;
    // The fewest systems can squeeze every line to its ink minimum while the last page
    // stays mostly empty. Estimate how many systems the same number of pages holds and
    // let the lines relax into that many, so spacing improves without adding a page.
    let fill = 0.85 * f64::from(content_height);
    let system_height = f64::from(measurements.system_height_mm);
    if relax && system_height > 0.0 && fill > system_height {
        let fewest = systems.len();
        let pages = (fewest as f64 * system_height / fill).ceil().max(1.0);
        let budget = ((pages * fill / system_height).floor() as usize).saturating_sub(1);
        if budget > fewest {
            let (mut low, mut high) = (0.0_f64, 64.0_f64);
            let mut best = None;
            for _ in 0..24 {
                let penalty = (low + high) / 2.0;
                let candidate = solve(Some(penalty))?;
                if candidate.len() <= budget {
                    best = Some(candidate);
                    high = penalty;
                } else {
                    low = penalty;
                }
            }
            if let Some(best) = best {
                systems = best;
            }
        }
    }
    let rows = systems
        .iter()
        .map(|system| crate::RowLayout {
            measure_indices: indices[system.start..system.end].to_vec(),
        })
        .collect();
    Ok(rows)
}
