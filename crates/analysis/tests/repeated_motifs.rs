use acorde_analysis::{
    MotifFeature, MotifSearchError, MotifSearchOptions, RepeatedMotif, find_repeated_motifs,
};
use acorde_core::{Duration, Note, Pitch, Score, Step};

/// A score whose first voice holds `bars`; `None` is a rest.
fn score(bars: &[&[Option<(u8, Duration)>]]) -> Score {
    let mut score = Score::default();
    let measures = &mut score.parts[0].staves[0].measures;
    let template = measures[0].clone();
    measures.resize(bars.len(), template);
    for (measure, bar) in measures.iter_mut().zip(bars) {
        measure.voices = Default::default();
        measure.voices[0] = bar
            .iter()
            .map(|note| match note {
                Some((midi, duration)) => {
                    Note::new(Pitch::from_midi(*midi, false), duration.clone())
                }
                None => Note::rest(Duration::Quarter),
            })
            .collect();
    }
    score
}

fn quarters(pitches: &[u8]) -> Vec<Option<(u8, Duration)>> {
    pitches
        .iter()
        .map(|&midi| Some((midi, Duration::Quarter)))
        .collect()
}

fn options(feature: MotifFeature) -> MotifSearchOptions {
    let mut options = MotifSearchOptions::default();
    options.feature = feature;
    options
}

fn find(score: &Score, options: &MotifSearchOptions) -> Vec<RepeatedMotif> {
    find_repeated_motifs(score, options).unwrap()
}

#[test]
fn finds_the_longest_transposed_repeat() {
    let score = score(&[
        &quarters(&[60, 62, 64, 65, 67]),
        &quarters(&[50]),
        &quarters(&[67, 69, 71, 72, 74]),
    ]);
    let motifs = find(&score, &MotifSearchOptions::default());
    assert_eq!(motifs.len(), 1, "{motifs:?}");
    assert_eq!(motifs[0].note_count, 5);
    assert_eq!(motifs[0].intervals_cents, [200, 200, 100, 200]);
    assert!(motifs[0].durations_beats.is_empty());
    assert_eq!(motifs[0].occurrences.len(), 2);
    assert_eq!(motifs[0].occurrences[1].start.measure, 2);
    assert_eq!(motifs[0].occurrences[1].evidence.len(), 5);
}

#[test]
fn rhythm_and_combined_features_differ() {
    let (q, e) = (Duration::Quarter, Duration::Eighth);
    let first = [
        Some((60, q.clone())),
        Some((62, e.clone())),
        Some((64, e.clone())),
        Some((60, q.clone())),
    ];
    let second = [
        Some((70, q.clone())),
        Some((65, e.clone())),
        Some((71, e)),
        Some((55, q)),
    ];
    let score = score(&[&first, &[None], &second]);
    let rhythm = find(&score, &options(MotifFeature::Rhythm));
    assert_eq!(rhythm[0].note_count, 4);
    assert_eq!(rhythm[0].durations_beats, [1.0, 0.5, 0.5, 1.0]);
    assert!(rhythm[0].intervals_cents.is_empty());
    assert!(find(&score, &options(MotifFeature::Interval)).is_empty());
    assert!(find(&score, &options(MotifFeature::IntervalRhythm)).is_empty());
}

#[test]
fn a_rest_ends_a_motif() {
    let mut notes = quarters(&[60, 62, 64, 65]);
    notes.insert(2, None);
    let score = score(&[&notes, &notes]);
    assert!(find(&score, &MotifSearchOptions::default()).is_empty());
}

#[test]
fn a_tied_note_counts_once() {
    let mut tied = score(&[
        &quarters(&[60, 62, 62, 64]),
        &[None],
        &quarters(&[60, 62, 64]),
    ]);
    let voice = &mut tied.parts[0].staves[0].measures[0].voices[0];
    voice[1].tie_start = true;
    voice[2].tie_end = true;
    let motifs = find(&tied, &MotifSearchOptions::default());
    assert_eq!(motifs[0].note_count, 3);
    assert_eq!(motifs[0].occurrences[0].evidence.len(), 4);
    assert!(find(&tied, &options(MotifFeature::Rhythm)).is_empty());
}

#[test]
fn occurrences_share_no_note() {
    let score = score(&[&quarters(&[60; 9])]);
    let motifs = find(&score, &MotifSearchOptions::default());
    assert_eq!(motifs[0].note_count, 4);
    assert_eq!(motifs[0].occurrences.len(), 2);
}

