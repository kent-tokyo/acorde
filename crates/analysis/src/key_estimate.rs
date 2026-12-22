use super::*;

/// Backwards-compatible name for the complete score analysis pass.
pub fn analyze_chords(score: &Score) -> AnalysisResult {
    analyze_score(score)
}

/// Analyze a finite batch in input order.
pub fn analyze_batch(scores: &[Score]) -> Vec<AnalysisResult> {
    scores.iter().map(analyze_score).collect()
}

/// Analyze scores lazily, one result per input score.
pub fn analyze_stream<I>(scores: I) -> impl Iterator<Item = AnalysisResult>
where
    I: IntoIterator<Item = Score>,
{
    scores.into_iter().map(|score| analyze_score(&score))
}

/// Estimate major/minor keys from pitch coverage, preserving tied candidates.
pub fn estimate_keys(score: &Score) -> Vec<KeyEstimate> {
    estimate_key_candidates(score, true)
}

pub(super) fn estimate_key_candidates(score: &Score, only_best_coverage: bool) -> Vec<KeyEstimate> {
    let mut pitches = Vec::new();
    let mut evidence = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        if note.is_rest {
                            continue;
                        }
                        let duration_beats = note.beats().max(0.0);
                        pitches.extend(note.pitches.iter().map(|pitch| (pitch, duration_beats)));
                        if !note.pitches.is_empty() {
                            evidence.push(NoteAddr {
                                part: part_index,
                                staff: staff_index,
                                measure: measure_index,
                                voice: voice_index,
                                note: note_index,
                            });
                        }
                    }
                }
            }
        }
    }
    if pitches.is_empty() {
        return Vec::new();
    }
    let total_pitches = pitches.len();
    let total_duration_beats: f64 = pitches.iter().map(|(_, beats)| *beats).sum();
    let mut candidates = Vec::with_capacity(30);
    for fifths in -7..=7 {
        for mode in ["major", "minor"] {
            let key = KeySignature {
                fifths,
                mode: mode.to_string(),
            };
            let covered = pitches
                .iter()
                .filter(|(pitch, _)| key.contains_pitch(pitch))
                .count();
            let weighted_covered_beats = pitches
                .iter()
                .filter(|(pitch, _)| key.contains_pitch(pitch))
                .map(|(_, beats)| *beats)
                .sum::<f64>();
            candidates.push((key, covered, weighted_covered_beats));
        }
    }
    candidates.sort_by(
        |(left_key, left_score, left_weight), (right_key, right_score, right_weight)| {
            right_weight
                .total_cmp(left_weight)
                .then_with(|| right_score.cmp(left_score))
                .then_with(|| left_key.fifths.abs().cmp(&right_key.fifths.abs()))
                .then_with(|| left_key.fifths.cmp(&right_key.fifths))
                .then_with(|| left_key.mode.cmp(&right_key.mode))
        },
    );
    let best_weight = candidates[0].2;
    candidates
        .into_iter()
        .take_while(|(_, _, weighted)| {
            !only_best_coverage || weighted.total_cmp(&best_weight).is_eq()
        })
        .map(
            |(key, covered_pitches, weighted_covered_beats)| KeyEstimate {
                key,
                covered_pitches,
                total_pitches,
                weighted_covered_beats,
                total_duration_beats,
                confidence: if total_duration_beats > 0.0 {
                    ((weighted_covered_beats / total_duration_beats * 100.0).round() as u8).min(100)
                } else {
                    0
                },
                rule_id: "duration-weighted-diatonic-pitch-coverage".to_string(),
                evidence: evidence.clone(),
            },
        )
        .collect()
}

