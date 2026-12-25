//! Pitch statistics (P).

use super::*;

pub(super) fn push(
    features: &mut Vec<FeatureValue>,
    score: &Score,
    pitches: &[i16],
    midi_counter: &Counter,
    pc_histogram: &[usize],
) {
    let mut push = pusher(features);
    // Pitch statistics.
    let has_pitches = !pitches.is_empty();
    let pitch_total = midi_counter.total() as f64;
    let common = midi_counter.most_common();
    push(
        "P1",
        "MostCommonPitchPrevalence",
        has_pitches.then(|| vec![common[0].1 as f64 / pitch_total]),
    );
    let pc_max = argmax(pc_histogram);
    let mut pc_without = pc_histogram.to_vec();
    pc_without[pc_max] = 0;
    let pc_second = argmax(&pc_without);
    push(
        "P2",
        "MostCommonPitchClassPrevalence",
        has_pitches.then(|| vec![pc_histogram[pc_max] as f64 / pitch_total]),
    );
    push(
        "P3",
        "RelativeStrengthOfTopPitches",
        one(if common.len() >= 2 {
            common[1].1 as f64 / common[0].1 as f64
        } else {
            0.0
        }),
    );
    push(
        "P4",
        "RelativeStrengthOfTopPitchClasses",
        has_pitches.then(|| vec![pc_without[pc_second] as f64 / pc_histogram[pc_max] as f64]),
    );
    push(
        "P5",
        "IntervalBetweenStrongestPitches",
        one(if common.len() >= 2 {
            f64::from((common[1].0 - common[0].0).abs())
        } else {
            0.0
        }),
    );
    push(
        "P6",
        "IntervalBetweenStrongestPitchClasses",
        one(pc_max.abs_diff(pc_second) as f64),
    );
    push(
        "P7",
        "NumberOfCommonPitches",
        one(common
            .iter()
            .filter(|(_, c)| *c as f64 / pitch_total >= 0.09)
            .count() as f64),
    );
    // music21 enumerates the Counter's keys here, so it counts MIDI numbers >= 1.
    push(
        "P8",
        "PitchVariety",
        one(midi_counter.0.iter().filter(|(p, _)| *p >= 1).count() as f64),
    );
    push(
        "P9",
        "PitchClassVariety",
        one(pc_histogram.iter().filter(|&&c| c >= 1).count() as f64),
    );
    let lowest = pitches.iter().copied().min();
    let highest = pitches.iter().copied().max();
    push(
        "P10",
        "Range",
        lowest.zip(highest).map(|(lo, hi)| vec![f64::from(hi - lo)]),
    );
    push(
        "P11",
        "MostCommonPitch",
        one(common.first().map_or(0.0, |(p, _)| f64::from(*p))),
    );
    push(
        "P12",
        "PrimaryRegister",
        has_pitches.then(|| {
            vec![pitches.iter().map(|&p| f64::from(p)).sum::<f64>() / pitches.len() as f64]
        }),
    );
    let register = |lo: i16, hi: i16| -> Option<Vec<f64>> {
        has_pitches.then(|| {
            vec![pitches.iter().filter(|&&p| p >= lo && p <= hi).count() as f64 / pitch_total]
        })
    };
    push("P13", "ImportanceOfBassRegister", register(i16::MIN, 54));
    push("P14", "ImportanceOfMiddleRegister", register(55, 72));
    push("P15", "ImportanceOfHighRegister", register(73, i16::MAX));
    push("P16", "MostCommonPitchClass", one(pc_max as f64));
    let mut basic = vec![0.0; 128];
    for &(p, c) in &midi_counter.0 {
        if (0..128).contains(&p) {
            basic[p as usize] = c as f64;
        }
    }
    push("P19", "BasicPitchHistogram", normalized(basic));
    let mut rotated = vec![0.0; 12];
    for (i, &c) in pc_histogram.iter().enumerate() {
        rotated[(i + 12 - pc_max) % 12] = c as f64;
    }
    push("P20", "PitchClassDistribution", normalized(rotated));
    let mut fifths = vec![0.0; 12];
    for (i, &c) in pc_histogram.iter().enumerate() {
        fifths[(i * 7) % 12] = c as f64;
    }
    push("P21", "FifthsPitchHistogram", normalized(fifths));
    // The first key with a major or minor mode; 0 when there is none.
    let quality = key_modes(score)
        .into_iter()
        .find_map(|mode| match mode.as_str() {
            "major" => Some(0.0),
            "minor" => Some(1.0),
            _ => None,
        })
        .unwrap_or(0.0);
    push("P22", "Quality", one(quality));
}
