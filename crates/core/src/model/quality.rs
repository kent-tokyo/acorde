//! Two separate views of what a conversion or an arrangement kept: the written notation and the
//! symbolic playback.
//!
//! The two are deliberately not combined into one score. Arrangements and converters that do
//! well on one often do badly on the other (arXiv:2608.04511).

use super::playback::{PlaybackOptions, to_playback_events_bounded};
use super::playback_similarity::{
    PlaybackSimilarity, PlaybackSimilarityOptions, playback_similarity,
};
use super::score::{Measure, Note, Score};
use super::score_distance::{ScoreDistanceError, score_distance};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use thiserror::Error;

/// Version of the [`QualityReport`] contract.
pub const QUALITY_REPORT_CONTRACT_VERSION: u16 = 1;

/// A kind of written information.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum NotationCategory {
    /// Sounding pitch of each note.
    Pitch,
    /// Written step, alteration and octave.
    Spelling,
    /// Written values, dots and tuplets.
    Duration,
    TieSlur,
    Articulation,
    /// Dynamic marks and hairpins.
    Dynamic,
    Lyric,
    ChordSymbol,
    /// System, page and section breaks.
    Layout,
}

const CATEGORIES: [NotationCategory; 9] = [
    NotationCategory::Pitch,
    NotationCategory::Spelling,
    NotationCategory::Duration,
    NotationCategory::TieSlur,
    NotationCategory::Articulation,
    NotationCategory::Dynamic,
    NotationCategory::Lyric,
    NotationCategory::ChordSymbol,
    NotationCategory::Layout,
];