/// Rank the equal-coverage candidates from [`estimate_keys`] by tonal profile.
///
/// This opt-in ranking preserves the candidate set and the legacy coverage
/// `confidence` value. The first candidate is a profile preference, not a
/// probability or a claim that a score has one unambiguous tonal center.
/// Microtonal input leaves the original order unchanged.
pub fn estimate_keys_with_tonal_profile(score: &Score) -> Vec<KeyEstimate> {
    let mut estimates = estimate_keys(score);
    rank_key_estimates_by_tonal_profile(
        score,
        &mut estimates,
        &KRUMHANSL_MAJOR,
        &KRUMHANSL_MINOR,
        "duration-weighted-diatonic-pitch-coverage+krumhansl-profile-ranking",
    );
    estimates
}

/// Rank all major/minor key spellings by the Aarden-Essen tonal profile.
///
/// This uses the profile behind music21 10.5.2's `analyze("key")`, while
/// preserving Acorde's own input model and key spellings. Unlike
/// [`estimate_keys_with_tonal_profile`], chromatic notes do not discard a key
/// before the profile is evaluated. `confidence` still means diatonic coverage,
/// not probability. Microtonal or uniform input falls back to the legacy set.
pub fn estimate_keys_with_aarden_essen_profile(score: &Score) -> Vec<KeyEstimate> {
    let mut estimates = estimate_key_candidates(score, false);
    if !rank_key_estimates_by_tonal_profile(
        score,
        &mut estimates,
        &AARDEN_ESSEN_MAJOR,
        &AARDEN_ESSEN_MINOR,
        "duration-weighted-aarden-essen-profile-ranking",
    ) {
        return estimate_keys(score);
    }
    estimates
}

// Major/minor weights are indexed from the tonic. The Aarden-Essen constants
// match music21 10.5.2's AardenEssen.getWeights implementation.
pub(super) const KRUMHANSL_MAJOR: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
pub(super) const KRUMHANSL_MINOR: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];
pub(super) const AARDEN_ESSEN_MAJOR: [f64; 12] = [
    17.7661, 0.145624, 14.9265, 0.160186, 19.8049, 11.3587, 0.291248, 22.062, 0.145624, 8.15494,
    0.232998, 4.95122,
];
pub(super) const AARDEN_ESSEN_MINOR: [f64; 12] = [
    18.2648, 0.737619, 14.0499, 16.8599, 0.702494, 14.4362, 0.702494, 18.6161, 4.56621, 1.93186,
    7.37619, 1.75623,
];

pub(super) fn rank_key_estimates_by_tonal_profile(
    score: &Score,
    estimates: &mut [KeyEstimate],
    major: &[f64; 12],
    minor: &[f64; 12],
    rule_id: &str,
) -> bool {
    if estimates.len() < 2 {
        return false;
    }

    let mut pitch_classes = [0.0_f64; 12];
    for part in &score.parts {
        for staff in &part.staves {
            for measure in &staff.measures {
                for voice in &measure.voices {
                    for note in voice {
                        if note.is_rest {
                            continue;
                        }
                        let beats = note.beats();
                        if !beats.is_finite() || beats <= 0.0 {
                            continue;
                        }
                        for pitch in &note.pitches {
                            if pitch.microtone_cents != 0 {
                                return false;
                            }
                            pitch_classes[pitch.to_midi().rem_euclid(12) as usize] += beats;
                        }
                    }
                }
            }
        }
    }
    let observed_mean = pitch_classes.iter().sum::<f64>() / 12.0;
    let observed_variance = pitch_classes
        .iter()
        .map(|value| (value - observed_mean).powi(2))
        .sum::<f64>();
    if observed_variance <= 0.0 {
        return false;
    }
    let correlation = |estimate: &KeyEstimate| {
        let weights = if estimate.key.mode == "minor" {
            minor
        } else {
            major
        };
        let tonic = (estimate.key.fifths * 7 + if estimate.key.mode == "minor" { 9 } else { 0 })
            .rem_euclid(12) as usize;
        let profile_mean = weights.iter().sum::<f64>() / 12.0;
        let profile_variance = weights
            .iter()
            .map(|value| (value - profile_mean).powi(2))
            .sum::<f64>();
        let covariance = pitch_classes
            .iter()
            .enumerate()
            .map(|(class, value)| {
                (value - observed_mean) * (weights[(class + 12 - tonic) % 12] - profile_mean)
            })
            .sum::<f64>();
        covariance / (observed_variance * profile_variance).sqrt()
    };
    estimates.sort_by(|left, right| correlation(right).total_cmp(&correlation(left)));
    for estimate in estimates {
        estimate.rule_id = rule_id.to_string();
    }
    true
}

