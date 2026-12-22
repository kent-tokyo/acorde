use super::*;

pub(crate) fn build_svg(
    score: &Score,
    layout: &LayoutResult,
    options: &SvgRenderOptions,
) -> Result<String, RenderError> {
    build_svg_with_config(score, layout, &SvgRenderConfig::new(options.clone()))
}

pub(crate) fn build_svg_with_config(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
) -> Result<String, RenderError> {
    build_svg_with_metadata_config(score, layout, config).map(|(svg, _)| svg)
}

pub(crate) fn build_svg_with_metadata(
    score: &Score,
    layout: &LayoutResult,
    options: &SvgRenderOptions,
) -> Result<(String, RenderMetadata), RenderError> {
    build_svg_with_metadata_config(score, layout, &SvgRenderConfig::new(options.clone()))
}

pub(crate) fn build_svg_with_metadata_config(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
) -> Result<(String, RenderMetadata), RenderError> {
    build_svg_with_metadata_placement(score, layout, config, None, None)
}

pub(crate) fn build_svg_with_metadata_placement(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
    print_placement: Option<&PrintRowPlacement<'_>>,
    lyric_space_after: Option<&mut [f32]>,
) -> Result<(String, RenderMetadata), RenderError> {
    let (svg, metadata) = build_svg_inner(
        score,
        layout,
        config,
        print_placement,
        lyric_space_after,
        true,
    )?;
    Ok((svg, metadata.ok_or(RenderError::EmptyScore)?))
}

/// The notation of `score` as the inside of the score group, without the enclosing
/// `<svg>` and `<g class="acorde-score">` elements and without the render metadata,
/// which print pages, cut from this body, do not use.
pub(crate) fn build_print_svg_body(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
    print_placement: Option<&PrintRowPlacement<'_>>,
    lyric_space_after: Option<&mut [f32]>,
) -> Result<String, RenderError> {
    Ok(build_svg_inner(
        score,
        layout,
        config,
        print_placement,
        lyric_space_after,
        false,
    )?
    .0)
}