#[test]
fn voices_are_compared_only_when_asked() {
    let mut score = score(&[&quarters(&[60, 62, 64, 65])]);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[1] = [48, 50, 52, 53]
        .map(|midi| Note::new(Pitch::from_midi(midi, false), Duration::Quarter))
        .to_vec();
    let mut options = MotifSearchOptions::default();
    assert!(find(&score, &options).is_empty());
    options.across_voices = true;
    let motifs = find(&score, &options);
    assert_eq!(motifs[0].note_count, 4);
    assert_eq!(motifs[0].occurrences[1].start.voice, 1);
}

#[test]
fn refuses_unusable_options() {
    let score = Score::default();
    let mut options = MotifSearchOptions::default();
    options.min_notes = 1;
    assert_eq!(
        find_repeated_motifs(&score, &options),
        Err(MotifSearchError::InvalidLength)
    );
    options.min_notes = 3;
    options.max_notes = 257;
    assert_eq!(
        find_repeated_motifs(&score, &options),
        Err(MotifSearchError::InvalidLength)
    );
    options.max_notes = 64;
    options.min_occurrences = 1;
    assert_eq!(
        find_repeated_motifs(&score, &options),
        Err(MotifSearchError::InvalidOccurrences)
    );
}

/// Compare with trying every passage against every other.
#[test]
fn agrees_with_brute_force() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |bound: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % bound
    };
    for round in 0..600 {
        let notes: Vec<Option<(u8, Duration)>> = (0..2 + random(28))
            .map(|_| {
                (random(9) != 0).then(|| {
                    let duration = if random(3) == 0 {
                        Duration::Eighth
                    } else {
                        Duration::Quarter
                    };
                    (60 + random(2 + round % 3) as u8, duration)
                })
            })
            .collect();
        let score = score(&[&notes]);
        let feature = [
            MotifFeature::Interval,
            MotifFeature::Rhythm,
            MotifFeature::IntervalRhythm,
        ][round as usize % 3];
        let mut options = options(feature);
        options.min_notes = 2;
        options.min_occurrences = 2 + (round as usize / 3) % 2;
        options.max_notes = if round % 5 == 0 { 4 } else { 64 };
        options.max_results = 10_000;
        let motifs = find(&score, &options);

        let key = |from: usize, length: usize| {
            let passage: Option<Vec<_>> = notes[from..from + length].iter().cloned().collect();
            passage.map(|passage| {
                let intervals: Vec<i32> = passage
                    .windows(2)
                    .map(|p| i32::from(p[1].0) - i32::from(p[0].0))
                    .collect();
                let durations: Vec<bool> =
                    passage.iter().map(|n| n.1 == Duration::Eighth).collect();
                match feature {
                    MotifFeature::Interval => (intervals, Vec::new()),
                    MotifFeature::Rhythm => (Vec::new(), durations),
                    _ => (intervals, durations),
                }
            })
        };
        let covered = |from: usize, length: usize| {
            motifs.iter().any(|motif| {
                motif.occurrences.iter().any(|o| {
                    o.start.note <= from && from + length <= o.start.note + motif.note_count
                })
            })
        };
        let mut longest = 0;
        for length in 2..=options.max_notes.min(notes.len()) {
            for from in 0..=notes.len() - length {
                let Some(wanted) = key(from, length) else {
                    continue;
                };
                let mut free = 0;
                let mut count = 0;
                for at in 0..=notes.len() - length {
                    if at >= free && key(at, length).as_ref() == Some(&wanted) {
                        count += 1;
                        free = at + length;
                    }
                }
                if count >= options.min_occurrences {
                    longest = length;
                    let first = (0..=from)
                        .find(|&at| key(at, length).as_ref() == Some(&wanted))
                        .unwrap();
                    assert!(
                        covered(first, length),
                        "round {round}: {notes:?} {motifs:?}"
                    );
                }
            }
        }
        assert_eq!(
            motifs.first().map_or(0, |m| m.note_count),
            longest,
            "round {round}: {notes:?}"
        );
        for motif in &motifs {
            let starts: Vec<usize> = motif.occurrences.iter().map(|o| o.start.note).collect();
            assert!(starts.len() >= options.min_occurrences);
            assert!(starts.windows(2).all(|p| p[1] >= p[0] + motif.note_count));
            let wanted = key(starts[0], motif.note_count);
            assert!(wanted.is_some());
            assert!(starts.iter().all(|&at| key(at, motif.note_count) == wanted));
        }
    }
}

#[test]
fn searches_a_long_monotonous_line_quickly() {
    let bar = quarters(&[60; 50_000]);
    let mut score = score(&[&bar]);
    score.parts[0].staves[0].measures[0].voices[1] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let motifs = find(&score, &MotifSearchOptions::default());
    assert_eq!(motifs[0].note_count, 64);
}