/// Estimate a key for each physical measure from a centered pitch-class window.
///
/// `radius` counts measures on either side. Durations in all parts and staves
/// contribute equally; the first staff's written key signature breaks ties
/// between enharmonic spellings. The result has one position per measure, so
/// it cannot resolve a modulation within a measure. Empty or uniform windows
/// yield no estimate. The correlation is not a confidence probability.
pub fn estimate_local_keys_with_aarden_essen_profile(
    score: &Score,
    radius: usize,
) -> Vec<LocalKeyEstimate> {
    let measure_count = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0);
    let mut histograms = vec![[0.0_f64; 12]; measure_count];
    for part in &score.parts {
        for staff in &part.staves {
            for (index, measure) in staff.measures.iter().enumerate() {
                for voice in &measure.voices {
                    for note in voice {
                        if note.is_rest || note.is_unpitched {
                            continue;
                        }
                        let beats = note.beats();
                        if !beats.is_finite() || beats <= 0.0 {
                            continue;
                        }
                        for pitch in &note.pitches {
                            if pitch.microtone_cents == 0 {
                                histograms[index][pitch.to_midi().rem_euclid(12) as usize] += beats;
                            }
                        }
                    }
                }
            }
        }
    }
    let written_measures = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map(|staff| staff.measures.as_slice())
        .unwrap_or(&[]);
    let mut reference_fifths = 0_i8;
    let mut estimates = Vec::with_capacity(measure_count);
    for measure in 0..measure_count {
        if let Some(key) = written_measures
            .get(measure)
            .and_then(|written| written.key_sig.as_ref())
        {
            reference_fifths = key.fifths;
        }
        let start = measure.saturating_sub(radius);
        let end = measure
            .saturating_add(radius)
            .saturating_add(1)
            .min(measure_count);
        let mut observed = [0.0_f64; 12];
        for histogram in &histograms[start..end] {
            for (class, weight) in histogram.iter().enumerate() {
                observed[class] += weight;
            }
        }
        let observed_mean = observed.iter().sum::<f64>() / 12.0;
        let observed_variance = observed
            .iter()
            .map(|weight| (weight - observed_mean).powi(2))
            .sum::<f64>();
        if observed_variance <= 0.0 {
            continue;
        }
        let mut best: Option<(f64, i8, &str)> = None;
        for fifths in -7_i8..=7 {
            for mode in ["major", "minor"] {
                let weights = if mode == "minor" {
                    &AARDEN_ESSEN_MINOR
                } else {
                    &AARDEN_ESSEN_MAJOR
                };
                let tonic = (i32::from(fifths) * 7 + if mode == "minor" { 9 } else { 0 })
                    .rem_euclid(12) as usize;
                let profile_mean = weights.iter().sum::<f64>() / 12.0;
                let profile_variance = weights
                    .iter()
                    .map(|weight| (weight - profile_mean).powi(2))
                    .sum::<f64>();
                let covariance = observed
                    .iter()
                    .enumerate()
                    .map(|(class, weight)| {
                        (weight - observed_mean)
                            * (weights[(class + 12 - tonic) % 12] - profile_mean)
                    })
                    .sum::<f64>();
                let correlation = covariance / (observed_variance * profile_variance).sqrt();
                let better = best.is_none_or(|(best_correlation, best_fifths, best_mode)| {
                    correlation.total_cmp(&best_correlation).is_gt()
                        || (correlation.total_cmp(&best_correlation).is_eq()
                            && (
                                (i16::from(fifths) - i16::from(reference_fifths)).abs(),
                                i16::from(fifths).abs(),
                                fifths,
                                std::cmp::Reverse(mode),
                            ) < (
                                (i16::from(best_fifths) - i16::from(reference_fifths)).abs(),
                                i16::from(best_fifths).abs(),
                                best_fifths,
                                std::cmp::Reverse(best_mode),
                            ))
                });
                if better {
                    best = Some((correlation, fifths, mode));
                }
            }
        }
        if let Some((profile_correlation, fifths, mode)) = best {
            estimates.push(LocalKeyEstimate {
                measure,
                window_start: start,
                window_end_exclusive: end,
                key: KeySignature {
                    fifths,
                    mode: mode.to_string(),
                },
                profile_correlation,
                rule_id: "centered-aarden-essen-local-window".to_string(),
            });
        }
    }
    estimates
}

