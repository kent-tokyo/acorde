//! Noteheads, stems and the events read from a measure.
use super::*;

pub(super) fn note_candidates(
    image: &GrayImage,
    system: &DetectedStaffSystem,
    config: &RecognitionConfig,
) -> Vec<NoteCandidate> {
    let margin = (system.staff_space * 1.5).ceil() as u32;
    let top = system.line_rows[0].saturating_sub(margin);
    let bottom = (system.line_rows[4] + margin).min(image.height - 1);
    let width = image.width as usize;
    let mut visited = vec![false; width * image.height as usize];
    let minimum_width = (system.staff_space * 0.45).max(3.0).ceil() as u32;
    let maximum_width = (system.staff_space * 1.8).ceil() as u32;
    let mut candidates = Vec::new();
    for y in top..=bottom {
        for x in 0..image.width {
            let index = y as usize * width + x as usize;
            if visited[index] || !dark_without_staff(image, x, y, system, config.darkness_threshold)
            {
                continue;
            }
            let mut queue = VecDeque::from([(x, y)]);
            visited[index] = true;
            let mut pixels = Vec::new();
            while let Some((current_x, current_y)) = queue.pop_front() {
                pixels.push((current_x, current_y));
                for (next_x, next_y) in neighbours(current_x, current_y, image.width, image.height)
                {
                    let next_index = next_y as usize * width + next_x as usize;
                    if !visited[next_index]
                        && dark_without_staff(
                            image,
                            next_x,
                            next_y,
                            system,
                            config.darkness_threshold,
                        )
                    {
                        visited[next_index] = true;
                        queue.push_back((next_x, next_y));
                    }
                }
            }
            let min_x = pixels.iter().map(|(px, _)| *px).min().unwrap_or(x);
            let max_x = pixels.iter().map(|(px, _)| *px).max().unwrap_or(x);
            let min_y = pixels.iter().map(|(_, py)| *py).min().unwrap_or(y);
            let max_y = pixels.iter().map(|(_, py)| *py).max().unwrap_or(y);
            let component_width = max_x - min_x + 1;
            if component_width < minimum_width || component_width > maximum_width {
                continue;
            }
            let (center_x, center_y) = notehead_center(&pixels, min_x, max_x, min_y, max_y);
            let duration = if has_stem(
                image,
                center_x,
                min_y,
                max_y,
                system,
                config.darkness_threshold,
            ) {
                Duration::Quarter
            } else {
                Duration::Whole
            };
            candidates.push(NoteCandidate {
                x: center_x,
                y: center_y,
                region: pixel_region(min_x, min_y, component_width, max_y - min_y + 1, image),
                duration,
                stem_direction: stem_direction(
                    image,
                    center_x,
                    center_y,
                    system,
                    config.darkness_threshold,
                ),
            });
        }
    }
    candidates.sort_by(|left, right| left.x.total_cmp(&right.x));
    candidates
}

pub(super) fn dark_without_staff(
    image: &GrayImage,
    x: u32,
    y: u32,
    system: &DetectedStaffSystem,
    threshold: u8,
) -> bool {
    !system.line_rows.iter().any(|line| y.abs_diff(*line) <= 1) && image.dark(x, y, threshold)
}

