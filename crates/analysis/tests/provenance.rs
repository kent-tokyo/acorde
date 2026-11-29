//! Every finding in every analysis category is explained at each note it cites.

use acorde_analysis::{AnalysisCategory, analysis_provenance, analyze_score};
use acorde_core::{Duration, Note, Pitch, Score, Step};

/// A dominant-to-tonic cadence, a crossed lower voice and a repeated melodic cell.
fn score() -> Score {
    let mut score = Score::new("provenance", 100, 4, 4, 0, 6);
    let bars = [
        [(Step::G, 3), (Step::B, 3), (Step::D, 4)],
        [(Step::C, 4), (Step::E, 4), (Step::G, 4)],
        [(Step::C, 4), (Step::D, 4), (Step::E, 4)],
        [(Step::C, 4), (Step::D, 4), (Step::E, 4)],
        [(Step::G, 3), (Step::B, 3), (Step::D, 4)],
        [(Step::C, 4), (Step::E, 4), (Step::G, 4)],
    ];
    for (measure, bar) in score.parts[0].staves[0].measures.iter_mut().zip(bars) {
        measure.voices[0] = bar
            .into_iter()
            .map(|(step, octave)| Note::new(Pitch::new(step, octave), Duration::Quarter))
            .chain([Note::rest(Duration::Quarter)])
            .collect();
        measure.voices[1] = vec![
            Note::new(Pitch::new(Step::C, 5), Duration::Half),
            Note::rest(Duration::Half),
        ];
    }
    score
}

#[test]
fn every_finding_is_explained_at_each_note_it_cites() {
    let analysis = analyze_score(&score());
    let mut findings: Vec<(AnalysisCategory, &str, &[acorde_core::NoteAddr])> = Vec::new();
    findings.extend(analysis.chords.iter().map(|f| {
        (
            AnalysisCategory::Chords,
            f.rule_id.as_str(),
            &f.evidence[..],
        )
    }));
    findings.extend(analysis.intervals.iter().map(|f| {
        (
            AnalysisCategory::Intervals,
            f.rule_id.as_str(),
            &f.evidence[..],
        )
    }));
    findings.extend(analysis.key_estimates.iter().map(|f| {
        (
            AnalysisCategory::KeyEstimates,
            f.rule_id.as_str(),
            &f.evidence[..],
        )
    }));
    findings.extend(analysis.cadence_candidates.iter().map(|f| {
        (
            AnalysisCategory::CadenceCandidates,
            f.rule_id.as_str(),
            &f.evidence[..],
        )
    }));
    findings.extend(analysis.voice_leading.iter().map(|f| {
        (
            AnalysisCategory::VoiceLeading,
            f.rule_id.as_str(),
            &f.evidence[..],
        )
    }));
    findings.extend(analysis.satb_diagnostics.iter().map(|f| {
        (
            AnalysisCategory::SatbDiagnostics,
            f.rule_id.as_str(),
            &f.evidence[..],
        )
    }));
    for motif in &analysis.motifs {
        findings.extend(motif.occurrences.iter().map(|o| {
            (
                AnalysisCategory::Motifs,
                motif.rule_id.as_str(),
                &o.evidence[..],
            )
        }));
    }
    findings.extend(analysis.phrase_boundaries.iter().map(|f| {
        (
            AnalysisCategory::PhraseBoundaries,
            f.rule_id.as_str(),
            &f.evidence[..],
        )
    }));

    let categories: std::collections::BTreeSet<_> = findings
        .iter()
        .map(|(category, ..)| format!("{category:?}"))
        .collect();
    for category in [
        "Chords",
        "Intervals",
        "KeyEstimates",
        "CadenceCandidates",
        "VoiceLeading",
        "SatbDiagnostics",
        "Motifs",
        "PhraseBoundaries",
    ] {
        assert!(
            categories.contains(category),
            "{category} in {categories:?}"
        );
    }
    for (category, rule_id, evidence) in findings {
        for address in evidence {
            let explained = analysis_provenance(&analysis, address);
            assert!(
                explained.iter().any(|item| item.category == category
                    && item.rule_id == rule_id
                    && item.evidence == evidence),
                "{category:?} {rule_id} at {address:?}"
            );
        }
    }
}
