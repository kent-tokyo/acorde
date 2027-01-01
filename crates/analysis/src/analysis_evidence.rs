//! Claims about a passage, each tied to the notes it rests on.
//!
//! [`explain_passage`] gathers what the other analyses say about a range of bars into one shape,
//! so that a caller (for example a language model) can describe the passage and point at the
//! notes behind every statement. Nothing is generated beyond the analyses: a claim without
//! source notes is left out, and a correlation or a rule is never presented as a probability.

use crate::{
    MotifSearchError, MotifSearchOptions, SpelledKey, analyze_harmony, analyze_phrase_cadences,
    estimate_local_key_regions, find_repeated_motifs,
};
use acorde_core::{KeySignature, NoteAddr, Score};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Which claims [`explain_passage`] returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum EvidenceFocus {
    #[default]
    All,
    Harmony,
    Cadence,
    /// Local key and changes of key.
    Key,
    /// Measurements of what a player has to do.
    Difficulty,
    /// Repeated passages that touch the range.
    Similar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ClaimKind {
    Harmony,
    Cadence,
    Key,
    Difficulty,
    Similar,
}

/// How far a claim can be trusted, in the terms of the method that made it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type", content = "value")]
#[non_exhaustive]
pub enum Certainty {
    /// A model's probability.
    Probability(f64),
    /// A profile correlation, -1 to 1. Not a probability.
    Correlation(f64),
    /// A fixed rule matched; it carries no score.
    Rule,
    /// Counted or measured from the written notes.
    Measurement,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Claim {
    pub kind: ClaimKind,
    /// First and last physical measure (0-based) the claim is about.
    pub start_measure: usize,
    pub end_measure: usize,
    pub statement: String,
    /// Rule or model that produced it.
    pub method: String,
    pub certainty: Certainty,
    /// The notes behind the statement. Never empty.
    pub evidence: Vec<NoteAddr>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum EvidenceError {
    #[error("start measure {start} is after end measure {end}, or beyond the score")]
    InvalidRange { start: usize, end: usize },
    #[error(transparent)]
    Motif(#[from] MotifSearchError),
}

fn key_name(key: &KeySignature) -> String {
    let spelled = SpelledKey::from_key_signature(key);
    let accidental = match spelled.tonic.alter {
        -2 => "bb",
        -1 => "b",
        1 => "#",
        2 => "##",
        _ => "",
    };
    format!("{:?}{accidental} {}", spelled.tonic.step, key.mode)
}

/// Pitched notes written in one bar, across all parts.
fn notes_in_bar(score: &Score, measure: usize) -> Vec<NoteAddr> {
    let mut found = Vec::new();
    for (part, item) in score.parts.iter().enumerate() {
        for (staff, content) in item.staves.iter().enumerate() {
            let Some(bar) = content.measures.get(measure) else {
                continue;
            };
            for (voice, notes) in bar.voices.iter().enumerate() {
                for (note, entry) in notes.iter().enumerate() {
                    if !entry.is_rest && !entry.pitches.is_empty() {
                        found.push(NoteAddr {
                            part,
                            staff,
                            measure,
                            voice,
                            note,
                        });
                    }
                }
            }
        }
    }
    found
}

fn harmony(score: &Score, start: usize, end: usize, claims: &mut Vec<Claim>) {
    let analysis = analyze_harmony(score);
    for segment in analysis.segments {
        if segment.measure < start || segment.measure > end {
            continue;
        }
        claims.push(Claim {
            kind: ClaimKind::Harmony,
            start_measure: segment.measure,
            end_measure: segment.measure,
            statement: format!(
                "Beat {}: {} ({} {:?}, inversion {}) in {}",
                segment.beat + 1.0,
                segment.roman_numeral,
                segment.root,
                segment.quality,
                segment.inversion,
                key_name(&segment.key)
            ),
            method: analysis.model_id.clone(),
            certainty: Certainty::Probability(segment.probability),
            evidence: segment.evidence,
        });
    }
}

fn cadences(score: &Score, start: usize, end: usize, claims: &mut Vec<Claim>) {
    for cadence in analyze_phrase_cadences(score) {
        if cadence.measure < start || cadence.measure > end {
            continue;
        }
        claims.push(Claim {
            kind: ClaimKind::Cadence,
            start_measure: cadence.measure,
            end_measure: cadence.measure,
            statement: format!(
                "{:?} cadence on beat {} in {}",
                cadence.kind,
                cadence.beat + 1.0,
                key_name(&cadence.local_key)
            ),
            method: cadence.rule_id,
            certainty: Certainty::Rule,
            evidence: cadence.evidence,
        });
    }
}

fn keys(score: &Score, start: usize, end: usize, claims: &mut Vec<Claim>) {
    let estimates = estimate_local_key_regions(score);
    let mut first = 0;
    while first < estimates.len() {
        let mut last = first;
        while last + 1 < estimates.len() && estimates[last + 1].key == estimates[first].key {
            last += 1;
        }
        let (from, to) = (estimates[first].measure, estimates[last].measure);
        if from <= end && to >= start {
            let mean = estimates[first..=last]
                .iter()
                .map(|estimate| estimate.profile_correlation)
                .sum::<f64>()
                / (last - first + 1) as f64;
            let name = key_name(&estimates[first].key);
            let statement = match first.checked_sub(1) {
                Some(previous) => format!(
                    "Bars {}-{} are in {name}; the key changes from {} at bar {}",
                    from + 1,
                    to + 1,
                    key_name(&estimates[previous].key),
                    from + 1
                ),
                None => format!("Bars {}-{} are in {name}", from + 1, to + 1),
            };
            let (shown_from, shown_to) = (from.max(start), to.min(end));
            claims.push(Claim {
                kind: ClaimKind::Key,
                start_measure: shown_from,
                end_measure: shown_to,
                statement,
                method: estimates[first].rule_id.clone(),
                certainty: Certainty::Correlation(mean),
                evidence: (shown_from..=shown_to)
                    .flat_map(|measure| notes_in_bar(score, measure))
                    .collect(),
            });
        }
        first = last + 1;
    }
}

/// Per staff: the densest bar, the widest leap and the largest chord of the range.
fn difficulty(score: &Score, start: usize, end: usize, claims: &mut Vec<Claim>) {
    for (part, item) in score.parts.iter().enumerate() {
        for (staff, content) in item.staves.iter().enumerate() {
            let name = format!("{} staff {}", item.name, staff + 1);
            let mut densest: Option<(usize, Vec<NoteAddr>)> = None;
            let mut leap: Option<(i32, NoteAddr, NoteAddr)> = None;
            let mut chord: Option<(usize, NoteAddr)> = None;
            let mut previous: [Option<(i32, i32, NoteAddr)>; 4] = Default::default();
            for measure in start..=end {
                let Some(bar) = content.measures.get(measure) else {
                    break;
                };
                let mut attacks = Vec::new();
                for (voice, notes) in bar.voices.iter().enumerate() {
                    for (note, entry) in notes.iter().enumerate() {
                        if entry.is_rest || entry.pitches.is_empty() {
                            continue;
                        }
                        let address = NoteAddr {
                            part,
                            staff,
                            measure,
                            voice,
                            note,
                        };
                        if !entry.tie_end {
                            attacks.push(address.clone());
                        }
                        let cents = entry.pitches.iter().map(|p| p.to_midi_cents());
                        let (low, high) =
                            (cents.clone().min().unwrap_or(0), cents.max().unwrap_or(0));
                        if chord.as_ref().is_none_or(|c| entry.pitches.len() > c.0) {
                            chord = Some((entry.pitches.len(), address.clone()));
                        }
                        if let Some(Some((before_low, before_high, before))) = previous.get(voice) {
                            let distance = (low - before_low).abs().max((high - before_high).abs());
                            if leap.as_ref().is_none_or(|l| distance > l.0) {
                                leap = Some((distance, before.clone(), address.clone()));
                            }
                        }
                        if let Some(slot) = previous.get_mut(voice) {
                            *slot = Some((low, high, address));
                        }
                    }
                }
                if densest.as_ref().is_none_or(|d| attacks.len() > d.1.len()) {
                    densest = Some((measure, attacks));
                }
            }
            let mut push = |from: usize, to: usize, statement: String, evidence: Vec<NoteAddr>| {
                claims.push(Claim {
                    kind: ClaimKind::Difficulty,
                    start_measure: from,
                    end_measure: to,
                    statement,
                    method: "written-note-measurement-v1".into(),
                    certainty: Certainty::Measurement,
                    evidence,
                });
            };
            if let Some((measure, attacks)) = densest.filter(|d| !d.1.is_empty()) {
                push(
                    measure,
                    measure,
                    format!(
                        "{name}: bar {} is the busiest, with {} note attacks",
                        measure + 1,
                        attacks.len()
                    ),
                    attacks,
                );
            }
            if let Some((cents, from, to)) = leap.filter(|l| l.0 > 0) {
                push(
                    from.measure,
                    to.measure,
                    format!(
                        "{name}: widest leap is {} semitones, into bar {}",
                        f64::from(cents) / 100.0,
                        to.measure + 1
                    ),
                    vec![from, to],
                );
            }
            if let Some((size, address)) = chord.filter(|c| c.0 > 1) {
                push(
                    address.measure,
                    address.measure,
                    format!(
                        "{name}: largest chord has {size} notes, in bar {}",
                        address.measure + 1
                    ),
                    vec![address],
                );
            }
        }
    }
}

fn similar(
    score: &Score,
    start: usize,
    end: usize,
    claims: &mut Vec<Claim>,
) -> Result<(), EvidenceError> {
    let options = MotifSearchOptions {
        min_notes: 4,
        across_voices: true,
        ..Default::default()
    };
    for motif in find_repeated_motifs(score, &options)? {
        let touches = motif
            .occurrences
            .iter()
            .any(|o| o.start.measure <= end && o.end.measure >= start);
        if !touches {
            continue;
        }
        let places: Vec<_> = motif
            .occurrences
            .iter()
            .map(|o| format!("bar {} (part {})", o.start.measure + 1, o.start.part + 1))
            .collect();
        claims.push(Claim {
            kind: ClaimKind::Similar,
            start_measure: motif
                .occurrences
                .iter()
                .map(|o| o.start.measure)
                .min()
                .unwrap_or(start),
            end_measure: motif
                .occurrences
                .iter()
                .map(|o| o.end.measure)
                .max()
                .unwrap_or(end),
            statement: format!(
                "The same {}-note interval pattern is at {}",
                motif.note_count,
                places.join(", ")
            ),
            method: motif.rule_id,
            certainty: Certainty::Rule,
            evidence: motif
                .occurrences
                .into_iter()
                .flat_map(|o| o.evidence)
                .collect(),
        });
    }
    Ok(())
}

/// Explain bars `start..=end` (0-based physical measures). `end` past the last bar is clipped.
pub fn explain_passage(
    score: &Score,
    start: usize,
    end: usize,
    focus: EvidenceFocus,
) -> Result<Vec<Claim>, EvidenceError> {
    let count = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0);
    if start > end || start >= count {
        return Err(EvidenceError::InvalidRange { start, end });
    }
    let end = end.min(count - 1);
    let wants = |kind| focus == EvidenceFocus::All || focus == kind;
    let mut claims = Vec::new();
    if wants(EvidenceFocus::Key) {
        keys(score, start, end, &mut claims);
    }
    if wants(EvidenceFocus::Harmony) {
        harmony(score, start, end, &mut claims);
    }
    if wants(EvidenceFocus::Cadence) {
        cadences(score, start, end, &mut claims);
    }
    if wants(EvidenceFocus::Difficulty) {
        difficulty(score, start, end, &mut claims);
    }
    if wants(EvidenceFocus::Similar) {
        similar(score, start, end, &mut claims)?;
    }
    claims.retain(|claim| !claim.evidence.is_empty());
    Ok(claims)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Duration, Note, Pitch};

    fn score() -> Score {
        let mut score = Score::new("evidence", 120, 4, 4, 0, 2);
        for measure in &mut score.parts[0].staves[0].measures {
            measure.voices[0] = [60, 64, 67, 84]
                .map(|midi| Note::new(Pitch::from_midi(midi, false), Duration::Quarter))
                .into();
        }
        score
    }

    #[test]
    fn every_claim_points_at_real_notes() {
        let score = score();
        let claims = explain_passage(&score, 0, 99, EvidenceFocus::All).unwrap();
        assert!(!claims.is_empty());
        for claim in &claims {
            assert!(!claim.evidence.is_empty(), "{claim:?}");
            assert!(claim.start_measure <= claim.end_measure && claim.end_measure < 2);
            for address in &claim.evidence {
                assert!(
                    address.note
                        < score.parts[address.part].staves[address.staff].measures[address.measure]
                            .voices[address.voice]
                            .len()
                );
            }
        }
    }

    #[test]
    fn difficulty_measures_the_leap_and_repeats_are_found() {
        let claims = explain_passage(&score(), 0, 1, EvidenceFocus::Difficulty).unwrap();
        assert!(
            claims
                .iter()
                .any(|c| c.statement.contains("widest leap is 24 semitones")),
            "{claims:?}"
        );
        assert!(claims.iter().all(|c| c.certainty == Certainty::Measurement));
        let similar = explain_passage(&score(), 1, 1, EvidenceFocus::Similar).unwrap();
        assert!(!similar.is_empty());
    }

    #[test]
    fn a_bad_range_is_refused() {
        assert!(explain_passage(&score(), 2, 3, EvidenceFocus::All).is_err());
        assert!(explain_passage(&score(), 1, 0, EvidenceFocus::All).is_err());
    }
}