/// How much of one category of the reference is in the candidate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CategoryRetention {
    pub category: NotationCategory,
    /// Items in the reference.
    pub total: usize,
    /// Reference items found at the same place in the candidate.
    pub preserved: usize,
    /// Candidate items that the reference does not have there.
    pub added: usize,
    /// `preserved / total`; `None` when the reference has no such item.
    pub rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct QualityReport {
    pub contract_version: u16,
    pub notation: Vec<CategoryRetention>,
    pub playback: PlaybackSimilarity,
    /// [`ScoreDistance::similarity`](super::score_distance::ScoreDistance::similarity).
    pub score_similarity: f64,
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum QualityError {
    #[error(transparent)]
    Alignment(#[from] ScoreDistanceError),
    #[error(transparent)]
    Playback(#[from] crate::Error),
}

type Items = BTreeMap<(NotationCategory, String), usize>;

fn add(items: &mut Items, category: NotationCategory, value: Value, at: &str) {
    *items.entry((category, format!("{at}{value}"))).or_insert(0) += 1;
}

fn note_items(items: &mut Items, note: &Note, at: &str) {
    use NotationCategory as C;
    let cents: Vec<i32> = note.pitches.iter().map(|p| p.to_midi_cents()).collect();
    for pitch in &note.pitches {
        add(items, C::Pitch, json!(pitch.to_midi_cents()), at);
        add(items, C::Spelling, json!(pitch), at);
    }
    let mut sorted = cents;
    sorted.sort_unstable();
    add(
        items,
        C::Duration,
        json!([
            sorted,
            note.is_rest,
            note.is_grace,
            note.duration,
            note.dot_count,
            note.tuplet
        ]),
        at,
    );
    for (name, set) in [
        ("tie_start", note.tie_start),
        ("tie_end", note.tie_end),
        ("slur_start", note.slur_start),
        ("slur_end", note.slur_end),
    ] {
        if set {
            add(items, C::TieSlur, json!(name), at);
        }
    }
    for articulation in &note.articulations {
        add(items, C::Articulation, json!(articulation), at);
    }
    if let Some(dynamic) = &note.dynamic {
        add(items, C::Dynamic, json!(dynamic), at);
    }
    if let Some(hairpin) = &note.hairpin_start {
        add(items, C::Dynamic, json!(["hairpin", hairpin]), at);
    }
    let verses = note
        .lyric
        .iter()
        .map(|lyric| (1_u64, lyric.text.as_str()))
        .chain(
            note.additional_lyrics
                .iter()
                .map(|verse| (u64::from(verse.verse), verse.lyric.text.as_str())),
        );
    for (verse, text) in verses {
        add(items, C::Lyric, json!([verse, text]), at);
    }
    if let Some(chord) = &note.chord_symbol {
        add(items, C::ChordSymbol, json!(chord.display_text()), at);
    }
}

fn layout_items(items: &mut Items, measure: &Measure, at: &str) {
    for (name, set) in [
        ("system_break", measure.system_break),
        ("page_break", measure.page_break),
        ("section_break", measure.section_break),
    ] {
        if set {
            add(items, NotationCategory::Layout, json!(name), at);
        }
    }
}

/// Every item of a score, keyed by the bar's number in the alignment so that an inserted bar
/// does not shift the rest.
fn collect(score: &Score, bar_ids: &BTreeMap<usize, usize>) -> Items {
    let mut items = Items::new();
    for (part, item) in score.parts.iter().enumerate() {
        for (staff, content) in item.staves.iter().enumerate() {
            for (index, measure) in content.measures.iter().enumerate() {
                let bar = bar_ids.get(&index).copied().unwrap_or(usize::MAX);
                layout_items(&mut items, measure, &format!("{part}:{staff}:{bar}:"));
                // Voices are pooled: renumbering a voice loses no notation.
                for voice in &measure.voices {
                    let mut onset = 0.0;
                    for note in voice {
                        let at = format!(
                            "{part}:{staff}:{bar}:{}:",
                            (onset * 960.0_f64).round() as i64
                        );
                        note_items(&mut items, note, &at);
                        onset += note.beats();
                    }
                }
            }
        }
    }
    items
}

fn retention(reference: &Items, candidate: &Items) -> Vec<CategoryRetention> {
    CATEGORIES
        .iter()
        .map(|&category| {
            let (mut total, mut preserved, mut found) = (0, 0, 0);
            for ((_, key), count) in reference.iter().filter(|((c, _), _)| *c == category) {
                total += count;
                preserved += candidate
                    .get(&(category, key.clone()))
                    .map_or(0, |other| (*other).min(*count));
            }
            for (_, count) in candidate.iter().filter(|((c, _), _)| *c == category) {
                found += count;
            }
            CategoryRetention {
                category,
                total,
                preserved,
                added: found - preserved,
                rate: (total > 0).then_some(preserved as f64 / total as f64),
            }
        })
        .collect()
}

/// Measure how much of `reference` is in `candidate`, as notation and as playback.
pub fn assess_quality(
    reference: &Score,
    candidate: &Score,
    options: &PlaybackSimilarityOptions,
) -> Result<QualityReport, QualityError> {
    let distance = score_distance(reference, candidate)?;
    let (mut reference_bars, mut candidate_bars) = (BTreeMap::new(), BTreeMap::new());
    for (row, alignment) in distance.measure_alignment.iter().enumerate() {
        if let Some(index) = alignment.reference {
            reference_bars.insert(index, row);
        }
        if let Some(index) = alignment.current {
            candidate_bars.insert(index, row);
        }
    }
    let playback_options = PlaybackOptions::default();
    let playback = playback_similarity(
        &to_playback_events_bounded(reference, &playback_options)?,
        &to_playback_events_bounded(candidate, &playback_options)?,
        options,
    )?;
    Ok(QualityReport {
        contract_version: QUALITY_REPORT_CONTRACT_VERSION,
        notation: retention(
            &collect(reference, &reference_bars),
            &collect(candidate, &candidate_bars),
        ),
        playback,
        score_similarity: distance.similarity,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Duration, Dynamic, Pitch};

    fn score() -> Score {
        let mut score = Score::new("quality", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = [60, 62, 64, 65]
            .map(|midi| Note::new(Pitch::from_midi(midi, false), Duration::Quarter))
            .into();
        score.parts[0].staves[0].measures[0].voices[0][0].dynamic = Some(Dynamic::F);
        score
    }

    fn rate(report: &QualityReport, category: NotationCategory) -> Option<f64> {
        report
            .notation
            .iter()
            .find(|entry| entry.category == category)
            .and_then(|entry| entry.rate)
    }

    #[test]
    fn a_copy_keeps_everything_and_absent_categories_have_no_rate() {
        let report = assess_quality(&score(), &score(), &Default::default()).unwrap();
        assert_eq!(rate(&report, NotationCategory::Pitch), Some(1.0));
        assert_eq!(rate(&report, NotationCategory::Dynamic), Some(1.0));
        assert_eq!(rate(&report, NotationCategory::Lyric), None);
        assert_eq!(report.playback.f1, 1.0);
    }

    #[test]
    fn respelling_keeps_the_sound_but_not_the_spelling() {
        let mut reference = score();
        reference.parts[0].staves[0].measures[0].voices[0][1].pitches[0] =
            Pitch::from_midi(61, false);
        let mut candidate = reference.clone();
        candidate.parts[0].staves[0].measures[0].voices[0][1].pitches[0] =
            Pitch::from_midi(61, true);
        candidate.parts[0].staves[0].measures[0].voices[0][0].dynamic = None;
        let report = assess_quality(&reference, &candidate, &Default::default()).unwrap();
        assert_eq!(rate(&report, NotationCategory::Pitch), Some(1.0));
        assert_eq!(rate(&report, NotationCategory::Spelling), Some(0.75));
        assert_eq!(rate(&report, NotationCategory::Dynamic), Some(0.0));
        assert_eq!(report.playback.recall, 1.0);
    }
}