/// Radius, in measures, of the pitch-class window scored for each measure of a key path.
pub const LOCAL_KEY_PATH_RADIUS_MEASURES: usize = 1;
/// Path cost of changing key between adjacent measures, in correlation units.
pub const LOCAL_KEY_PATH_CHANGE_COST: f64 = 1.5;
/// Extra path cost for each fifth between adjacent keys' tonics (minor counts three fifths sharp).
pub const LOCAL_KEY_PATH_FIFTH_COST: f64 = 0.1;

/// Estimate one key per physical measure as the best-scoring path through all measures.
///
/// Each measure scores every major and minor key (`-7..=7` fifths) by the
/// Pearson correlation of a duration-weighted pitch-class window of
/// [`LOCAL_KEY_PATH_RADIUS_MEASURES`] measures on each side with the
/// Aarden-Essen profile. A Viterbi pass then picks the key sequence with the
/// highest total score, charging [`LOCAL_KEY_PATH_CHANGE_COST`] plus
/// [`LOCAL_KEY_PATH_FIFTH_COST`] per fifth of tonic distance at every key
/// change. A key therefore changes only when the music supports the new key
/// for long enough to pay for the change. A tiny penalty for distance from
/// the first staff's written key signature breaks enharmonic ties. Measures
/// with no pitched notes and uniform windows score every key equally and
/// inherit the surrounding path, so every measure of a score with pitched
/// notes receives an estimate; a score with no pitched notes yields none.
/// The constants were chosen on inspected When in Rome development works.
/// The result cannot resolve a modulation within a measure, and the reported
/// correlation is that measure's window score for the chosen key, not a
/// confidence probability.
pub fn estimate_local_key_path_with_aarden_essen_profile(score: &Score) -> Vec<LocalKeyEstimate> {
    local_key_path(
        score,
        (&AARDEN_ESSEN_MAJOR, &AARDEN_ESSEN_MINOR),
        LocalKeyPathCosts {
            radius: LOCAL_KEY_PATH_RADIUS_MEASURES,
            change: LOCAL_KEY_PATH_CHANGE_COST,
            fifth: LOCAL_KEY_PATH_FIFTH_COST,
        },
        "aarden-essen-local-key-path",
    )
}

/// Radius, in measures, of the pitch-class window of [`estimate_local_key_regions`].
pub const LOCAL_KEY_REGIONS_RADIUS_MEASURES: usize = 0;
/// Key-change cost of [`estimate_local_key_regions`], in correlation units.
pub const LOCAL_KEY_REGIONS_CHANGE_COST: f64 = 1.0;
/// Extra cost per fifth of tonic distance at a key change in [`estimate_local_key_regions`].
pub const LOCAL_KEY_REGIONS_FIFTH_COST: f64 = 0.3;

pub(super) const BELLMAN_BUDGE_MAJOR: [f64; 12] = [
    16.80, 0.86, 12.95, 1.41, 13.49, 11.93, 1.25, 20.28, 1.80, 8.04, 0.62, 10.57,
];
pub(super) const BELLMAN_BUDGE_MINOR: [f64; 12] = [
    18.16, 0.69, 12.99, 13.34, 1.07, 11.15, 1.38, 21.07, 7.49, 1.53, 0.92, 10.21,
];