pub(super) fn neighbours(
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> impl Iterator<Item = (u32, u32)> {
    let left = x.saturating_sub(1);
    let right = (x + 1).min(width - 1);
    let up = y.saturating_sub(1);
    let down = (y + 1).min(height - 1);
    [(left, y), (right, y), (x, up), (x, down)].into_iter()
}

pub(super) fn has_stem(
    image: &GrayImage,
    center_x: f32,
    min_y: u32,
    max_y: u32,
    system: &DetectedStaffSystem,
    threshold: u8,
) -> bool {
    // A filled notehead is vertically several pixels tall. A stem has substantially more ink
    // across the surrounding staff range, even after staff-line pixels are removed.
    let minimum_ink = (system.staff_space * 1.3).max(4.0).ceil() as u32;
    let x = center_x.round() as u32;
    let horizontal_search = (system.staff_space * 0.6).ceil() as u32;
    for candidate_x in
        x.saturating_sub(horizontal_search)..=(x + horizontal_search).min(image.width - 1)
    {
        let mut ink = 0;
        for y in 0..image.height {
            if y < min_y.saturating_sub((system.staff_space * 3.0) as u32)
                || y > (max_y + (system.staff_space * 3.0) as u32).min(image.height - 1)
            {
                continue;
            }
            if dark_without_staff(image, candidate_x, y, system, threshold) {
                ink += 1;
                if ink >= minimum_ink {
                    return true;
                }
            }
        }
    }
    false
}

pub(super) fn notehead_center(
    pixels: &[(u32, u32)],
    min_x: u32,
    max_x: u32,
    min_y: u32,
    max_y: u32,
) -> (f32, f32) {
    // Stems are narrow while a notehead has the widest horizontal run. Using that row avoids
    // shifting pitch toward the end of an attached stem.
    let mut widest = (0_u32, min_y);
    for y in min_y..=max_y {
        let row_width = pixels.iter().filter(|(_, py)| *py == y).count() as u32;
        if row_width > widest.0 {
            widest = (row_width, y);
        }
    }
    let head_y = widest.1;
    let mut xs = pixels
        .iter()
        .filter_map(|(x, y)| (*y == head_y).then_some(*x))
        .collect::<Vec<_>>();
    xs.sort_unstable();
    let head_x = match (xs.first(), xs.last()) {
        (Some(left), Some(right)) => (*left + *right) as f32 / 2.0,
        _ => (min_x + max_x) as f32 / 2.0,
    };
    (head_x, head_y as f32)
}

pub(super) fn stem_direction(
    image: &GrayImage,
    center_x: f32,
    notehead_y: f32,
    system: &DetectedStaffSystem,
    threshold: u8,
) -> Option<StemDirection> {
    let x = center_x.round() as u32;
    let search = (system.staff_space * 0.6).ceil() as u32;
    let padding = (system.staff_space * 0.75).ceil() as u32;
    let top = notehead_y.max(0.0) as u32;
    let above_end = top.saturating_sub(padding);
    let below_start = (top + padding).min(image.height.saturating_sub(1));
    let start_x = x.saturating_sub(search);
    let end_x = (x + search).min(image.width - 1);
    let above = (start_x..=end_x)
        .flat_map(|candidate_x| (0..above_end).map(move |y| (candidate_x, y)))
        .filter(|(candidate_x, y)| dark_without_staff(image, *candidate_x, *y, system, threshold))
        .count();
    let below = (start_x..=end_x)
        .flat_map(|candidate_x| (below_start..image.height).map(move |y| (candidate_x, y)))
        .filter(|(candidate_x, y)| dark_without_staff(image, *candidate_x, *y, system, threshold))
        .count();
    let minimum = (system.staff_space * 1.3).ceil() as usize;
    if above >= minimum && above > below.saturating_mul(2) {
        Some(StemDirection::Up)
    } else if below >= minimum && below > above.saturating_mul(2) {
        Some(StemDirection::Down)
    } else {
        None
    }
}

pub(super) fn events_for_measure_voices(
    candidates: &[NoteCandidate],
    start: u32,
    end: u32,
    system: &DetectedStaffSystem,
    image: &GrayImage,
    confidence: f32,
) -> (Vec<(usize, Vec<OmrRhythmicEvent>)>, bool) {
    let in_measure = candidates
        .iter()
        .filter(|candidate| candidate.x >= start as f32 && candidate.x <= end as f32)
        .collect::<Vec<_>>();
    let has_up = in_measure
        .iter()
        .any(|candidate| candidate.stem_direction == Some(StemDirection::Up));
    let has_down = in_measure
        .iter()
        .any(|candidate| candidate.stem_direction == Some(StemDirection::Down));
    if has_up && has_down {
        if in_measure
            .iter()
            .any(|candidate| candidate.stem_direction.is_none())
        {
            return (Vec::new(), true);
        }
        (
            vec![
                (
                    0,
                    events_for_measure(
                        candidates,
                        start,
                        end,
                        system,
                        image,
                        confidence,
                        Some(StemDirection::Up),
                    ),
                ),
                (
                    1,
                    events_for_measure(
                        candidates,
                        start,
                        end,
                        system,
                        image,
                        confidence,
                        Some(StemDirection::Down),
                    ),
                ),
            ],
            false,
        )
    } else {
        (
            vec![(
                0,
                events_for_measure(candidates, start, end, system, image, confidence, None),
            )],
            false,
        )
    }
}

pub(super) fn events_for_measure(
    candidates: &[NoteCandidate],
    start: u32,
    end: u32,
    system: &DetectedStaffSystem,
    image: &GrayImage,
    confidence: f32,
    stem_filter: Option<StemDirection>,
) -> Vec<OmrRhythmicEvent> {
    let mut in_measure = candidates
        .iter()
        .filter(|candidate| {
            candidate.x >= start as f32
                && candidate.x <= end as f32
                && stem_filter.is_none_or(|direction| candidate.stem_direction == Some(direction))
        })
        .cloned()
        .collect::<Vec<_>>();
    in_measure.sort_by(|left, right| left.x.total_cmp(&right.x));
    let chord_tolerance = system.staff_space * 0.65;
    let mut events = Vec::new();
    while !in_measure.is_empty() {
        let first = in_measure.remove(0);
        let mut group = vec![first.clone()];
        while in_measure
            .first()
            .is_some_and(|candidate| (candidate.x - first.x).abs() <= chord_tolerance)
        {
            group.push(in_measure.remove(0));
        }
        let duration = first.duration.clone();
        if group.iter().any(|candidate| candidate.duration != duration) {
            continue;
        }
        let pitches = group
            .iter()
            .map(|candidate| treble_pitch(candidate.y, system))
            .collect::<Vec<_>>();
        let region = group
            .iter()
            .skip(1)
            .fold(first.region, |region, candidate| {
                union_region(region, candidate.region, image)
            });
        events.push(OmrRhythmicEvent::note(
            pitches, duration, region, confidence,
        ));
    }
    events
}

pub(super) fn treble_pitch(y: f32, system: &DetectedStaffSystem) -> Pitch {
    // Bottom treble-staff line is E4. A half staff-space moves one diatonic step.
    let steps = ((system.line_rows[4] as f32 - y) / (system.staff_space / 2.0)).round() as i32;
    let index = 4 * 7 + 2 + steps; // E4, where C0 = 0.
    let octave = index.div_euclid(7);
    let step = match index.rem_euclid(7) {
        0 => Step::C,
        1 => Step::D,
        2 => Step::E,
        3 => Step::F,
        4 => Step::G,
        5 => Step::A,
        _ => Step::B,
    };
    Pitch::new(step, octave as i8)
}

pub(super) fn pixel_region(
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    image: &GrayImage,
) -> OmrRegion {
    OmrRegion {
        x: x as f32 / image.width as f32,
        y: y as f32 / image.height as f32,
        width: width.max(1) as f32 / image.width as f32,
        height: height.max(1) as f32 / image.height as f32,
    }
}

pub(super) fn union_region(left: OmrRegion, right: OmrRegion, image: &GrayImage) -> OmrRegion {
    let x = left.x.min(right.x);
    let y = left.y.min(right.y);
    let right_edge = (left.x + left.width).max(right.x + right.width);
    let bottom_edge = (left.y + left.height).max(right.y + right.height);
    // Clamp rounding drift caused by pixel-to-normalized conversion.
    pixel_region(
        (x * image.width as f32).floor().max(0.0) as u32,
        (y * image.height as f32).floor().max(0.0) as u32,
        ((right_edge - x) * image.width as f32).ceil().max(1.0) as u32,
        ((bottom_edge - y) * image.height as f32).ceil().max(1.0) as u32,
        image,
    )
}
