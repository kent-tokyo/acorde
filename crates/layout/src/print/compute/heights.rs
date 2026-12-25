use super::*;

/// Height a system needs for its staves and the lanes between them.
pub(super) fn staff_clearance_mm(
    layout_score: &Score,
    staff_count: usize,
    dense_ensemble: bool,
) -> f32 {
    // A two-staff grand staff needs enough physical height for readable notes.
    // The previous 40 mm reservation made dense piano systems fit four bars by
    // shrinking the staff; the density budget below tracks the notation portion
    // of the height, not the additional lane reserved for below-staff words.
    const TWO_STAFF_MIN_HEIGHT_MM: f32 = 50.0;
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
    staff_clearance_mm + if has_multiple_lyric_verses { 16.0 } else { 0.0 }
}

/// Room above the opening system for the title and credits.
pub(super) fn opening_credit_reserve_mm(
    score: &Score,
    config: &PrintConfig,
    content_height_mm: f32,
    first_system_height: f32,
) -> f32 {
    // A first-page work title plus movement/composer needs a real print lane above
    // the opening system. Keep the reservation in the layout so page SVGs and PDF
    // use the same physical coordinates, and leave room for one full system.
    let has_opening_credits = !config.publication.title_page
        && !score.metadata.display_title().trim().is_empty()
        && (!score.metadata.display_subtitle().trim().is_empty()
            || !score.metadata.composer.trim().is_empty()
            || score.metadata.display_title().lines().count() > 1);
    // A composer line without a work title still needs its own lane: printed
    // at the opening system's top, it would sit in the paper's unprintable edge.
    let composer_only_credit = !config.publication.title_page
        && score.metadata.display_title().trim().is_empty()
        && !score.metadata.composer.trim().is_empty();
    if composer_only_credit {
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
    }
}

/// Systems per page that spread each segment between forced page breaks evenly.
pub(super) fn balanced_page_capacities(
    explicit_page_breaks: &[bool],
    measured_heights: Option<&[f32]>,
    content_height_mm: f32,
    opening_credit_reserve_mm: f32,
    systems_per_page: usize,
) -> Vec<usize> {
    // A forced page break ends a balancing segment. Distribute each
    // segment independently so no system crosses an authored boundary.
    let mut capacities = Vec::new();
    let mut start = 0;
    for end in 1..=explicit_page_breaks.len() {
        if end != explicit_page_breaks.len() && !explicit_page_breaks[end - 1] {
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
            capacities.extend((0..page_count).map(|index| base + usize::from(index < remainder)));
        }
        start = end;
    }
    capacities
}
