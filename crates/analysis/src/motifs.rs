//! Repeated melodic motifs of any length, found with a suffix array and LCP array.
//!
//! [`crate::analyze_motifs`] stays the fixed three-note pass of [`crate::analyze_score`].
//! [`find_repeated_motifs`] is an opt-in search over written notes.

use acorde_core::{NoteAddr, Score};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::MotifOccurrence;

/// Longest motif, in notes, that [`find_repeated_motifs`] reports.
pub const MAX_MOTIF_NOTES: usize = 256;
/// Most notes [`find_repeated_motifs`] searches in one score.
pub const MAX_MOTIF_SEARCH_NOTES: usize = 100_000;

/// What must be equal for two passages to count as the same motif.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MotifFeature {
    /// The intervals between successive notes, so transposed repeats match.
    #[default]
    Interval,
    /// The written durations, whatever the pitches.
    Rhythm,
    /// Intervals and durations together.
    IntervalRhythm,
}

/// What [`find_repeated_motifs`] looks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct MotifSearchOptions {
    pub feature: MotifFeature,
    /// Shortest motif to report, in notes; at least 2.
    pub min_notes: usize,
    /// Longest motif to report, in notes, up to [`MAX_MOTIF_NOTES`]. A longer repeat is
    /// reported as motifs of this length.
    pub max_notes: usize,
    /// Fewest non-overlapping occurrences of a motif; at least 2.
    pub min_occurrences: usize,
    /// Match across voices, staves and parts, instead of within each voice.
    pub across_voices: bool,
    /// Most motifs returned, longest first.
    pub max_results: usize,
}

impl Default for MotifSearchOptions {
    fn default() -> Self {
        Self {
            feature: MotifFeature::Interval,
            min_notes: 3,
            max_notes: 64,
            min_occurrences: 2,
            across_voices: false,
            max_results: 100,
        }
    }
}

/// A motif and the places it is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RepeatedMotif {
    pub note_count: usize,
    /// Intervals between successive notes in cents; empty for [`MotifFeature::Rhythm`].
    pub intervals_cents: Vec<i32>,
    /// Durations in quarter-note beats; empty for [`MotifFeature::Interval`].
    pub durations_beats: Vec<f64>,
    /// Occurrences that share no note, in score order.
    pub occurrences: Vec<MotifOccurrence>,
    pub rule_id: String,
}

/// Why a motif search was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum MotifSearchError {
    #[error("min_notes must be at least 2 and at most max_notes ({MAX_MOTIF_NOTES} at most)")]
    InvalidLength,
    #[error("min_occurrences must be at least 2")]
    InvalidOccurrences,
    #[error("score has more than {MAX_MOTIF_SEARCH_NOTES} notes to search")]
    TooManyNotes,
}

/// One note of a line, tied continuations included.
struct Event {
    cents: i32,
    beats: f64,
    addresses: Vec<NoteAddr>,
    tie_open: bool,
}

