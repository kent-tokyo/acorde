//! Bar lengths for importers of formats that do not state them.

use acorde_core::{Duration, MeasureLength, Note, Score, TimeSignature};

/// For formats without a bar length, a bar lasts as long as its longest voice on any staff.
/// Record that where it differs from the meter (a pickup or an irregular bar), and give an
/// empty bar a rest.
pub(crate) fn fit_lengths(score: &mut Score, measure_count: usize) {
    let mut meter = TimeSignature::default();
    for index in 0..measure_count {
        let staves = || score.parts.iter().flat_map(|p| &p.staves);
        if let Some(time) = staves()
            .filter_map(|s| s.measures.get(index))
            .find_map(|m| m.time_sig.as_ref())
        {
            meter = time.clone();
        }
        // A lone whole rest stands for the whole bar, whatever its length.
        let longest = staves()
            .filter_map(|s| s.measures.get(index))
            .flat_map(|m| &m.voices)
            .filter(|voice| !is_bar_rest(voice))
            .map(|voice| voice.iter().map(Note::beats).sum::<f64>())
            .fold(0.0, f64::max);
        let length = (longest > 0.0 && (longest - meter.total_beats()).abs() > 1e-6)
            .then(|| MeasureLength::from_beats(longest))
            .flatten();
        for staff in score.parts.iter_mut().flat_map(|p| &mut p.staves) {
            if let Some(measure) = staff.measures.get_mut(index) {
                measure.actual_length = length;
                if measure.voices.iter().all(Vec::is_empty) {
                    measure.voices[0].push(Note::rest(Duration::Whole));
                }
            }
        }
    }
}

fn is_bar_rest(voice: &[Note]) -> bool {
    matches!(voice, [rest] if rest.is_rest && rest.duration == Duration::Whole)
}