/// With `document`, the whole SVG document and its render metadata; otherwise only the
/// body of the score group.
pub(super) fn build_svg_inner(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
    print_placement: Option<&PrintRowPlacement<'_>>,
    mut lyric_space_after: Option<&mut [f32]>,
    document: bool,
) -> Result<(String, Option<RenderMetadata>), RenderError> {
    let options: &SvgRenderOptions = config;
    // Spans authored only as typed spanners are drawn from their endpoint notes' flags.
    let materialized = score.with_legacy_spanner_flags();
    let score: &Score = &materialized;
    let space = options.staff_size;
    if !options.width.is_finite() || options.width <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "width must be finite and positive".into(),
        });
    }
    if !space.is_finite() || space <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "staff_size must be finite and positive".into(),
        });
    }
    if !config.staff_gap().is_finite() || config.staff_gap() <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "staff_gap must be finite and positive".into(),
        });
    }
    if !config.measure_text_scale().is_finite() || config.measure_text_scale() <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "measure_text_scale must be finite and positive".into(),
        });
    }
    let music_font = config.glyph_source().smufl_family();
    if music_font.is_some_and(|family| {
        family.trim().is_empty()
            || family.len() > 256
            || family
                .chars()
                .any(|c| !crate::is_valid_xml_char(c) || c.is_control())
    }) {
        return Err(RenderError::InvalidOptions {
            reason: "SMuFL font family must be non-empty printable text of at most 256 bytes"
                .into(),
        });
    }
    let _music_font = smufl::scope(music_font);
    let _beat_grids = PartBeatGridScope::new();
    if options.measures_per_system == 0 {
        return Err(RenderError::InvalidOptions {
            reason: "measures_per_system must be positive".into(),
        });
    }
    let staff_refs = collect_staff_refs(score);
    if staff_refs.is_empty() {
        return Err(RenderError::EmptyScore);
    }
    validate_inputs(score, layout, &staff_refs)?;
    // Fail fast on any staff whose base clef this renderer cannot position.
    for &(pi, si) in &staff_refs {
        geometry::clef_bottom_line(&score.parts[pi].staves[si].clef)?;
    }

    let mandatory: HashMap<AccKey, i8> = layout
        .accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let courtesy: HashMap<AccKey, i8> = layout
        .courtesy_accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let (top_margin_u, bottom_margin_u) = content_margins(score, layout, &staff_refs);
    let row_edges = RowEdges::from_layout(layout);
    // Measured print reserves only the shared margin on every system; a measure
    // that needs more room when it starts a system indents only that system, so
    // one offset direction no longer narrows the whole score.
    let measured_row_start_left_u = measured_print_active()
        .then(|| measured_row_start_margins_u(score, &staff_refs, &mandatory, &courtesy));
    let (left_margin_u, right_margin_u) = match &measured_row_start_left_u {
        Some(margins) => (margins.left_u, margins.right_u),
        None => {
            content_horizontal_margins(score, &staff_refs, &mandatory, &courtesy, Some(&row_edges))
        }
    };

    let staff_gaps = config.staff_gaps();
    if let Some(gaps) = staff_gaps
        && (gaps.len() != staff_refs.len().saturating_sub(1)
            || gaps.iter().any(|gap| !gap.is_finite() || *gap <= 0.0))
    {
        return Err(RenderError::InvalidOptions {
            reason: "staff_gaps must contain one positive finite value per staff pair".into(),
        });
    }
    let staff_gap = if staff_gaps.is_some() {
        config.staff_gap()
    } else {
        required_hairpin_staff_gap(score, layout, config.staff_gap())
    };
    let staff_heights_u: Vec<f32> = staff_refs
        .iter()
        .map(|&(part, staff)| staff_height_u(score, part, staff))
        .collect();
    let system_height_u: f32 = staff_heights_u.iter().sum::<f32>()
        + staff_gaps.map_or(
            staff_refs.len().saturating_sub(1) as f32 * staff_gap,
            |gaps| gaps.iter().sum::<f32>(),
        );

    let content_width = options.width - (left_margin_u + right_margin_u) * space;
    if !content_width.is_finite() || content_width <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "content-aware margins leave no usable SVG width".into(),
        });
    }
    let calculated_height = top_margin_u * space
        + layout.rows.len().max(1) as f32 * system_height_u * space
        + layout.rows.len().saturating_sub(1) as f32 * SYSTEM_GAP_U * space
        + bottom_margin_u * space;
    let total_height = if let Some(placement) = print_placement {
        if placement.row_tops_px.len() != layout.rows.len()
            || placement.row_width_factors.len() != layout.rows.len()
            || placement.row_left_offsets_px.len() != layout.rows.len()
            || placement
                .row_left_offsets_px
                .iter()
                // Measured print may hang the shared side margin into the page margin.
                .any(|x| !x.is_finite() || *x < -left_margin_u * space - 1e-3)
            || placement.row_staff_gaps_u.is_some_and(|rows| {
                rows.len() != layout.rows.len()
                    || rows.iter().any(|gaps| {
                        gaps.len() != staff_refs.len().saturating_sub(1)
                            || gaps.iter().any(|gap| {
                                !gap.is_finite()
                                    || *gap < 0.0
                                    || (*gap == 0.0 && !condense_empty_staves())
                            })
                    })
            })
            || placement.row_lyric_baselines_u.is_some_and(|rows| {
                rows.len() != layout.rows.len()
                    || rows.iter().any(|baselines| {
                        baselines.len() != staff_refs.len()
                            || baselines.iter().any(|value| !value.is_finite())
                    })
            })
            || !placement.canvas_height_px.is_finite()
            || placement.canvas_height_px <= 0.0
            || placement
                .row_tops_px
                .iter()
                .any(|top| !top.is_finite() || *top < 0.0)
            || placement
                .row_width_factors
                .iter()
                .any(|factor| !factor.is_finite() || *factor <= 0.0 || *factor > 1.0)
        {
            return Err(RenderError::InvalidOptions {
                reason: "print row positions and canvas height must be finite and valid".into(),
            });
        }
        placement.canvas_height_px
    } else {
        calculated_height
    };

    let mut body = String::new();
    let mut note_points = NotePoints::default();
    let mut beam_tip_points: NoteTipMap = NoteTipMap::default();
    let mut staff_bottoms: HashMap<(usize, usize, usize), f32> = HashMap::new();
    // A staff's lyric baseline is a whole-staff measurement, so compute it once rather
    // than once per row; per-row recomputation made rendering quadratic in measures.
    let mut staff_lyric_baselines: HashMap<(usize, usize), f32> = HashMap::new();
    let mut measure_lefts: HashMap<(usize, usize), f32> = HashMap::new();
    let ottava_shifts = ottava_display_shifts(score);
    let mut resolved_annotation_obstacles = Vec::new();
    let mut row_extents = vec![(0.0, 0.0); layout.rows.len()];
    let mut row_edges = vec![(0.0, 0.0); layout.rows.len()];
    let mut lyric_baselines = HashMap::new();
    let mut upper_lyric_baselines = HashMap::new();
    let upper_lyric_offsets: Vec<f32> = staff_refs
        .iter()
        .map(|&(part, staff)| staff_upper_lyric_baseline_u(&score.parts[part], staff))
        .collect();
    // A volta (1st/2nd ending) still open at the end of a system, by ending number.
    let mut open_volta: Option<u8> = None;
    // Whether that open ending is unprinted (`print-object="no"`).
    let mut open_volta_hidden = false;

    let row_tops: Vec<f32> = (0..layout.rows.len())
        .map(|row_idx| {
            print_placement.map_or_else(
                || top_margin_u * space + row_idx as f32 * (system_height_u + SYSTEM_GAP_U) * space,
                |placement| placement.row_tops_px[row_idx],
            )
        })
        .collect();
    for (row_idx, row) in layout.rows.iter().enumerate() {
        if row.measure_indices.is_empty() {
            continue;
        }
        let row_top_y = row_tops[row_idx];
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

        row_edges[row_idx] = (
            left_margin_u * space,
            left_margin_u * space + row_content_width,
        );

        // Effective clef/key/time per staff as of this row's first measure.
        let row_start_measure = row.measure_indices[0];
        let mut staff_states: Vec<EffectiveState> = Vec::with_capacity(staff_refs.len());
        for &(pi, si) in &staff_refs {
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
                ) + cancellation_count(previous_keys[i], s.key_fifths) as f32
                    * key_signature_step_u(0)
            })
            .fold(0.0_f32, f32::max);

        // Reserve a shared column before the notes whenever a staff changes meter inside
        // this system. All staves use the widest changed signature so their notes stay aligned.
        let mut running_times: Vec<(TimeSignature, Option<TimeSymbol>)> = staff_states
            .iter()
            .map(|state| (state.time_sig.clone(), state.time_symbol))
            .collect();
        let mut running_hidden: Vec<bool> =
            staff_states.iter().map(|s| s.time_sig_hidden).collect();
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
                        inline_meter_widths_u[col] = inline_meter_widths_u[col]
                            .max(time_signature_width_u(time, symbol) + 0.4);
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
        if measured_print_active()
            && print_placement.is_some()
            && layout.rows.get(row_idx + 1).is_some()
            && let Some(&last) = row.measure_indices.last()
        {
            for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
                if row_staff_visible[si_idx] {
                    courtesy_clefs[si_idx] =
                        courtesy_clef_after(&score.parts[pi].staves[si], last).cloned();
                }
            }
            if courtesy_clefs.iter().any(Option::is_some) {
                courtesy_clef_width_u = courtesy_clef_reserve_u(score, last);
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
        // Room before a bar's notes under which its first syllable may reach back: the
        // system header opening the row, inline signatures after.
        let lyric_room_u = |col: usize| {
            if col == 0 {
                header_width_u
            } else {
                inline_meter_widths_u[col] + inline_key_widths_u[col]
            }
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
                        &mandatory,
                        &courtesy,
                        lyric_room_u(col),
                    );
                    acorde_layout::MeasuredSpacing {
                        minimum_mm: spacing.minimum_mm * space,
                        preferred_mm: spacing.preferred_mm * space,
                    }
                })
                .collect::<Vec<_>>();
            rhythmic_widths =
                acorde_layout::allocate_measured_widths(&measured, rhythmic_area_width).map_err(
                    |error| RenderError::InvalidOptions {
                        reason: error.to_string(),
                    },
                )?;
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
                    - f32::from(
                        staff_line_count(&score.parts[part].staves[staff]).saturating_sub(1),
                    ) * score.parts[part].staves[staff].presentation.line_distance)
                    * space;
            upper_lyric_baselines
                .insert((part, staff, row_idx), top - upper_lyric_offsets[i] * space);
        }
        let system_top_y = row_top_y;
        // The actual staff-line bounds are also the repeat-dot bounds. Keep one
        // entry per staff so cutaway systems can split or join their barlines.
        let staff_line_ranges: Vec<(f32, f32)> = staff_refs
            .iter()
            .enumerate()
            .map(|(index, _)| {
                let bottom = staff_y[index] + staff_heights_u[index] * space;
                let top = bottom
                    - f32::from(
                        staff_line_count(
                            &score.parts[staff_refs[index].0].staves[staff_refs[index].1],
                        )
                        .saturating_sub(1),
                    ) * score.parts[staff_refs[index].0].staves[staff_refs[index].1]
                        .presentation
                        .line_distance
                        * space;
                (top, bottom)
            })
            .collect();

        // Staff lines + headers for every staff in the system.
        for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
            if !row_staff_visible[si_idx] {
                continue;
            }
            let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
            if options.interactive {
                let _ = write!(
                    body,
                    r#"<g class="acorde-staff-group" data-acorde-kind="staff-group" data-part="{}" data-staff="{}" data-row="{}">"#,
                    pi, si, row_idx
                );
            }
            write_staff_lines(
                &mut body,
                left_margin_u * space,
                left_margin_u * space + row_content_width,
                bottom_y,
                space,
                staff_line_count(&score.parts[pi].staves[si]),
                score.parts[pi].staves[si].presentation.line_distance,
            );
            let state = &staff_states[si_idx];
            let mut hx = left_margin_u * space;
            if let Some(tab) = score.parts[pi].staves[si].tablature.as_ref() {
                // Tablature staves carry a TAB clef and no key signature, as in MuseScore and
                // alphaTab; the key's space stays reserved so columns align across staves.
                hx += write_tab_clef(&mut body, hx, bottom_y, space, tab.lines);
                hx += HEADER_GAP_U * space;
            } else {
                hx += write_clef(&mut body, &state.clef, hx, bottom_y, space)?;
                hx += HEADER_GAP_U * space;
                hx += write_key_cancellations(
                    &mut body,
                    &state.clef,
                    previous_keys[si_idx],
                    state.key_fifths,
                    hx,
                    bottom_y,
                    space,
                );
                hx += write_key_signature(
                    &mut body,
                    &state.clef,
                    state.key_fifths,
                    hx,
                    bottom_y,
                    space,
                )?;
            }
            hx += HEADER_GAP_U * space;
            if draw_time && !state.time_sig_hidden {
                write_time_signature(
                    &mut body,
                    &state.time_sig,
                    state.time_symbol,
                    hx,
                    bottom_y,
                    space,
                );
            }
            if options.interactive {
                body.push_str("</g>");
            }
            let _ = (pi, si); // staff-scoped state only; part/staff used below for data-* attrs
        }
        // A system of more than one staff opens with one line joining all of them, whether
        // or not its parts are grouped; without it the staves of one system read as separate
        // systems.
        let visible_ranges: Vec<(f32, f32)> = staff_line_ranges
            .iter()
            .zip(&row_staff_visible)
            .filter_map(|(range, &visible)| visible.then_some(*range))
            .collect();
        if let (true, Some(first), Some(last)) = (
            visible_ranges.len() > 1,
            visible_ranges.first(),
            visible_ranges.last(),
        ) {
            let _ = write!(
                body,
                r#"<line class="acorde-system-barline" x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="black" stroke-width="{sw}"/>"#,
                x = f(left_margin_u * space),
                y1 = f(first.0),
                y2 = f(last.1),
                sw = f(0.09 * space)
            );
        }
        if !score.part_groups.is_empty()
            || score
                .parts
                .iter()
                .any(|part| !part.staff_groups.is_empty() || implicit_piano_brace(part))
        {
            render_part_groups(
                &mut body,
                score,
                &staff_refs,
                &staff_y,
                &staff_heights_u,
                &row_staff_visible,
                row_idx,
                left_margin_u,
                space,
            );
        }

        // Measures. A clef change inside the row is drawn small at the start of its bar, and the
        // bar's notes are placed against the new clef.
        let mut row_clefs: Vec<Clef> = staff_states
            .iter()
            .map(|state| state.clef.clone())
            .collect();
        let mut mx = left_margin_u * space + header_width_u * space;
        row_extents[row_idx].0 = mx;
        // Where the current system's volta segment starts, with its number if it opens there,
        // and the finished segments (start, end, number, closing hook).
        let mut volta_start: Option<(f32, Option<u8>)> = None;
        let mut volta_segments: Vec<(f32, f32, Option<u8>, bool)> = Vec::new();
        let mut previous_barline_clefs: Vec<Option<Clef>> = vec![None; staff_refs.len()];
        for (col, &measure_idx) in row.measure_indices.iter().enumerate() {
            let mwidth = measure_widths[col];
            // Inside a measured print system, a clef change at the next barline is
            // drawn before it, as engraved music does, in the room the bar reserves for
            // a courtesy clef; the next bar then needs no clef lead of its own.
            let barline_clefs: Vec<Option<Clef>> = if col + 1 == row.measure_indices.len() {
                courtesy_clefs.clone()
            } else if measured_print_active() && print_placement.is_some() {
                staff_refs
                    .iter()
                    .enumerate()
                    .map(|(si_idx, &(pi, si))| {
                        let staff = &score.parts[pi].staves[si];
                        (row_staff_visible[si_idx] && staff.tablature_at(measure_idx + 1).is_none())
                            .then(|| courtesy_clef_after(staff, measure_idx).cloned())
                            .flatten()
                    })
                    .collect()
            } else {
                vec![None; staff_refs.len()]
            };
            // The bar's notes stop short of a clef before its barline.
            let notes_width = if col + 1 == row.measure_indices.len() {
                mwidth - courtesy_clef_width_u * space
            } else if barline_clefs.iter().any(Option::is_some) {
                mwidth - courtesy_clef_reserve_u(score, measure_idx) * space
            } else {
                mwidth
            };
            measure_lefts.insert((row_idx, measure_idx), mx);
            let saved_clefs = row_clefs.clone();
            let body_checkpoint = body.len();
            let obstacle_checkpoint = resolved_annotation_obstacles.len();
            let mut shared_alignment = true;
            loop {
                let mut text_clear = true;
                let mut deferred_texts = Vec::new();
                for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
                    if !row_staff_visible[si_idx] {
                        continue;
                    }
                    let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
                    let staff_ref = &score.parts[pi].staves[si];
                    let mut clef_lead_u = 0.0;
                    if col > 0
                        && staff_ref.tablature_at(measure_idx).is_none()
                        && let Some(change) = staff_ref.measures[measure_idx].clef.as_ref()
                        && *change != row_clefs[si_idx]
                        && previous_barline_clefs[si_idx].as_ref() == Some(change)
                    {
                        row_clefs[si_idx] = change.clone();
                    } else if col > 0
                        && staff_ref.tablature_at(measure_idx).is_none()
                        && let Some(change) = staff_ref.measures[measure_idx].clef.as_ref()
                        && *change != row_clefs[si_idx]
                    {
                        geometry::clef_bottom_line(change)?;
                        let clef_x = mx + 0.4 * space;
                        let mut glyph = String::new();
                        let width = write_clef(&mut glyph, change, clef_x, bottom_y, space)?;
                        let _ = write!(
                            body,
                            r#"<g class="acorde-clef-change" transform="translate({x} {y}) scale(0.75) translate({nx} {ny})">{glyph}</g>"#,
                            x = f(clef_x),
                            y = f(bottom_y),
                            nx = f(-clef_x),
                            ny = f(-bottom_y)
                        );
                        clef_lead_u = 0.4 + width / space * 0.75;
                        row_clefs[si_idx] = change.clone();
                    }
                    if let Some((old, new)) = inline_keys[col][si_idx] {
                        let key_x = mx + (clef_lead_u + 0.4) * space;
                        let width = write_key_cancellations(
                            &mut body,
                            &row_clefs[si_idx],
                            old,
                            new,
                            key_x,
                            bottom_y,
                            space,
                        );
                        write_key_signature(
                            &mut body,
                            &row_clefs[si_idx],
                            new,
                            key_x + width,
                            bottom_y,
                            space,
                        )?;
                    }
                    if let Some((time, symbol)) = inline_meters[col][si_idx].as_ref() {
                        let time_x = mx + (clef_lead_u + inline_key_widths_u[col] + 0.4) * space;
                        let _ = write!(
                            body,
                            r#"<g class="acorde-time-sig-change" data-part="{pi}" data-staff="{si}" data-measure="{measure_idx}">"#
                        );
                        write_time_signature(&mut body, time, *symbol, time_x, bottom_y, space);
                        body.push_str("</g>");
                    }
                    let clef = &row_clefs[si_idx];
                    // Where this part's other staves sit, for notes written across to them,
                    // and the clefs those notes read there: the staff's clef at this bar's
                    // start, then its changes inside the bar. `row_clefs` cannot say: a
                    // staff drawn later has not applied this bar's clef change yet, and one
                    // drawn earlier has already moved on to its last mid-bar clef.
                    let mut cross_frames: HashMap<usize, CrossFrame> = HashMap::new();
                    for (other_idx, &(other_pi, other_si)) in staff_refs.iter().enumerate() {
                        let other_measure = score.parts[other_pi].staves[other_si]
                            .measures
                            .get(measure_idx);
                        let other_clef = other_measure
                            .and_then(|m| m.clef.as_ref())
                            .filter(|_| col > 0)
                            .unwrap_or(&saved_clefs[other_idx]);
                        if other_pi == pi
                            && other_si != si
                            && row_staff_visible[other_idx]
                            && let Ok(bottom_line) = geometry::clef_bottom_line(other_clef)
                        {
                            let changes = other_measure
                                .map(|m| {
                                    m.mid_clefs
                                        .iter()
                                        .filter_map(|change| {
                                            Some((
                                                change.offset.beats()?,
                                                geometry::clef_bottom_line(&change.clef).ok()?,
                                            ))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            cross_frames.insert(
                                other_si,
                                CrossFrame {
                                    bottom_line,
                                    changes,
                                    bottom_y: staff_y[other_idx]
                                        + staff_heights_u[other_idx] * space,
                                },
                            );
                        }
                    }
                    let mut measure_body = String::new();
                    render_measure(
                        &mut measure_body,
                        score,
                        layout,
                        pi,
                        si,
                        measure_idx,
                        row_idx,
                        col > 0,
                        clef,
                        mx,
                        bottom_y,
                        notes_width,
                        clef_lead_u + inline_meter_widths_u[col] + inline_key_widths_u[col],
                        lyric_room_u(col),
                        &cross_frames,
                        space,
                        if print_placement.is_some() {
                            print_lyric_font_size_u().max(12.0 / space)
                        } else {
                            LYRIC_FONT_SIZE_U
                        },
                        if print_placement.is_some() {
                            PRINT_LYRIC_CHAR_WIDTH_U
                        } else {
                            LYRIC_CHAR_WIDTH_U
                        },
                        lyric_baselines.get(&(pi, si, row_idx)).copied(),
                        upper_lyric_baselines.get(&(pi, si, row_idx)).copied(),
                        &lyric_baselines,
                        &upper_lyric_baselines,
                        // Print chord names share the 3.24 mm expression-text floor.
                        if print_placement.is_some() {
                            annotation_font_size_u().max(1.8)
                        } else {
                            annotation_font_size_u()
                        },
                        options.interactive,
                        &mandatory,
                        &courtesy,
                        &mut note_points,
                        &mut beam_tip_points,
                        &mut resolved_annotation_obstacles,
                        &mut deferred_texts,
                        shared_alignment,
                        &ottava_shifts,
                    )?;
                    if let Some(gap) = lyric_space_after
                        .as_deref_mut()
                        .and_then(|g| g.get_mut(si_idx))
                        && let Some(text) = deferred_texts.last()
                    {
                        // Collision resolution can move a syllable below its nominal verse line.
                        for lyric in text
                            .semantic_placements
                            .iter()
                            .filter(|p| p.resource_key.starts_with("lyric:"))
                        {
                            let bottom =
                                lyric.y_mm + lyric.metrics.top_mm + lyric.metrics.height_mm;
                            *gap = gap.max((bottom - bottom_y) / space + 0.5);
                        }
                    }
                    deferred_texts
                        .last_mut()
                        .expect("each measure queues its text")
                        .measure_body = measure_body;
                    if staff_ref.tablature_at(measure_idx).is_none()
                        && let Some(change) = staff_ref.measures[measure_idx].mid_clefs.last()
                    {
                        row_clefs[si_idx] = change.clef.clone();
                    }
                }
                // Notes on every staff must be placed before inter-staff text collision checks.
                let row_end_x = deferred_texts
                    .iter()
                    .map(|text| text.x + text.width)
                    .fold(f32::NEG_INFINITY, f32::max);
                let _row_end = RowTextEndScope::new(row_end_x);
                for text in deferred_texts {
                    let mut neighbor_heads = Vec::new();
                    for &(pi, si) in &staff_refs {
                        let Some(measure) = score.parts[pi].staves[si].measures.get(text.measure)
                        else {
                            continue;
                        };
                        for (vi, voice) in measure.voices.iter().enumerate() {
                            for (ni, note) in voice.iter().enumerate() {
                                let Some(&(head_x, head_y, stem_up, row)) =
                                    note_points.get(&(pi, si, text.measure, vi, ni))
                                else {
                                    continue;
                                };
                                if row != text.row || note.is_rest {
                                    continue;
                                }
                                let positions: Vec<_> = note
                                    .pitches
                                    .iter()
                                    .map(|pitch| {
                                        geometry::staff_position(&pitch.step, pitch.octave, 0)
                                    })
                                    .collect();
                                let reference = if stem_up {
                                    positions.iter().min()
                                } else {
                                    positions.iter().max()
                                };
                                if let Some(reference) = reference {
                                    let offsets = chord_notehead_offsets(&positions, stem_up);
                                    for (position, offset) in positions.iter().zip(offsets) {
                                        neighbor_heads.push((
                                            head_x + offset * space,
                                            head_y
                                                - ((*position - *reference) as f32 * 0.5) * space,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    body.push_str(
                        text.measure_body
                            .strip_suffix("</g>")
                            .expect("measure group closes"),
                    );
                    let measure = &score.parts[text.part].staves[text.staff].measures[text.measure];
                    let above_escape = if shared_alignment
                        && print_placement.is_none()
                        && layout.rows.len() == 1
                        && row.measure_indices.len() == 1
                        && score.parts.len() == 1
                        && score.parts[0].staves.len() == 1
                        && score.parts[text.part].staves[text.staff]
                            .tablature_at(text.measure)
                            .is_none()
                        && simple_above_text_escape(score, measure)
                        && text.semantic_placements.is_empty()
                    {
                        let top = neighbor_heads
                            .iter()
                            .map(|&(_, y)| y)
                            .chain(beam_tip_points.iter().filter_map(|(&(p, s, m, _, _), &y)| {
                                (p == text.part && s == text.staff && m == text.measure)
                                    .then_some(y)
                            }))
                            .fold(
                                text.bottom_y
                                    - staff_height_u(score, text.part, text.staff) * space,
                                f32::min,
                            );
                        Some((top - 2.0 * space, options.width))
                    } else {
                        None
                    };
                    text_clear &= render_measure_text(
                        &mut body,
                        &score.parts[text.part].staves[text.staff].measures[text.measure],
                        text.part,
                        text.staff,
                        text.measure,
                        text.total_beats,
                        text.content_x0,
                        text.x,
                        text.bottom_y,
                        text.width,
                        space,
                        options.interactive,
                        config.measure_text_scale(),
                        &note_points,
                        &text.semantic_placements,
                        &neighbor_heads,
                        above_escape,
                        &placed_slur_curves(
                            score,
                            layout,
                            &note_points,
                            &beam_tip_points,
                            text.measure,
                            text.x + text.width,
                            space,
                        ),
                        default_expression_below(score, text.part, text.staff, measure),
                    )?;
                    body.push_str("</g>");
                }
                if text_clear || !shared_alignment {
                    break;
                }
                // If an aligned attempt has no usable lane, restore the previous
                // conservative spacing instead of introducing a new collision.
                body.truncate(body_checkpoint);
                resolved_annotation_obstacles.truncate(obstacle_checkpoint);
                row_clefs.clone_from(&saved_clefs);
                note_points.remove_measure(measure_idx);
                beam_tip_points.retain(|&(_, _, measure, _, _), _| measure != measure_idx);
                shared_alignment = false;
            }
            let bar_x = mx + mwidth;
            {
                for (si_idx, change) in barline_clefs.iter().enumerate() {
                    let Some(change) = change else { continue };
                    let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
                    let clef_x = mx + notes_width + 0.3 * space;
                    let mut glyph = String::new();
                    write_clef(&mut glyph, change, clef_x, bottom_y, space)?;
                    let _ = write!(
                        body,
                        r#"<g class="acorde-clef-change acorde-courtesy-clef" transform="translate({x} {y}) scale(0.75) translate({nx} {ny})">{glyph}</g>"#,
                        x = f(clef_x),
                        y = f(bottom_y),
                        nx = f(-clef_x),
                        ny = f(-bottom_y)
                    );
                }
            }
            previous_barline_clefs = barline_clefs;
            let measure =
                &score.parts[staff_refs[0].0].staves[staff_refs[0].1].measures[measure_idx];
            write_grouped_barlines(
                &mut body,
                score,
                &staff_refs,
                &row_staff_visible,
                &staff_line_ranges,
                measure_idx,
                false,
                bar_x,
                space,
            )?;
            // A bar's own left barline (a forward repeat) is drawn over the previous bar's
            // right one inside a system too, not only at its start.
            write_grouped_barlines(
                &mut body,
                score,
                &staff_refs,
                &row_staff_visible,
                &staff_line_ranges,
                measure_idx,
                true,
                mx,
                space,
            )?;
            // Bar number at the start of every system after the first.
            if col == 0 && row_idx > 0 {
                let label = measure.number.max(1).to_string();
                let measured = measured_print_active();
                let beside = measured && left_margin_u > annotation_text_width_u(&label) + 1.0;
                let number_x = (left_margin_u - if beside { 0.45 } else { 0.0 }) * space;
                let number_y = system_top_y - if measured && !beside { 3.5 } else { 1.2 } * space;
                let _ = write!(
                    body,
                    r#"<text class="acorde-measure-number" data-part="{}" data-staff="{}" data-measure="{}" x="{}" y="{}" text-anchor="{}" font-family="serif" font-style="italic" font-size="{}">{label}</text>"#,
                    staff_refs[0].0,
                    staff_refs[0].1,
                    measure_idx,
                    f(number_x),
                    f(number_y),
                    if beside { "end" } else { "start" },
                    f(if measured { 1.5 * space } else { 1.2 * space })
                );
            }
            // Volta brackets over the top staff: opened with their number, closed with a
            // hook at an ending's last bar, carried unlabelled into the next system. Drawn
            // once the system's notes are placed, clear of the highest of them.
            let begins = measure
                .volta
                .as_ref()
                .filter(|volta| matches!(volta.kind.as_str(), "begin" | "begin_end"));
            if let Some(volta) = begins {
                open_volta = Some(volta.number);
                open_volta_hidden = measure.volta_hidden;
                volta_start =
                    (!open_volta_hidden).then_some((mx + 0.2 * space, Some(volta.number)));
            } else if col == 0 && open_volta.is_some() && !open_volta_hidden {
                volta_start = Some((mx, None));
            }
            // An ending whose source never stops it closes at the repeat that sends the
            // music back (Grandval, "Les clochettes": a first ending left open ran
            // over every later system to the end of the song).
            let ends = measure
                .volta
                .as_ref()
                .is_some_and(|volta| matches!(volta.kind.as_str(), "end" | "begin_end"))
                || (open_volta.is_some()
                    && matches!(
                        measure.barline_right,
                        acorde_core::Barline::RepeatEnd | acorde_core::Barline::RepeatBoth
                    ));
            if ends && volta_start.is_none() {
                open_volta = None;
                open_volta_hidden = false;
            }
            let row_ends = col + 1 == row.measure_indices.len();
            if let Some((start_x, label)) = volta_start
                && (ends || row_ends)
            {
                volta_segments.push((start_x, mx + mwidth - 0.2 * space, label, ends));
                volta_start = None;
                if ends {
                    open_volta = None;
                }
            }
            mx += mwidth;
        }
        row_extents[row_idx].1 = mx;
        if let Some(&(top_part, top_staff)) = staff_refs.first() {
            for (start_x, end_x, label, closes) in volta_segments {
                // Clear the top staff's notes under the bracket (their anchors plus a stem).
                let highest_note = note_points
                    .iter()
                    .filter(|(key, point)| {
                        key.0 == top_part
                            && key.1 == top_staff
                            && point.3 == row_idx
                            && point.0 >= start_x - space
                            && point.0 <= end_x + space
                    })
                    .map(|(_, point)| point.1 - 3.8 * space)
                    .fold(f32::INFINITY, f32::min);
                let y = (system_top_y - 2.4 * space).min(highest_note);
                let hook = 1.8 * space;
                let mut d = if label.is_some() {
                    format!("M {} {} L {} {}", f(start_x), f(y + hook), f(start_x), f(y))
                } else {
                    format!("M {} {}", f(start_x), f(y))
                };
                let _ = write!(d, " L {} {}", f(end_x), f(y));
                if closes {
                    let _ = write!(d, " L {} {}", f(end_x), f(y + hook));
                }
                let _ = write!(
                    body,
                    r#"<path class="acorde-volta" d="{d}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(0.1 * space)
                );
                if let Some(number) = label {
                    let _ = write!(
                        body,
                        r#"<text class="acorde-volta-number" x="{}" y="{}" font-family="serif" font-size="{}">{number}.</text>"#,
                        f(start_x + 0.3 * space),
                        f(y + 1.3 * space),
                        f(if measured_print_active() {
                            1.5 * space
                        } else {
                            1.3 * space
                        })
                    );
                }
            }
        }
    }

    if measured_print_active() {
        render_grouped_arpeggios(&mut body, score, &note_points, space);
    }
    #[cfg(feature = "font-metrics")]
    if measured_print_active() {
        crate::lyric_connections::render(
            &mut body,
            score,
            &note_points,
            &resolved_annotation_obstacles,
            &row_extents,
            &lyric_baselines,
            &upper_lyric_baselines,
            space,
        );
    }
    if !measured_print_active() {
        render_cross_measure_lyric_hyphens(
            &mut body,
            score,
            &note_points,
            &resolved_annotation_obstacles,
            space,
        );
        render_lyric_extenders(
            &mut body,
            score,
            &note_points,
            &resolved_annotation_obstacles,
            space,
            if print_placement.is_some() {
                PRINT_LYRIC_CHAR_WIDTH_U
            } else {
                LYRIC_CHAR_WIDTH_U
            },
        );
    }
    render_cross_measure_tab_technique_connections(
        &mut body,
        score,
        &note_points,
        &row_edges,
        space,
        &resolved_annotation_obstacles,
    );
    render_all_spans(
        &mut body,
        score,
        layout,
        &note_points,
        &beam_tip_points,
        &row_tops,
        &staff_bottoms,
        &measure_lefts,
        &row_edges,
        space,
        options.interactive,
        &resolved_annotation_obstacles,
    );

    if !document {
        return Ok((body, None));
    }
    let svg = format_svg(score, layout, &body, options.width, total_height);
    let metadata = build_render_metadata(
        score,
        &staff_refs,
        note_points.into_map(),
        space,
        options.width,
        total_height,
    );
    Ok((svg, Some(metadata)))
}