/// Find motifs that are written at least `min_occurrences` times without overlapping.
///
/// A line is one voice of one staff; a rest, an unpitched note or a bar in which the voice
/// is empty ends it. Tied notes count once, grace and cue notes are left out, and a chord
/// counts as its highest pitch. Repeats and endings are not expanded. A motif whose every
/// occurrence lies inside an occurrence of a longer reported motif is left out. Results are
/// ordered by length, then by number of occurrences, then by first appearance, so the first
/// one is the longest repeated passage.
pub fn find_repeated_motifs(
    score: &Score,
    options: &MotifSearchOptions,
) -> Result<Vec<RepeatedMotif>, MotifSearchError> {
    if options.min_notes < 2
        || options.min_notes > options.max_notes
        || options.max_notes > MAX_MOTIF_NOTES
    {
        return Err(MotifSearchError::InvalidLength);
    }
    if options.min_occurrences < 2 {
        return Err(MotifSearchError::InvalidOccurrences);
    }
    let voices = lines(score);
    let total: usize = voices.iter().flatten().map(Vec::len).sum();
    if total > MAX_MOTIF_SEARCH_NOTES {
        return Err(MotifSearchError::TooManyNotes);
    }
    let corpora: Vec<Vec<&[Event]>> = if options.across_voices {
        vec![voices.iter().flatten().map(Vec::as_slice).collect()]
    } else {
        voices
            .iter()
            .map(|voice| voice.iter().map(Vec::as_slice).collect())
            .collect()
    };
    let mut motifs = Vec::new();
    for corpus in corpora {
        search(&corpus, options, &mut motifs);
    }
    motifs.sort_by(|a, b| {
        b.note_count
            .cmp(&a.note_count)
            .then(b.occurrences.len().cmp(&a.occurrences.len()))
            .then_with(|| order(&a.occurrences[0].start).cmp(&order(&b.occurrences[0].start)))
    });
    motifs.truncate(options.max_results);
    Ok(motifs)
}

fn order(address: &NoteAddr) -> (usize, usize, usize, usize, usize) {
    (
        address.part,
        address.staff,
        address.voice,
        address.measure,
        address.note,
    )
}

/// The uninterrupted runs of notes of every voice.
fn lines(score: &Score) -> Vec<Vec<Vec<Event>>> {
    let mut voices = Vec::new();
    for (part, source) in score.parts.iter().enumerate() {
        for (staff, source) in source.staves.iter().enumerate() {
            for voice in 0..4 {
                let mut runs = Vec::new();
                let mut run: Vec<Event> = Vec::new();
                for (measure, bar) in source.measures.iter().enumerate() {
                    let notes = &bar.voices[voice];
                    if notes.is_empty() && !run.is_empty() {
                        runs.push(std::mem::take(&mut run));
                    }
                    for (index, note) in notes.iter().enumerate() {
                        if note.is_grace || note.is_cue {
                            continue;
                        }
                        let top = note
                            .pitches
                            .iter()
                            .enumerate()
                            .max_by_key(|(_, pitch)| pitch.to_midi_cents())
                            .filter(|_| !note.is_rest && !note.is_unpitched);
                        let Some((pitch_index, pitch)) = top else {
                            if !run.is_empty() {
                                runs.push(std::mem::take(&mut run));
                            }
                            continue;
                        };
                        let cents = pitch.to_midi_cents();
                        let address = NoteAddr {
                            part,
                            staff,
                            measure,
                            voice,
                            note: index,
                        };
                        let tie_open = note.pitch_tie_start(pitch_index);
                        match run.last_mut() {
                            Some(held)
                                if held.tie_open
                                    && held.cents == cents
                                    && note.pitch_tie_end(pitch_index) =>
                            {
                                held.beats += note.beats();
                                held.addresses.push(address);
                                held.tie_open = tie_open;
                            }
                            _ => run.push(Event {
                                cents,
                                beats: note.beats(),
                                addresses: vec![address],
                                tie_open,
                            }),
                        }
                    }
                }
                if !run.is_empty() {
                    runs.push(run);
                }
                if !runs.is_empty() {
                    voices.push(runs);
                }
            }
        }
    }
    voices
}

/// Durations as integers, fine enough to tell tuplets apart.
fn ticks(beats: f64) -> i64 {
    (beats * 100_000.0).round() as i64
}

/// A maximal group of suffixes sharing `depth` notes and no more than `parent` outside it.
struct Group {
    depth: usize,
    parent: usize,
    first: usize,
    last: usize,
}

