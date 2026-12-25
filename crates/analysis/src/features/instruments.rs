//! Instrument features (I).

use super::*;

pub(super) fn push(
    features: &mut Vec<FeatureValue>,
    score: &Score,
    staff_note_counts: &[usize],
    pitch_count: usize,
) {
    let mut push = pusher(features);
    // Instruments (music21 `partitionByInstrument`: staves grouped by
    // instrument name, each group keeping one instrument's MIDI program).
    let groups = instrument_groups(score, staff_note_counts);
    let sounding: Vec<&InstrumentGroup> = groups.iter().filter(|g| g.notes > 0).collect();
    let all_programs = sounding.iter().all(|g| g.program.is_some());
    push(
        "I1",
        "PitchedInstrumentsPresent",
        all_programs.then(|| {
            let mut vector = vec![0.0; 128];
            for group in &sounding {
                vector[usize::from(group.program.unwrap_or(0).min(127))] = 1.0;
            }
            vector
        }),
    );
    push(
        "I3",
        "NotePrevalenceOfPitchedInstruments",
        all_programs.then(|| {
            let mut vector = vec![0.0; 128];
            for group in &sounding {
                vector[usize::from(group.program.unwrap_or(0))] =
                    group.notes as f64 / pitch_count as f64;
            }
            vector
        }),
    );
    push(
        "I6",
        "VariabilityOfNotePrevalenceOfPitchedInstruments",
        (pitch_count > 0 && !sounding.is_empty()).then(|| {
            let shares: Vec<f64> = sounding
                .iter()
                .map(|g| g.notes as f64 / pitch_count as f64)
                .collect();
            vec![pstdev(&shares)]
        }),
    );
    push(
        "I8",
        "NumberOfPitchedInstruments",
        one(sounding.len() as f64),
    );
    for (id, name, programs) in INSTRUMENT_FRACTIONS {
        push(
            id,
            name,
            (pitch_count > 0).then(|| {
                let count: usize = groups
                    .iter()
                    .filter(|g| g.program.is_some_and(|p| programs.contains(&p)))
                    .map(|g| g.notes)
                    .sum();
                vec![count as f64 / pitch_count as f64]
            }),
        );
    }
}
