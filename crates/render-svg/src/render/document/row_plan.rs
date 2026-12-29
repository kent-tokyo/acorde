use super::*;

/// A meter written inside a system.
pub(super) type InlineMeter = (TimeSignature, Option<TimeSymbol>);

/// The geometry of one system, decided before anything in it is drawn.
pub(super) struct RowPlan<'a> {
    pub(super) row: &'a acorde_layout::RowLayout,
    pub(super) row_idx: usize,
    pub(super) row_top_y: f32,
    pub(super) left_margin_u: f32,
    pub(super) row_content_width: f32,
    pub(super) staff_states: Vec<EffectiveState>,
    pub(super) row_staff_visible: Vec<bool>,
    pub(super) draw_time: bool,
    pub(super) previous_keys: Vec<i8>,
    pub(super) header_width_u: f32,
    pub(super) inline_keys: Vec<Vec<Option<(i8, i8)>>>,
    pub(super) inline_key_widths_u: Vec<f32>,
    pub(super) inline_meters: Vec<Vec<Option<InlineMeter>>>,
    pub(super) inline_meter_widths_u: Vec<f32>,
    pub(super) courtesy_clefs: Vec<Option<Clef>>,
    pub(super) courtesy_clef_width_u: f32,
    pub(super) courtesy_keys: Vec<Option<(i8, i8)>>,
    pub(super) courtesy_key_width_u: f32,
    pub(super) measure_widths: Vec<f32>,
    pub(super) staff_y: Vec<f32>,
    pub(super) staff_line_ranges: Vec<(f32, f32)>,
}

/// Room before the notes of the bar in column `col` under which its first syllable may
/// reach back: the system header opening the system, inline signatures after.
pub(super) fn lyric_room_u(
    col: usize,
    header_width_u: f32,
    inline_meter_widths_u: &[f32],
    inline_key_widths_u: &[f32],
) -> f32 {
    if col == 0 {
        header_width_u
    } else {
        inline_meter_widths_u[col] + inline_key_widths_u[col]
    }
}