fn search(runs: &[&[Event]], options: &MotifSearchOptions, motifs: &mut Vec<RepeatedMotif>) {
    let feature = options.feature;
    let events: Vec<&Event> = runs.iter().flat_map(|run| run.iter()).collect();
    // The line as tokens. `starts` maps a token position to the note it begins.
    let mut text: Vec<(u8, i64)> = Vec::new();
    let mut starts: Vec<Option<usize>> = Vec::new();
    let mut note = 0;
    for (run_index, run) in runs.iter().enumerate() {
        for (at, event) in run.iter().enumerate() {
            let mut start = Some(note);
            if feature != MotifFeature::Interval {
                text.push((1, ticks(event.beats)));
                starts.push(start.take());
            }
            if feature != MotifFeature::Rhythm
                && let Some(next) = run.get(at + 1)
            {
                text.push((2, i64::from(next.cents - event.cents)));
                starts.push(start.take());
            }
            note += 1;
        }
        // A separator unlike any other ends every common prefix at the run's end.
        text.push((0, run_index as i64));
        starts.push(None);
    }
    let suffixes = suffix_array(&text);
    let common = common_prefixes(&text, &suffixes);
    // Notes covered by a common prefix of `tokens` tokens.
    let notes = |tokens: usize| match feature {
        MotifFeature::Interval => tokens + 1,
        MotifFeature::Rhythm => tokens,
        MotifFeature::IntervalRhythm => tokens.div_ceil(2),
    };

    // Keep the suffixes that begin a note, with the notes each shares with the one before.
    let mut positions = Vec::new();
    let mut shared = Vec::new();
    let mut since = usize::MAX;
    for (rank, &suffix) in suffixes.iter().enumerate() {
        since = since.min(common[rank]);
        if let Some(note) = starts[suffix] {
            shared.push(if positions.is_empty() {
                0
            } else {
                notes(since).min(options.max_notes)
            });
            positions.push(note);
            since = usize::MAX;
        }
    }

    let mut groups = Vec::new();
    let mut open: Vec<(usize, usize)> = vec![(0, 0)];
    for rank in 1..=positions.len() {
        let next = shared.get(rank).copied().unwrap_or(0);
        let mut first = rank - 1;
        while open.last().is_some_and(|&(depth, _)| depth > next) {
            let (depth, from) = open.pop().unwrap_or_default();
            first = from;
            let parent = open.last().map_or(0, |&(depth, _)| depth).max(next);
            groups.push(Group {
                depth,
                parent,
                first,
                last: rank - 1,
            });
        }
        if open.last().is_some_and(|&(depth, _)| depth < next) {
            open.push((next, first));
        }
    }

    // For each group, its longest length that still fits enough separate occurrences.
    let mut found: Vec<(usize, Vec<usize>)> = Vec::new();
    for group in groups {
        let mut low = group.parent.saturating_add(1).max(options.min_notes);
        let mut high = group.depth;
        if low > high || group.last - group.first + 1 < options.min_occurrences {
            continue;
        }
        let mut members = positions[group.first..=group.last].to_vec();
        members.sort_unstable();
        let mut best = None;
        while low <= high {
            let length = low + (high - low) / 2;
            let apart = separate(&members, length);
            if apart.len() >= options.min_occurrences {
                best = Some((length, apart));
                low = length + 1;
            } else {
                high = length - 1;
            }
        }
        found.extend(best);
    }

    // Longest first, so a motif can be tested against every longer one.
    found.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.len().cmp(&a.1.len()))
            .then(a.1[0].cmp(&b.1[0]))
    });
    let mut reach = Reach::new(events.len());
    let mut kept = 0;
    for (length, occurrences) in found {
        if kept == options.max_results {
            break;
        }
        if occurrences
            .iter()
            .all(|&start| reach.upto(start) >= start + length)
        {
            continue;
        }
        for &start in &occurrences {
            reach.add(start, start + length);
        }
        kept += 1;
        let first = &events[occurrences[0]..occurrences[0] + length];
        motifs.push(RepeatedMotif {
            note_count: length,
            intervals_cents: if feature == MotifFeature::Rhythm {
                Vec::new()
            } else {
                first
                    .windows(2)
                    .map(|pair| pair[1].cents - pair[0].cents)
                    .collect()
            },
            durations_beats: if feature == MotifFeature::Interval {
                Vec::new()
            } else {
                first.iter().map(|event| event.beats).collect()
            },
            occurrences: occurrences
                .iter()
                .map(|&start| {
                    let evidence: Vec<NoteAddr> = events[start..start + length]
                        .iter()
                        .flat_map(|event| event.addresses.iter().cloned())
                        .collect();
                    MotifOccurrence {
                        start: evidence[0].clone(),
                        end: evidence[evidence.len() - 1].clone(),
                        evidence,
                    }
                })
                .collect(),
            rule_id: match feature {
                MotifFeature::Interval => "repeated-interval-motif",
                MotifFeature::Rhythm => "repeated-rhythm-motif",
                MotifFeature::IntervalRhythm => "repeated-interval-rhythm-motif",
            }
            .to_string(),
        });
    }
}