/// Estimate one key per physical measure as a path of key regions.
///
/// This is the key path of [`estimate_local_key_path_with_aarden_essen_profile`]
/// with the Bellman-Budge profiles (Bellman 2005, chord-based major and minor
/// key profiles), each measure scored on its own
/// ([`LOCAL_KEY_REGIONS_RADIUS_MEASURES`]), a lower change cost
/// ([`LOCAL_KEY_REGIONS_CHANGE_COST`]) and a higher cost per fifth of tonic
/// distance ([`LOCAL_KEY_REGIONS_FIFTH_COST`]), so short regions in closely
/// related keys are found and distant jumps stay rare. The profile and costs
/// were chosen on the DCML development corpora (Corelli, Schumann
/// *Kinderszenen*, Chopin mazurkas, Grieg *Lyric Pieces*, Tchaikovsky *The
/// Seasons*, Dvořák *Silhouettes*): 27,876 of 37,199 labelled positions carry
/// the annotated local key, against 23,728 for music21's floating-key
/// analysis at its best window. Like the path method it cannot resolve a
/// modulation within a measure.
pub fn estimate_local_key_regions(score: &Score) -> Vec<LocalKeyEstimate> {
    local_key_path(
        score,
        (&BELLMAN_BUDGE_MAJOR, &BELLMAN_BUDGE_MINOR),
        LocalKeyPathCosts {
            radius: LOCAL_KEY_REGIONS_RADIUS_MEASURES,
            change: LOCAL_KEY_REGIONS_CHANGE_COST,
            fifth: LOCAL_KEY_REGIONS_FIFTH_COST,
        },
        "bellman-budge-local-key-regions",
    )
}

#[derive(Clone, Copy)]
pub(super) struct LocalKeyPathCosts {
    pub(super) radius: usize,
    pub(super) change: f64,
    pub(super) fifth: f64,
}

pub(super) fn local_key_path(
    score: &Score,
    profiles: (&[f64; 12], &[f64; 12]),
    costs: LocalKeyPathCosts,
    rule_id: &str,
) -> Vec<LocalKeyEstimate> {
    let histograms = local_key_measure_histograms(score);
    let measure_count = histograms.len();
    if histograms
        .iter()
        .all(|histogram| histogram.iter().all(|weight| *weight == 0.0))
    {
        return Vec::new();
    }
    let reference = local_key_reference_fifths(score, measure_count);
    let candidates: Vec<(i8, &str)> = (-7_i8..=7)
        .flat_map(|fifths| [(fifths, "major"), (fifths, "minor")])
        .collect();
    let radius = costs.radius;
    let mut windows = Vec::with_capacity(measure_count);
    let mut emissions = Vec::with_capacity(measure_count);
    for (measure, written_fifths) in reference.iter().copied().enumerate() {
        let start = measure.saturating_sub(radius);
        let end = measure
            .saturating_add(radius)
            .saturating_add(1)
            .min(measure_count);
        let mut observed = [0.0_f64; 12];
        for histogram in &histograms[start..end] {
            for (class, weight) in histogram.iter().enumerate() {
                observed[class] += weight;
            }
        }
        let correlations: Vec<Option<f64>> = candidates
            .iter()
            .map(|(fifths, mode)| profile_correlation(&observed, profiles, *fifths, mode))
            .collect();
        let scores = candidates
            .iter()
            .zip(&correlations)
            .map(|((fifths, _), correlation)| {
                let spelling = f64::from((i16::from(*fifths) - i16::from(written_fifths)).abs());
                correlation.unwrap_or(-1.0) - 0.001 * spelling
            })
            .collect::<Vec<_>>();
        windows.push((start, end, correlations));
        emissions.push(scores);
    }
    let transition = |from: usize, to: usize| {
        if from == to {
            return 0.0;
        }
        let tonic =
            |(fifths, mode): (i8, &str)| i16::from(fifths) + if mode == "minor" { 3 } else { 0 };
        costs.change
            + costs.fifth * f64::from((tonic(candidates[from]) - tonic(candidates[to])).abs())
    };
    let mut totals = emissions[0].clone();
    let mut back = Vec::with_capacity(measure_count.saturating_sub(1));
    for scores in &emissions[1..] {
        let mut next = Vec::with_capacity(candidates.len());
        let mut pointers = Vec::with_capacity(candidates.len());
        for (to, score) in scores.iter().enumerate() {
            let mut best = 0;
            let mut best_total = totals[0] - transition(0, to);
            for (from, total) in totals.iter().enumerate().skip(1) {
                let candidate = total - transition(from, to);
                if candidate > best_total {
                    best = from;
                    best_total = candidate;
                }
            }
            next.push(best_total + score);
            pointers.push(best);
        }
        totals = next;
        back.push(pointers);
    }
    let mut state = 0;
    for (index, total) in totals.iter().enumerate() {
        if *total > totals[state] {
            state = index;
        }
    }
    let mut path = vec![state; measure_count];
    for measure in (1..measure_count).rev() {
        state = back[measure - 1][state];
        path[measure - 1] = state;
    }
    path.into_iter()
        .zip(windows)
        .enumerate()
        .map(|(measure, (state, (start, end, correlations)))| {
            let (fifths, mode) = candidates[state];
            LocalKeyEstimate {
                measure,
                window_start: start,
                window_end_exclusive: end,
                key: KeySignature {
                    fifths,
                    mode: mode.to_string(),
                },
                profile_correlation: correlations[state].unwrap_or(0.0),
                rule_id: rule_id.to_string(),
            }
        })
        .collect()
}