/// Measure and place system `row_idx`: header and measure widths, inline signature changes,
/// courtesy clefs and the height of every staff.
pub(super) fn plan_row<'a>(
    ctx: &RenderContext<'_>,
    row_idx: usize,
    row: &'a acorde_layout::RowLayout,
) -> Result<RowPlan<'a>, RenderError> {
    let RenderContext {
        score,
        layout,
        print_placement,
        space,
        ref staff_refs,
        ref mandatory,
        ref courtesy,
        ref measured_row_start_left_u,
        left_margin_u,
        staff_gaps,
        staff_gap,
        ref staff_heights_u,
        content_width,
        ..
    } = *ctx;
    let row_top_y = ctx.row_tops[row_idx];
    let row_start_extra_u = measured_row_start_left_u.as_ref().map_or(0.0, |margins| {
        margins.row_start_extra_u(row.measure_indices[0])
    });
    let left_margin_u = left_margin_u
        + row_start_extra_u
        + print_placement.map_or(0.0, |placement| {
            placement.row_left_offsets_px[row_idx] / space
        });
    let row_content_width = content_width
        * print_placement.map_or(1.0, |placement| placement.row_width_factors[row_idx])
        - row_start_extra_u * space;

    // Effective clef/key/time per staff as of this row's first measure.
    let row_start_measure = row.measure_indices[0];
    let mut staff_states: Vec<EffectiveState> = Vec::with_capacity(staff_refs.len());
    for &(pi, si) in staff_refs {
        staff_states.push(effective_state(score, pi, si, row_start_measure)?);
    }
    // A cutaway staff keeps its vertical slot to preserve cross-staff coordinates, but
    // deliberately has no visual system representation when that system contains only
    // implicit rests. This lets hosts use stable addresses while still producing the
    // conventional empty-staff cutaway.
    let row_staff_visible: Vec<bool> = staff_refs
        .iter()
        .map(|&(pi, si)| {
            let staff = &score.parts[pi].staves[si];
            !staff.presentation.cutaway
                || staff_has_visible_content(staff, &row.measure_indices)
                || condensed_opening_kept(&row.measure_indices)
        })
        .collect();

    // Header (clef + key + time) width — same for every staff of this system, keyed off
    // the tallest header among the staves so measures still line up across staves.
    let draw_time = row_idx == 0
        || staff_refs.iter().enumerate().any(|(si_idx, &(pi, si))| {
            row_staff_visible[si_idx] && meter_changes_at(score, pi, si, row_start_measure)
        });
    let previous_keys: Vec<i8> = staff_refs
        .iter()
        .enumerate()
        .map(|(i, &(pi, si))| {
            if row_start_measure == 0 {
                staff_states[i].key_fifths
            } else {
                effective_state(score, pi, si, row_start_measure - 1)
                    .map(|s| s.key_fifths)
                    .unwrap_or(staff_states[i].key_fifths)
            }
        })
        .collect();
    let header_width_u = staff_states
        .iter()
        .enumerate()
        .map(|(i, s)| {
            header_width_u(
                &s.clef,
                s.key_fifths,
                if draw_time { Some(&s.time_sig) } else { None },
                s.time_symbol,
            ) + cancellation_count(previous_keys[i], s.key_fifths) as f32 * key_signature_step_u(0)
        })
        .fold(0.0_f32, f32::max)
        + header_repeat_gap_u(
            staff_refs
                .iter()
                .filter_map(|&(pi, si)| score.parts[pi].staves[si].measures.get(row_start_measure)),
        );

    // Reserve a shared column before the notes whenever a staff changes meter inside
    // this system. All staves use the widest changed signature so their notes stay aligned.
    let mut running_times: Vec<(TimeSignature, Option<TimeSymbol>)> = staff_states
        .iter()
        .map(|state| (state.time_sig.clone(), state.time_symbol))
        .collect();
    let mut running_hidden: Vec<bool> = staff_states.iter().map(|s| s.time_sig_hidden).collect();
    let mut running_keys: Vec<i8> = staff_states.iter().map(|s| s.key_fifths).collect();
    let mut inline_keys = vec![vec![None; staff_refs.len()]; row.measure_indices.len()];
    let mut inline_key_widths_u = vec![0.0_f32; row.measure_indices.len()];
    let mut inline_meters = vec![vec![None; staff_refs.len()]; row.measure_indices.len()];
    let mut inline_meter_widths_u = vec![0.0_f32; row.measure_indices.len()];
    for (col, &measure_idx) in row.measure_indices.iter().enumerate().skip(1) {
        for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
            let measure = &score.parts[pi].staves[si].measures[measure_idx];
            if let Some(key) = &measure.key_sig {
                let old = running_keys[si_idx];
                if old != key.fifths && row_staff_visible[si_idx] {
                    inline_keys[col][si_idx] = Some((old, key.fifths));
                    let width = cancellation_count(old, key.fifths) as f32
                        * key_signature_step_u(0)
                        + key.fifths.unsigned_abs().min(7) as f32
                            * key_signature_step_u(key.fifths.signum())
                        + 0.4;
                    inline_key_widths_u[col] = inline_key_widths_u[col].max(width);
                }
                running_keys[si_idx] = key.fifths;
            }
            if measure.time_sig.is_some() || measure.time_symbol.is_some() {
                let time = measure
                    .time_sig
                    .as_ref()
                    .unwrap_or(&running_times[si_idx].0);
                let symbol = measure.time_symbol;
                if row_staff_visible[si_idx]
                    && !measure.time_sig_hidden
                    && (*time != running_times[si_idx].0
                        || symbol != running_times[si_idx].1
                        || running_hidden[si_idx])
                {
                    inline_meter_widths_u[col] =
                        inline_meter_widths_u[col].max(time_signature_width_u(time, symbol) + 0.4);
                    inline_meters[col][si_idx] = Some((time.clone(), symbol));
                }
                running_times[si_idx] = (time.clone(), symbol);
                running_hidden[si_idx] = measure.time_sig_hidden;
            }
        }
    }

    let measure_area_width = row_content_width - header_width_u * space;
    if !measure_area_width.is_finite() || measure_area_width <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "content-aware margins and notation header leave no usable measure width"
                .into(),
        });
    }
    // A printed system that ends before a clef change shows the new clef, small,
    // before its last barline, as engraved music does (Rachmaninoff, Corelli
    // Variations, a v58 print holdout failure). The bar before a clef change
    // reserves its room in measured spacing.
    let mut courtesy_clefs: Vec<Option<Clef>> = vec![None; staff_refs.len()];
    let mut courtesy_clef_width_u = 0.0_f32;
    let mut courtesy_keys = vec![None; staff_refs.len()];
    let mut courtesy_key_width_u = 0.0_f32;
    if measured_print_active()
        && print_placement.is_some()
        && layout.rows.get(row_idx + 1).is_some()
        && let Some(&last) = row.measure_indices.last()
    {
        for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
            if row_staff_visible[si_idx] {
                courtesy_clefs[si_idx] =
                    courtesy_clef_after(&score.parts[pi].staves[si], last).cloned();
                courtesy_keys[si_idx] = courtesy_key_after(score, pi, si, last);
            }
        }
        if courtesy_clefs.iter().any(Option::is_some) {
            courtesy_clef_width_u = courtesy_clef_reserve_u(score, last);
        }
        if courtesy_keys.iter().any(Option::is_some) {
            courtesy_key_width_u = courtesy_key_reserve_u(score, last);
        }
    }
    let rhythmic_area_width = measure_area_width
        - (inline_meter_widths_u.iter().sum::<f32>() + inline_key_widths_u.iter().sum::<f32>())
            * space;
    if rhythmic_area_width <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "inline time signatures leave no usable measure width".into(),
        });
    }
    let beats: Vec<f64> = row
        .measure_indices
        .iter()
        .map(|&m| measure_total_beats(score, &staff_refs[0], m))
        .collect();
    let total_beats: f64 = beats.iter().sum::<f64>().max(1e-6);
    // Physical print rows can contain bars with the same duration but very different
    // amounts of notation. Give dense bars more of the fixed row width while retaining
    // a rhythmic share (especially for pickups). Screen SVG spacing is unchanged.
    let width_weights: Vec<f64> = if print_placement.is_some() {
        let density: Vec<f64> = row
            .measure_indices
            .iter()
            .map(|&measure| notation_density_units(score, measure) as f64)
            .collect();
        let total_density = density.iter().sum::<f64>().max(1.0);
        beats
            .iter()
            .zip(&density)
            .map(|(beat, demand)| 0.4 * beat / total_beats + 0.6 * demand / total_density)
            .collect()
    } else {
        beats.iter().map(|beat| beat / total_beats).collect()
    };
    // Every measure keeps at least one staff space; the space those minimums take is
    // removed from the others instead of overflowing the row (a very short bar next to
    // long ones previously failed the whole render).
    // On print pages a measure also keeps room for its syllables side by side.
    let minimum_widths: Vec<f32> = row
        .measure_indices
        .iter()
        .map(|&measure| {
            if print_placement.is_some() {
                (print_lyric_demand_u(score, measure) * space).max(space)
            } else {
                space
            }
        })
        .collect();
    // Lyric minimums that exceed the whole row shrink in proportion, keeping one staff space.
    let total_minimum: f32 = minimum_widths.iter().sum();
    let minimum_widths: Vec<f32> = if total_minimum <= rhythmic_area_width {
        minimum_widths
    } else {
        minimum_widths
            .iter()
            .map(|minimum| (minimum * rhythmic_area_width / total_minimum).max(space))
            .collect()
    };
    let minimum_widths = if minimum_widths.iter().sum::<f32>() <= rhythmic_area_width {
        minimum_widths
    } else {
        vec![space; minimum_widths.len()]
    };
    let mut rhythmic_widths: Vec<f32> = width_weights
        .iter()
        .zip(&minimum_widths)
        .map(|(weight, minimum)| (rhythmic_area_width * *weight as f32).max(*minimum))
        .collect();
    for _ in 0..rhythmic_widths.len() {
        let clamped: Vec<bool> = minimum_widths
            .iter()
            .zip(&rhythmic_widths)
            .map(|(minimum, width)| *width <= minimum + f32::EPSILON)
            .collect();
        let fixed: f32 = clamped
            .iter()
            .zip(&minimum_widths)
            .filter(|(c, _)| **c)
            .map(|(_, minimum)| minimum)
            .sum();
        let free_weight: f64 = width_weights
            .iter()
            .zip(&clamped)
            .filter(|(_, c)| !**c)
            .map(|(weight, _)| *weight)
            .sum();
        let free_width = rhythmic_area_width - fixed;
        if free_weight <= 0.0 || free_width <= 0.0 {
            break;
        }
        let next: Vec<f32> = width_weights
            .iter()
            .zip(&clamped)
            .zip(&minimum_widths)
            .map(|((weight, c), minimum)| {
                if *c {
                    *minimum
                } else {
                    (free_width * (*weight / free_weight) as f32).max(*minimum)
                }
            })
            .collect();
        if next == rhythmic_widths {
            break;
        }
        rhythmic_widths = next;
    }
    let lyric_room_u = |col: usize| {
        lyric_room_u(
            col,
            header_width_u,
            &inline_meter_widths_u,
            &inline_key_widths_u,
        )
    };
    if measured_print_active() {
        let measured = row
            .measure_indices
            .iter()
            .enumerate()
            .map(|(col, &measure)| {
                let spacing = measured_measure_spacing_with_room_u(
                    score,
                    measure,
                    mandatory,
                    courtesy,
                    lyric_room_u(col),
                );
                acorde_layout::MeasuredSpacing {
                    minimum_mm: spacing.minimum_mm * space,
                    preferred_mm: spacing.preferred_mm * space,
                }
            })
            .collect::<Vec<_>>();
        rhythmic_widths = acorde_layout::allocate_measured_widths(&measured, rhythmic_area_width)
            .map_err(|error| RenderError::InvalidOptions {
            reason: error.to_string(),
        })?;
    }
    let measure_widths: Vec<f32> = rhythmic_widths
        .iter()
        .zip(&inline_meter_widths_u)
        .zip(&inline_key_widths_u)
        .map(|((rhythm, meter), key)| rhythm + (meter + key) * space)
        .collect();
    let allocated_measure_width: f32 = measure_widths.iter().sum();
    // Proportional widths sum to the area up to f32 rounding, which grows with the width in
    // pixels; f32::EPSILON alone rejected ordinary rows (for example a four-part Guitar Pro
    // score at the default 900 px width). Only a real overflow from the one-space minimum
    // should fail.
    let rounding_tolerance = measure_area_width * 1e-4 + 1e-3;
    if !allocated_measure_width.is_finite()
        || allocated_measure_width > measure_area_width + rounding_tolerance
    {
        return Err(RenderError::InvalidOptions {
            reason: "minimum measure widths exceed the available system width".into(),
        });
    }

    let mut staff_y: Vec<f32> = Vec::with_capacity(staff_refs.len());
    {
        let mut y = row_top_y;
        for (index, &staff_height) in staff_heights_u.iter().enumerate() {
            staff_y.push(y);
            let gap = print_placement
                .and_then(|p| p.row_staff_gaps_u)
                .and_then(|rows| rows.get(row_idx))
                .map(Vec::as_slice)
                .or(staff_gaps)
                .and_then(|gaps| gaps.get(index))
                .copied()
                .unwrap_or(staff_gap);
            // A staff a condensed system leaves out gives up its slot.
            let staff_height = if condense_empty_staves() && !row_staff_visible[index] {
                0.0
            } else {
                staff_height
            };
            y += (staff_height + gap) * space;
        }
    }
    // The actual staff-line bounds are also the repeat-dot bounds. Keep one
    // entry per staff so cutaway systems can split or join their barlines.
    let staff_line_ranges: Vec<(f32, f32)> = staff_refs
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let bottom = staff_y[index] + staff_heights_u[index] * space;
            let top = bottom
                - f32::from(
                    staff_line_count(&score.parts[staff_refs[index].0].staves[staff_refs[index].1])
                        .saturating_sub(1),
                ) * score.parts[staff_refs[index].0].staves[staff_refs[index].1]
                    .presentation
                    .line_distance
                    * space;
            (top, bottom)
        })
        .collect();

    Ok(RowPlan {
        row,
        row_idx,
        row_top_y,
        left_margin_u,
        row_content_width,
        staff_states,
        row_staff_visible,
        draw_time,
        previous_keys,
        header_width_u,
        inline_keys,
        inline_key_widths_u,
        inline_meters,
        inline_meter_widths_u,
        courtesy_clefs,
        courtesy_clef_width_u,
        courtesy_keys,
        courtesy_key_width_u,
        measure_widths,
        staff_y,
        staff_line_ranges,
    })
}