/// The most occurrences of `length` notes that share none, taken from the left.
fn separate(members: &[usize], length: usize) -> Vec<usize> {
    let mut taken: Vec<usize> = Vec::new();
    for &start in members {
        if taken.last().is_none_or(|&last| start >= last + length) {
            taken.push(start);
        }
    }
    taken
}

/// The furthest end of any kept occurrence starting at or before a note (a max Fenwick tree).
struct Reach(Vec<usize>);

impl Reach {
    fn new(notes: usize) -> Self {
        Self(vec![0; notes + 1])
    }

    fn add(&mut self, start: usize, end: usize) {
        let mut at = start + 1;
        while at < self.0.len() {
            self.0[at] = self.0[at].max(end);
            at += at & at.wrapping_neg();
        }
    }

    fn upto(&self, start: usize) -> usize {
        let mut at = start + 1;
        let mut end = 0;
        while at > 0 {
            end = end.max(self.0[at]);
            at &= at - 1;
        }
        end
    }
}

/// Suffix positions in lexicographic order, by prefix doubling.
fn suffix_array<T: Ord>(text: &[T]) -> Vec<usize> {
    let length = text.len();
    let mut suffixes: Vec<usize> = (0..length).collect();
    suffixes.sort_by(|&a, &b| text[a].cmp(&text[b]));
    let mut rank = vec![0; length];
    for pair in suffixes.windows(2) {
        rank[pair[1]] = rank[pair[0]] + usize::from(text[pair[0]] != text[pair[1]]);
    }
    let mut width = 1;
    let mut next = vec![0; length];
    while length > 1 && rank[suffixes[length - 1]] < length - 1 {
        // Zero stands for "past the end", which sorts first.
        let key = |at: usize| (rank[at], rank.get(at + width).map_or(0, |&r| r + 1));
        suffixes.sort_unstable_by_key(|&at| key(at));
        next[suffixes[0]] = 0;
        for pair in suffixes.windows(2) {
            next[pair[1]] = next[pair[0]] + usize::from(key(pair[0]) != key(pair[1]));
        }
        std::mem::swap(&mut rank, &mut next);
        width *= 2;
    }
    suffixes
}

/// Length of the prefix each suffix shares with the one ranked before it (Kasai).
fn common_prefixes<T: Eq>(text: &[T], suffixes: &[usize]) -> Vec<usize> {
    let mut rank = vec![0; text.len()];
    for (order, &at) in suffixes.iter().enumerate() {
        rank[at] = order;
    }
    let mut common = vec![0; text.len()];
    let mut length = 0;
    for at in 0..text.len() {
        if rank[at] == 0 {
            length = 0;
            continue;
        }
        let other = suffixes[rank[at] - 1];
        while text
            .get(at + length)
            .zip(text.get(other + length))
            .is_some_and(|(a, b)| a == b)
        {
            length += 1;
        }
        common[rank[at]] = length;
        length = length.saturating_sub(1);
    }
    common
}
