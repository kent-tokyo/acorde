//! Staff lines, barlines and the systems they form.
use super::*;

pub(super) fn detect_staff_systems(
    image: &GrayImage,
    config: &RecognitionConfig,
) -> Vec<DetectedStaffSystem> {
    if !config.minimum_staff_line_coverage.is_finite()
        || !(0.0..=1.0).contains(&config.minimum_staff_line_coverage)
    {
        return Vec::new();
    }
    let minimum = (image.width as f32 * config.minimum_staff_line_coverage).ceil() as u32;
    let mut groups = Vec::<u32>::new();
    let mut run_start = None;
    for y in 0..image.height {
        let count = (0..image.width)
            .filter(|&x| image.dark(x, y, config.darkness_threshold))
            .count() as u32;
        if count >= minimum {
            run_start.get_or_insert(y);
        } else if let Some(start) = run_start.take() {
            groups.push((start + y - 1) / 2);
        }
    }
    if let Some(start) = run_start {
        groups.push((start + image.height - 1) / 2);
    }

    let mut systems = Vec::new();
    let mut index = 0;
    while index + 4 < groups.len() {
        let lines = [
            groups[index],
            groups[index + 1],
            groups[index + 2],
            groups[index + 3],
            groups[index + 4],
        ];
        let spacings = [
            lines[1] - lines[0],
            lines[2] - lines[1],
            lines[3] - lines[2],
            lines[4] - lines[3],
        ];
        let average = spacings.iter().map(|space| *space as f32).sum::<f32>() / 4.0;
        let even = average >= 3.0
            && spacings
                .iter()
                .all(|space| (*space as f32 - average).abs() <= average * 0.3 + 1.0);
        if even {
            let margin = average.ceil() as u32 * 2;
            let top = lines[0].saturating_sub(margin);
            let bottom = (lines[4] + margin).min(image.height - 1);
            let mut system = DetectedStaffSystem {
                line_rows: lines,
                staff_space: average,
                barlines: detect_barlines(image, &lines, config.darkness_threshold),
                region: pixel_region(0, top, image.width, bottom - top + 1, image),
            };
            system.barlines.sort_unstable();
            system.barlines.dedup();
            systems.push(system);
            index += 5;
        } else {
            index += 1;
        }
    }
    systems
}

pub(super) fn detect_barlines(image: &GrayImage, lines: &[u32; 5], threshold: u8) -> Vec<u32> {
    let top = lines[0];
    let bottom = lines[4];
    let height = bottom - top + 1;
    // A note stem can cover most of a staff height. A barline should span virtually the entire
    // five-line range, so use the stricter threshold before treating it as a measure boundary.
    let required = (height as f32 * 0.95).ceil() as u32;
    let mut bars = Vec::new();
    let mut run_start = None;
    for x in 0..image.width {
        let count = (top..=bottom)
            .filter(|&y| image.dark(x, y, threshold))
            .count() as u32;
        if count >= required {
            run_start.get_or_insert(x);
        } else if let Some(start) = run_start.take() {
            bars.push((start + x - 1) / 2);
        }
    }
    if let Some(start) = run_start {
        bars.push((start + image.width - 1) / 2);
    }
    bars
}

/// Group adjacent staves into one- or two-staff rows. A larger grouping is intentionally left as
/// separate rows until it has explicit fixture coverage and a safe staff model mapping.
pub(super) fn staff_system_groups(
    image: &GrayImage,
    systems: &[DetectedStaffSystem],
    threshold: u8,
) -> Vec<Vec<usize>> {
    let mut groups = Vec::new();
    let mut index = 0;
    while index < systems.len() {
        if index + 1 < systems.len()
            && staves_are_aligned(image, &systems[index], &systems[index + 1], threshold)
        {
            groups.push(vec![index, index + 1]);
            index += 2;
        } else {
            groups.push(vec![index]);
            index += 1;
        }
    }
    groups
}

pub(super) fn staves_are_aligned(
    image: &GrayImage,
    first: &DetectedStaffSystem,
    second: &DetectedStaffSystem,
    threshold: u8,
) -> bool {
    let vertical_gap = second.line_rows[0].saturating_sub(first.line_rows[4]) as f32;
    let staff_space = first.staff_space.max(second.staff_space);
    let close_enough = vertical_gap <= staff_space * 5.0;
    let extended_gap = vertical_gap <= staff_space * 8.0
        && has_shared_vertical_connector(image, first, second, threshold);
    let aligned_bars = first.barlines.len() == second.barlines.len()
        && first
            .barlines
            .iter()
            .zip(&second.barlines)
            .all(|(left, right)| left.abs_diff(*right) <= 2);
    (close_enough || extended_gap) && aligned_bars
}

/// A wider piano-staff gap is accepted only when an actual vertical barline connects both staves.
/// This keeps two sequential single-staff rows with coincident horizontal geometry from being
/// silently treated as a grand staff.
pub(super) fn has_shared_vertical_connector(
    image: &GrayImage,
    first: &DetectedStaffSystem,
    second: &DetectedStaffSystem,
    threshold: u8,
) -> bool {
    let top = first.line_rows[0];
    let bottom = second.line_rows[4];
    let height = bottom - top + 1;
    let required = (height as f32 * 0.95).ceil() as u32;
    (0..image.width).any(|x| {
        (top..=bottom)
            .filter(|&y| image.dark(x, y, threshold))
            .count() as u32
            >= required
    })
}

pub(super) fn measure_ranges(system: &DetectedStaffSystem, width: u32) -> Vec<(u32, u32)> {
    let bars = &system.barlines;
    if bars.len() < 2 {
        return vec![(0, width.saturating_sub(1))];
    }
    bars.windows(2)
        .filter_map(|pair| (pair[1] > pair[0] + 2).then_some((pair[0] + 1, pair[1] - 1)))
        .collect::<Vec<_>>()
}