/// Record the staff bottoms and lyric baselines of a planned system.
pub(super) fn record_row_baselines(
    ctx: &RenderContext<'_>,
    plan: &RowPlan<'_>,
    state: &mut RenderState<'_>,
) {
    let RenderContext {
        score,
        print_placement,
        space,
        ref staff_refs,
        ref staff_heights_u,
        ref upper_lyric_offsets,
        ..
    } = *ctx;
    let row_idx = plan.row_idx;
    let staff_y = &plan.staff_y;
    let RenderState {
        staff_bottoms,
        staff_lyric_baselines,
        lyric_baselines,
        upper_lyric_baselines,
        ..
    } = state;
    for (i, &(part, staff)) in staff_refs.iter().enumerate() {
        staff_bottoms.insert(
            (part, staff, row_idx),
            staff_y[i] + staff_heights_u[i] * space,
        );
        let relative = print_placement
            .and_then(|p| p.row_lyric_baselines_u)
            .and_then(|rows| rows.get(row_idx))
            .and_then(|row| row.get(i))
            .copied()
            .unwrap_or_else(|| {
                *staff_lyric_baselines
                    .entry((part, staff))
                    .or_insert_with(|| {
                        staff_lyric_baseline_u(
                            &score.parts[part].staves[staff],
                            score.settings.key_signature.fifths,
                        )
                        .0
                    })
            });
        lyric_baselines.insert(
            (part, staff, row_idx),
            staff_y[i] + (staff_heights_u[i] + relative) * space,
        );
        let top = staff_y[i]
            + (staff_heights_u[i]
                - f32::from(staff_line_count(&score.parts[part].staves[staff]).saturating_sub(1))
                    * score.parts[part].staves[staff].presentation.line_distance)
                * space;
        upper_lyric_baselines.insert((part, staff, row_idx), top - upper_lyric_offsets[i] * space);
    }
}
