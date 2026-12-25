//! Melodic interval and contour features (M).

use super::*;

pub(super) fn push(features: &mut Vec<FeatureValue>, score: &Score, notes: &[JoinedNote]) {
    let mut push = pusher(features);
    // Per part, in offset order: single notes for intervals (chords skipped),
    // highest pitch of chords for contour.
    let mut interval_histogram = vec![0usize; 128];
    let mut contours: Vec<Vec<i32>> = Vec::new();
    let staves: usize = score.parts.iter().map(|p| p.staves.len()).sum();
    for part in 0..staves {
        let mut part_notes: Vec<&JoinedNote> = notes.iter().filter(|n| n.part == part).collect();
        part_notes.sort_by_key(|n| n.walk);
        let singles: Vec<i16> = part_notes
            .iter()
            .filter(|n| n.midi.len() == 1)
            .map(|n| n.midi[0])
            .collect();
        for pair in singles.windows(2) {
            let d = (pair[0] - pair[1]).unsigned_abs() as usize;
            if d < 128 {
                interval_histogram[d] += 1;
            }
        }
        contours.push(contour(&part_notes));
    }
    let interval_total: usize = interval_histogram.iter().sum();
    let fraction = |targets: &[usize]| -> Option<Vec<f64>> {
        (interval_total > 0).then(|| {
            vec![
                targets
                    .iter()
                    .map(|&t| interval_histogram[t])
                    .sum::<usize>() as f64
                    / interval_total as f64,
            ]
        })
    };
    let one = |v: f64| Some(vec![v]);

    // Melodic intervals.
    push(
        "M1",
        "MelodicIntervalHistogram",
        normalized(interval_histogram.iter().map(|&v| v as f64).collect()),
    );
    let max_interval = argmax(&interval_histogram);
    let mut without_max = interval_histogram.clone();
    without_max[max_interval] = 0;
    let second_interval = argmax(&without_max);
    push(
        "M2",
        "AverageMelodicInterval",
        (interval_total > 0).then(|| {
            vec![
                interval_histogram
                    .iter()
                    .enumerate()
                    .map(|(i, &c)| (i * c) as f64)
                    .sum::<f64>()
                    / interval_total as f64,
            ]
        }),
    );
    push("M3", "MostCommonMelodicInterval", one(max_interval as f64));
    push(
        "M4",
        "DistanceBetweenMostCommonMelodicIntervals",
        one(max_interval.abs_diff(second_interval) as f64),
    );
    push(
        "M5",
        "MostCommonMelodicIntervalPrevalence",
        (interval_total > 0)
            .then(|| vec![interval_histogram[max_interval] as f64 / interval_total as f64]),
    );
    push(
        "M6",
        "RelativeStrengthOfMostCommonIntervals",
        (interval_total > 0).then(|| {
            let t = interval_total as f64;
            vec![
                (without_max[second_interval] as f64 / t)
                    / (interval_histogram[max_interval] as f64 / t),
            ]
        }),
    );
    push(
        "M7",
        "NumberOfCommonMelodicIntervals",
        (interval_total > 0).then(|| {
            vec![
                interval_histogram
                    .iter()
                    .filter(|&&c| c as f64 / interval_total as f64 >= 0.09)
                    .count() as f64,
            ]
        }),
    );
    let arpeggio = fraction(&[0, 3, 4, 7, 10, 11, 12, 15, 16]);
    push(
        "M8",
        "AmountOfArpeggiation",
        if interval_total == 0 {
            one(0.0)
        } else if arpeggio.as_ref().is_some_and(|v| v[0] == 0.0) {
            None
        } else {
            arpeggio
        },
    );
    push(
        "M9",
        "RepeatedNotes",
        if interval_total == 0 {
            one(0.0)
        } else {
            fraction(&[0])
        },
    );
    push("m10", "ChromaticMotion", fraction(&[1]));
    push("M11", "StepwiseMotion", fraction(&[1, 2]));
    push("M12", "MelodicThirds", fraction(&[3, 4]));
    push("M13", "MelodicFifths", fraction(&[7]));
    push("M14", "MelodicTritones", fraction(&[6]));
    push(
        "M15",
        "MelodicOctaves",
        fraction(&[12, 24, 48, 60, 72, 84, 96, 108, 120]),
    );
    let (rising, falling) = contours.iter().flatten().fold((0, 0), |(r, f), &c| {
        (r + usize::from(c > 0), f + usize::from(c < 0))
    });
    push(
        "m17",
        "DirectionOfMotion",
        (rising + falling > 0).then(|| vec![rising as f64 / (rising + falling) as f64]),
    );
    let (mut changes, mut non_unison, mut arc_sum, mut size_changes) =
        (0usize, 0usize, 0i64, 0usize);
    for contour in &contours {
        let mut direction = 0i32;
        for &interval in contour {
            if interval != 0 {
                non_unison += 1;
            }
            if (direction == 1 && interval < 0) || (direction == -1 && interval > 0) {
                changes += 1;
                direction = -direction;
            } else if direction == 0 && interval != 0 {
                direction = interval.signum();
            }
        }
        let mut direction = 0i32;
        let mut arc = 0i64;
        for &interval in contour {
            let size = i64::from(interval.abs());
            if direction != 0 && interval.signum() == direction {
                arc += size;
            } else if direction != 0 && interval != 0 {
                arc_sum += arc;
                size_changes += 1;
                direction = -direction;
                arc = size;
            } else if direction == 0 && interval != 0 {
                direction = interval.signum();
                arc += size;
            }
        }
    }
    push(
        "M18",
        "DurationOfMelodicArcs",
        one(if changes == 0 {
            0.0
        } else {
            non_unison as f64 / changes as f64
        }),
    );
    push(
        "M19",
        "SizeOfMelodicArcs",
        one(if size_changes == 0 {
            0.0
        } else {
            arc_sum as f64 / size_changes as f64
        }),
    );
}