pub(super) fn local_key_measure_histograms(score: &Score) -> Vec<[f64; 12]> {
    let measure_count = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0);
    let mut histograms = vec![[0.0_f64; 12]; measure_count];
    for part in &score.parts {
        for staff in &part.staves {
            for (index, measure) in staff.measures.iter().enumerate() {
                for voice in &measure.voices {
                    for note in voice {
                        if note.is_rest || note.is_unpitched {
                            continue;
                        }
                        let beats = note.beats();
                        if !beats.is_finite() || beats <= 0.0 {
                            continue;
                        }
                        for pitch in &note.pitches {
                            if pitch.microtone_cents == 0 {
                                histograms[index][pitch.to_midi().rem_euclid(12) as usize] += beats;
                            }
                        }
                    }
                }
            }
        }
    }
    histograms
}

pub(super) fn local_key_reference_fifths(score: &Score, measure_count: usize) -> Vec<i8> {
    let written = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map(|staff| staff.measures.as_slice())
        .unwrap_or(&[]);
    let mut reference = 0_i8;
    (0..measure_count)
        .map(|measure| {
            if let Some(key) = written.get(measure).and_then(|m| m.key_sig.as_ref()) {
                reference = key.fifths;
            }
            reference
        })
        .collect()
}

pub(super) fn profile_correlation(
    observed: &[f64; 12],
    (major, minor): (&[f64; 12], &[f64; 12]),
    fifths: i8,
    mode: &str,
) -> Option<f64> {
    let observed_mean = observed.iter().sum::<f64>() / 12.0;
    let observed_variance = observed
        .iter()
        .map(|weight| (weight - observed_mean).powi(2))
        .sum::<f64>();
    if observed_variance <= 0.0 {
        return None;
    }
    let weights = if mode == "minor" { minor } else { major };
    let tonic =
        (i32::from(fifths) * 7 + if mode == "minor" { 9 } else { 0 }).rem_euclid(12) as usize;
    let profile_mean = weights.iter().sum::<f64>() / 12.0;
    let profile_variance = weights
        .iter()
        .map(|weight| (weight - profile_mean).powi(2))
        .sum::<f64>();
    let covariance = observed
        .iter()
        .enumerate()
        .map(|(class, weight)| {
            (weight - observed_mean) * (weights[(class + 12 - tonic) % 12] - profile_mean)
        })
        .sum::<f64>();
    Some(covariance / (observed_variance * profile_variance).sqrt())
}
