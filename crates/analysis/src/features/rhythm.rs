//! Rhythm and meter features (R).

use super::*;

pub(super) fn push(
    features: &mut Vec<FeatureValue>,
    score: &Score,
    notes: &[JoinedNote],
    staff_count: usize,
) {
    let mut push = pusher(features);
    // Rhythm in seconds (one entry per joined note or chord).
    let tempo = TempoMap::new(score);
    let timed: Vec<(usize, f64, f64)> = notes
        .iter()
        .map(|n| (n.part, tempo.seconds(n.start), tempo.seconds(n.end)))
        .collect();
    let durations: Vec<f64> = timed.iter().map(|t| t.2 - t.1).collect();
    let has_notes = !timed.is_empty();
    let last_end = timed.iter().map(|t| t.2).fold(0.0, f64::max);
    push(
        "R15",
        "NoteDensity",
        one(if has_notes {
            timed.len() as f64 / last_end
        } else {
            0.0
        }),
    );
    push(
        "R17",
        "AverageNoteDuration",
        has_notes.then(|| vec![durations.iter().sum::<f64>() / durations.len() as f64]),
    );
    push(
        "R18",
        "VariabilityOfNoteDuration",
        has_notes.then(|| vec![pstdev(&durations)]),
    );
    push(
        "R19",
        "MaximumNoteDuration",
        has_notes.then(|| vec![durations.iter().copied().fold(0.0, f64::max)]),
    );
    push(
        "R20",
        "MinimumNoteDuration",
        has_notes.then(|| vec![durations.iter().copied().fold(f64::INFINITY, f64::min)]),
    );
    push(
        "R21",
        "StaccatoIncidence",
        has_notes.then(|| {
            vec![durations.iter().filter(|&&d| d < 0.10).count() as f64 / durations.len() as f64]
        }),
    );
    let gaps = |onsets: &mut Vec<f64>| -> Vec<f64> {
        onsets.sort_by(f64::total_cmp);
        onsets
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|d| d.abs() > EPSILON)
            .collect()
    };
    let all_gaps = gaps(&mut timed.iter().map(|t| t.1).collect());
    push(
        "R22",
        "AverageTimeBetweenAttacks",
        (!all_gaps.is_empty()).then(|| vec![all_gaps.iter().sum::<f64>() / all_gaps.len() as f64]),
    );
    push(
        "R23",
        "VariabilityOfTimeBetweenAttacks",
        (!all_gaps.is_empty()).then(|| vec![pstdev(&all_gaps)]),
    );
    let per_part: Option<Vec<Vec<f64>>> = (0..staff_count)
        .map(|part| {
            let g = gaps(&mut timed.iter().filter(|t| t.0 == part).map(|t| t.1).collect());
            (!g.is_empty()).then_some(g)
        })
        .collect();
    let per_part = per_part.filter(|parts| !parts.is_empty());
    push(
        "R24",
        "AverageTimeBetweenAttacksForEachVoice",
        per_part.as_ref().map(|parts| {
            vec![
                parts
                    .iter()
                    .map(|g| g.iter().sum::<f64>() / g.len() as f64)
                    .sum::<f64>()
                    / parts.len() as f64,
            ]
        }),
    );
    push(
        "R25",
        "AverageVariabilityOfTimeBetweenAttacksForEachVoice",
        per_part
            .as_ref()
            .map(|parts| vec![parts.iter().map(|g| pstdev(g)).sum::<f64>() / parts.len() as f64]),
    );
    push("R30", "InitialTempo", one(tempo.initial_bpm()));

    // Meter.
    let mut meters = vec![score.settings.time_signature.clone()];
    if let Some(staff) = score.parts.first().and_then(|p| p.staves.first()) {
        for (index, measure) in staff.measures.iter().enumerate() {
            if let Some(ts) = &measure.time_sig {
                if index == 0 {
                    meters[0] = ts.clone();
                } else {
                    meters.push(ts.clone());
                }
            }
        }
    }
    let first = &meters[0];
    push(
        "R31",
        "InitialTimeSignature",
        Some(vec![
            f64::from(first.numerator),
            f64::from(first.denominator),
        ]),
    );
    push(
        "R32",
        "CompoundOrSimpleMeter",
        one(f64::from(first.numerator > 3 && first.numerator % 3 == 0)),
    );
    push("R33", "TripleMeter", one(f64::from(first.numerator == 3)));
    push(
        "R34",
        "QuintupleMeter",
        one(f64::from(first.numerator == 5)),
    );
    let ratio = |ts: &acorde_core::TimeSignature| {
        f64::from(ts.numerator) / f64::from(ts.denominator.max(1))
    };
    push(
        "R35",
        "ChangesOfMeter",
        one(f64::from(
            meters[1..]
                .iter()
                .any(|ts| (ratio(ts) - ratio(first)).abs() > EPSILON),
        )),
    );

    push("R36", "Duration", has_notes.then(|| vec![last_end]));
}
