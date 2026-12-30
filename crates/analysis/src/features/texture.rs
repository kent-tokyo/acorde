//! Texture features (T).

use super::*;

pub(super) fn push(features: &mut Vec<FeatureValue>, notes: &[JoinedNote]) {
    let mut push = pusher(features);
    // Texture: distinct parts sounding in each slice of the tie-joined score.
    let mut boundaries: Vec<f64> = notes
        .iter()
        .filter(|n| n.end - n.start > EPSILON)
        .flat_map(|n| [n.start, n.end])
        .collect();
    boundaries.sort_by(f64::total_cmp);
    boundaries.dedup_by(|a, b| (*a - *b).abs() < EPSILON);
    // Sweep the slices in order: `sounding` holds the notes that have started and can still
    // cover a slice, so a long score is not searched from the start for every slice.
    let mut order: Vec<&JoinedNote> = notes.iter().collect();
    order.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut upcoming = order.into_iter().peekable();
    let mut sounding: Vec<&JoinedNote> = Vec::new();
    let mut parts: Vec<usize> = Vec::new();
    let voices: Vec<f64> = boundaries
        .windows(2)
        .filter_map(|w| {
            while let Some(note) = upcoming.next_if(|n| n.start <= w[0] + EPSILON) {
                sounding.push(note);
            }
            sounding.retain(|n| n.end >= w[1] - EPSILON);
            parts.clear();
            parts.extend(sounding.iter().map(|n| n.part));
            parts.sort_unstable();
            parts.dedup();
            (!parts.is_empty()).then_some(parts.len() as f64)
        })
        .collect();
    push(
        "T1",
        "MaximumNumberOfIndependentVoices",
        one(voices.iter().copied().fold(0.0, f64::max)),
    );
    push(
        "T2",
        "AverageNumberOfIndependentVoices",
        (!voices.is_empty()).then(|| vec![voices.iter().sum::<f64>() / voices.len() as f64]),
    );
    push(
        "T3",
        "VariabilityOfNumberOfIndependentVoices",
        (!voices.is_empty()).then(|| vec![pstdev(&voices)]),
    );
}
