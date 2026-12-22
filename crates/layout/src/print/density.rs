use super::*;

/// Build rows from score-relative notation demand. The 90th percentile of the established
/// four-measure systems sets a budget for this score; physical page width and
/// staff size scale it.
/// A single measure may exceed the budget, but never causes data loss or a layout error.
pub(super) fn print_density_rows(
    score: &Score,
    vis_slots: &[usize],
    max_columns: usize,
    first_row_limit: Option<usize>,
    content_width_mm: f32,
    print_size_factor: f32,
    dense_ensemble: bool,
) -> Vec<RowLayout> {
    if vis_slots.is_empty() {
        return vec![RowLayout {
            measure_indices: Vec::new(),
        }];
    }

    let mut baseline_costs = build_rows(score, vis_slots, 4, None)
        .iter()
        .map(|row| {
            row.measure_indices
                .iter()
                .map(|&measure| notation_density_units(score, measure))
                .sum::<usize>()
        })
        .collect::<Vec<_>>();
    baseline_costs.sort_unstable();
    let percentile_index = (baseline_costs.len() * 9 - 1) / 10;
    let four_measure_budget =
        ((baseline_costs[percentile_index] as f32 * content_width_mm / 182.0 / print_size_factor)
            .round()
            .max(3.0)) as usize;
    // The raised column cap permits a six-bar-equivalent budget for a large
    // lyric-free ensemble. Reserve the four-bar baseline for the first row's
    // clefs and part labels.
    let budget = if dense_ensemble {
        four_measure_budget.saturating_mul(3) / 2
    } else {
        four_measure_budget
    };
    // Ordinary first rows reserve 15% for clefs, key, and meter. A dense
    // ensemble keeps the original four-bar budget for that first row.
    let first_row_budget = if dense_ensemble {
        four_measure_budget
    } else {
        ((budget as f32 * 0.85).round().max(3.0)) as usize
    };

    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut row_columns = 0usize;
    let mut row_cost = 0usize;
    let mut spans = Vec::<(usize, usize)>::new();
    for &measure in vis_slots {
        if let Some((last, columns)) = spans.last_mut()
            && *last == measure
        {
            *columns += 1;
        } else {
            spans.push((measure, 1));
        }
    }
    for (measure, columns) in spans {
        let cost = notation_density_units(score, measure).max(columns * 3);
        let limit = if rows.is_empty() {
            first_row_limit.unwrap_or(max_columns).max(1)
        } else {
            max_columns
        };
        let row_budget = if rows.is_empty() {
            first_row_budget
        } else {
            budget
        };
        if !row.is_empty()
            && (row_columns.saturating_add(columns) > limit
                || row_cost.saturating_add(cost) > row_budget)
        {
            rows.push(RowLayout {
                measure_indices: std::mem::take(&mut row),
            });
            row_columns = 0;
            row_cost = 0;
        }
        row.push(measure);
        row_columns = row_columns.saturating_add(columns);
        row_cost = row_cost.saturating_add(cost);
        if score
            .parts
            .iter()
            .flat_map(|part| &part.staves)
            .filter_map(|staff| staff.measures.get(measure))
            .any(|measure| measure.system_break || measure.page_break)
        {
            rows.push(RowLayout {
                measure_indices: std::mem::take(&mut row),
            });
            row_columns = 0;
            row_cost = 0;
        }
    }
    if !row.is_empty() {
        rows.push(RowLayout {
            measure_indices: row,
        });
    }
    rows
}
