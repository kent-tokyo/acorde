use super::*;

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
    // A two-staff grand staff needs enough physical height for readable notes.
    // The previous 40 mm reservation made dense piano systems fit four bars by
    // shrinking the staff; the density budget below tracks the notation portion
    // of the height, not the additional lane reserved for below-staff words.
    const TWO_STAFF_BASELINE_HEIGHT_MM: f32 = 40.0;
    const TWO_STAFF_MIN_HEIGHT_MM: f32 = 50.0;
    const TWO_STAFF_DENSITY_HEIGHT_MM: f32 = 50.0;
    let grand_staff_has_below_text = layout_score.parts.len() == 1
        && layout_score.parts[0].staves.len() == 2
        && layout_score.parts[0].staves[0]
            .measures
            .iter()
            .any(|measure| {
                measure.texts.iter().any(|text| {
                    text.placement
                        .as_deref()
                        .is_some_and(|placement| placement.eq_ignore_ascii_case("below"))
                })
            });
    let staff_clearance_mm = if staff_count <= 1 {
        0.0
    } else {
        // Three-staff voice/piano systems need a larger physical lane. Large
        // lyric-free ensembles get it only when a raised column cap can pack
        // fewer systems; otherwise the extra height can add pages.
        let gap_mm = if staff_count == 3 {
            24.0
        } else if dense_ensemble {
            21.0
        } else {
            16.0
        };
        (24.0 + staff_count.saturating_sub(1) as f32 * gap_mm).max(if staff_count == 2 {
            TWO_STAFF_MIN_HEIGHT_MM
                + if grand_staff_has_below_text {
                    10.0
                } else {
                    0.0
                }
        } else {
            0.0
        })
    };
    let has_multiple_lyric_verses =
        layout_score
            .parts
            .iter()
            .flat_map(|part| &part.staves)
            .any(|staff| {
                staff
                    .measures
                    .iter()
                    .flat_map(|measure| &measure.voices)
                    .flatten()
                    .any(|note| !note.additional_lyrics.is_empty())
            });
    // A second lyric lane needs room below its staff. Keep the page reservation in
    // step with the print SVG's wider staff gap so notation size does not shrink.
    let staff_clearance_mm =
        staff_clearance_mm + if has_multiple_lyric_verses { 16.0 } else { 0.0 };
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
    // A first-page work title plus movement/composer needs a real print lane above
    // the opening system. Keep the reservation in the layout so page SVGs and PDF
    // use the same physical coordinates, and leave room for one full system.
    let has_opening_credits = !config.publication.title_page
        && !score.metadata.display_title().trim().is_empty()
        && (!score.metadata.display_subtitle().trim().is_empty()
            || !score.metadata.composer.trim().is_empty()
            || score.metadata.display_title().lines().count() > 1);
    let first_system_height = measured_heights
        .and_then(|h| h.first())
        .copied()
        .unwrap_or(scaled_system_height_mm);
    // A composer line without a work title still needs its own lane: printed
    // at the opening system's top, it would sit in the paper's unprintable edge.
    let composer_only_credit = !config.publication.title_page
        && score.metadata.display_title().trim().is_empty()
        && !score.metadata.composer.trim().is_empty();
    let opening_credit_reserve_mm = if composer_only_credit {
        8.0_f32.min((content_height_mm - first_system_height).max(0.0))
    } else if has_opening_credits {
        let title_extra = score
            .metadata
            .display_title()
            .lines()
            .count()
            .saturating_sub(1) as f32
            * 6.0;
        let subtitle_extra = score
            .metadata
            .display_subtitle()
            .lines()
            .count()
            .saturating_sub(1) as f32
            * 5.0;
        let dedication_extra = score
            .metadata
            .print_dedication
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count() as f32
            * 4.5;
        (16.0 + title_extra + subtitle_extra + dedication_extra)
            .min((content_height_mm - first_system_height).max(0.0))
    } else {
        0.0
    };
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
        // A forced page break ends a balancing segment. Distribute each
        // segment independently so no system crosses an authored boundary.
        let mut capacities = Vec::new();
        let mut start = 0;
        for end in 1..=rows.len() {
            if end != rows.len() && !explicit_page_breaks[end - 1] {
                continue;
            }
            let count = end - start;
            if let Some(heights) = measured_heights {
                let opening = if start == 0 {
                    opening_credit_reserve_mm
                } else {
                    0.0
                };
                let segment = balanced_measured_capacities(
                    &heights[start..end],
                    content_height_mm,
                    opening,
                    systems_per_page,
                );
                if segment.is_empty() {
                    capacities.clear();
                    break;
                }
                capacities.extend(segment);
            } else {
                let page_count = count.div_ceil(systems_per_page);
                let base = count / page_count;
                let remainder = count % page_count;
                capacities
                    .extend((0..page_count).map(|index| base + usize::from(index < remainder)));
            }
            start = end;
        }
        capacities
    } else {
        Vec::new()
    };

    let mut pages = Vec::new();
    let mut page_systems = Vec::new();
    let mut page_used_height_mm = opening_credit_reserve_mm;
    let mut page_index = 0;
    for (system_index, row) in rows.iter().enumerate() {
        let scaled_system_height_mm = measured_heights
            .and_then(|h| h.get(system_index))
            .copied()
            .unwrap_or(scaled_system_height_mm);
        if scaled_system_height_mm > content_height_mm {
            return Err(PrintLayoutError::InvalidSystemHeight);
        }
        let repeat_starts_here = repeat_system_ranges
            .iter()
            .any(|(first, _)| *first == system_index);
        let section_starts_on_new_page =
            row.measure_indices.first().is_some_and(|measure_index| {
                config.publication.sections.iter().any(|section| {
                    section.first_measure == *measure_index && section.start_on_new_page
                })
            });
        let spacer_height_mm = row.measure_indices.first().map_or(0.0, |measure_index| {
            spacer_height_before_measure(&config.publication.spacers, *measure_index)
        });
        let spacer_requires_new_page = !page_systems.is_empty()
            && page_used_height_mm + spacer_height_mm + scaled_system_height_mm > content_height_mm;
        if (repeat_starts_here || section_starts_on_new_page || spacer_requires_new_page)
            && !page_systems.is_empty()
        {
            let page_number = match config.page_numbering {
                PageNumbering::None => None,
                PageNumbering::OneBased => Some(page_index + 1),
            };
            pages.push(build_page_layout(
                score,
                &layout_score,
                config,
                std::mem::take(&mut page_systems),
                page_index,
                page_number,
                width_mm,
                height_mm,
                content_width_mm,
                content_height_mm,
                if section_starts_on_new_page {
                    BreakReason::SectionBreak
                } else {
                    BreakReason::PageCapacity
                },
                false,
            ));
            page_index += 1;
            page_used_height_mm = 0.0;
        }
        let explicit_page_break = row.measure_indices.last().is_some_and(|&measure_index| {
            layout_score
                .parts
                .iter()
                .flat_map(|part| part.staves.iter())
                .filter_map(|staff| staff.measures.get(measure_index))
                .any(|measure| measure.page_break)
        });
        let explicit_system_break = row.measure_indices.last().is_some_and(|&measure_index| {
            layout_score
                .parts
                .iter()
                .flat_map(|part| part.staves.iter())
                .filter_map(|staff| staff.measures.get(measure_index))
                .any(|measure| measure.system_break)
        });
        let is_last_system = system_index + 1 == rows.len();
        let break_reason = if explicit_page_break {
            BreakReason::ExplicitPageBreak
        } else if explicit_system_break {
            BreakReason::ExplicitSystemBreak
        } else if is_last_system {
            BreakReason::EndOfScore
        } else {
            BreakReason::MeasureCapacity
        };
        let nominal_top_mm =
            config.margin_top_mm + config.safe_top_mm + page_used_height_mm + spacer_height_mm;
        // Repeated f32 additions can round differently for (origin + sum) and
        // (previous_top + previous_height). Keep the stored boxes non-overlapping.
        let top_mm = page_systems
            .last()
            .map_or(nominal_top_mm, |previous: &SystemLayout| {
                nominal_top_mm.max(previous.top_mm + previous.height_mm)
            });
        let system = SystemLayout {
            address: SystemAddress {
                system_index,
                page_index,
                index_on_page: page_systems.len(),
            },
            system_index,
            page_index,
            measure_indices: row.measure_indices.clone(),
            measure_spans: measure_spans(&layout_score, &row.measure_indices),
            span_segments: span_segments(&layout.spans, &row.measure_indices),
            measure_marks: measure_marks(&layout_score, &row.measure_indices),
            top_mm,
            height_mm: scaled_system_height_mm,
            break_reason,
        };
        page_systems.push(system);
        page_used_height_mm += spacer_height_mm + scaled_system_height_mm;

        let page_capacity = page_capacities
            .get(page_index)
            .copied()
            .unwrap_or(systems_per_page);
        let page_is_full = page_systems.len() >= page_capacity;
        if page_is_full || explicit_page_break {
            let page_break_reason = if explicit_page_break {
                BreakReason::ExplicitPageBreak
            } else if is_last_system {
                BreakReason::EndOfScore
            } else {
                BreakReason::PageCapacity
            };
            let page_number = match config.page_numbering {
                PageNumbering::None => None,
                PageNumbering::OneBased => Some(page_index + 1),
            };
            pages.push(build_page_layout(
                score,
                &layout_score,
                config,
                std::mem::take(&mut page_systems),
                page_index,
                page_number,
                width_mm,
                height_mm,
                content_width_mm,
                content_height_mm,
                page_break_reason,
                false,
            ));
            page_index += 1;
            page_used_height_mm = 0.0;
        }
    }
    if !page_systems.is_empty() || pages.is_empty() {
        let page_number = match config.page_numbering {
            PageNumbering::None => None,
            PageNumbering::OneBased => Some(page_index + 1),
        };
        pages.push(build_page_layout(
            score,
            &layout_score,
            config,
            page_systems,
            page_index,
            page_number,
            width_mm,
            height_mm,
            content_width_mm,
            content_height_mm,
            BreakReason::EndOfScore,
            false,
        ));
    }

    if config.publication.title_page {
        for page in &mut pages {
            page.page_index += 1;
            page.address.page_index = page.page_index;
            page.page_number = match config.page_numbering {
                PageNumbering::None => None,
                PageNumbering::OneBased => Some(page.page_index + 1),
            };
            for system in &mut page.systems {
                system.page_index += 1;
                system.address.page_index = system.page_index;
            }
            page.publication = page_publication(
                score,
                &layout_score,
                config,
                &page.systems,
                false,
                page.page_number,
            );
        }
        let page_number = match config.page_numbering {
            PageNumbering::None => None,
            PageNumbering::OneBased => Some(1),
        };
        pages.insert(
            0,
            build_page_layout(
                score,
                &layout_score,
                config,
                Vec::new(),
                0,
                page_number,
                width_mm,
                height_mm,
                content_width_mm,
                content_height_mm,
                BreakReason::TitlePage,
                true,
            ),
        );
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
