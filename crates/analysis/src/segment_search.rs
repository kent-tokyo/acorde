//! music21's `search.serial`: contiguous segments of pitch classes in a
//! line of notes and chords, and the segments that match given rows exactly,
//! transposed, as any P/I/R/RI form, or as multisets.
//!
//! The input is one line: the pitches of each note or chord in order, with
//! tied continuations already left out (music21 skips notes whose tie does
//! not start).

use crate::chord_identity::pitch_class;
use acorde_core::Pitch;
use serde::{Deserialize, Serialize};

/// How repeated pitch classes are treated (music21 `reps`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SegmentRepeats {
    /// `skipConsecutive`: a note or chord equal to the one before is skipped.
    SkipConsecutive,
    /// `rowsOnly`: segments hold no repeated pitch class.
    RowsOnly,
    /// `includeAll`: every note counts.
    IncludeAll,
    /// `ignoreAll`: segments of a number of distinct pitch classes.
    IgnoreAll,
}

/// How a segment must relate to a searched row (music21's matcher classes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SegmentMatch {
    /// `SegmentMatcher`: the same pitch classes in order.
    Exact,
    /// `TransposedSegmentMatcher`: the same intervals.
    Transposed,
    /// `TransformedSegmentMatcher`: a zero-centred P, I, R or RI form.
    Transformed,
    /// `MultisetSegmentMatcher`: the same pitch classes, any order.
    Multiset,
    /// `TransposedMultisetMatcher`.
    TransposedMultiset,
    /// `TransposedInvertedMultisetMatcher`.
    TransposedInvertedMultiset,
}

/// A segment music21 found: the indices of its notes and chords in the
/// line, and for a match the pitch classes compared and the row searched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ContiguousSegment {
    pub events: Vec<usize>,
    /// The normalized segment that matched (`activeSegment`): pitch
    /// classes, or interval classes for [`SegmentMatch::Transposed`].
    pub active: Vec<u8>,
    /// The searched row it matched (`matchedSegment`).
    pub matched: Vec<u8>,
}

struct Searcher<'a> {
    events: &'a [Vec<Pitch>],
    length: usize,
    repeats: SegmentRepeats,
    include_chords: bool,
    chords: Vec<usize>,
    /// music21's `totalLength`; the ignore-all searches only subtract from it.
    total: isize,
    found: Vec<Vec<usize>>,
}

impl Searcher<'_> {
    fn size(&self, event: usize) -> usize {
        self.events[event].len()
    }

    fn pitch_classes(&self, events: &[usize]) -> Vec<u8> {
        events
            .iter()
            .flat_map(|&e| self.events[e].iter().map(|p| pitch_class(p) as u8))
            .collect()
    }

    fn same_pitches(&self, a: usize, b: usize) -> bool {
        let (x, y) = (&self.events[a], &self.events[b]);
        x.len() == y.len()
            && x.iter()
                .zip(y)
                .all(|(p, q)| p.step == q.step && p.alter == q.alter && p.octave == q.octave)
    }

    fn push(&mut self, event: usize) {
        if matches!(self.repeats, SegmentRepeats::SkipConsecutive)
            && self
                .chords
                .last()
                .is_some_and(|&last| self.same_pitches(last, event))
        {
            return;
        }
        match (self.repeats, self.include_chords) {
            (SegmentRepeats::SkipConsecutive | SegmentRepeats::IncludeAll, false) => {
                self.include_all_exclude(event)
            }
            (SegmentRepeats::SkipConsecutive | SegmentRepeats::IncludeAll, true) => {
                self.include_all_include(event, false)
            }
            (SegmentRepeats::RowsOnly, false) => self.rows_only_exclude(event),
            (SegmentRepeats::RowsOnly, true) => self.include_all_include(event, true),
            (SegmentRepeats::IgnoreAll, false) => self.ignore_all_exclude(event),
            (SegmentRepeats::IgnoreAll, true) => self.ignore_all_include(event),
        }
    }

    fn drop_front(&mut self, count: usize) {
        for _ in 0..count {
            let removed = self.chords.remove(0);
            self.total -= self.size(removed) as isize;
        }
    }

    fn include_all_exclude(&mut self, event: usize) {
        if self.size(event) > 1 {
            self.chords.clear();
            return;
        }
        self.chords.push(event);
        self.total += self.size(event) as isize;
        if self.chords.len() == self.length + 1 {
            self.chords.remove(0);
        }
        if self.chords.len() == self.length {
            self.found.push(self.chords.clone());
        }
    }

    /// `searchIncludeAllInclude` and, with `rows_only`, `searchRowsOnlyInclude`.
    fn include_all_include(&mut self, event: usize, rows_only: bool) {
        self.chords.push(event);
        self.total += self.size(event) as isize;
        let mut active_length = self.total;
        let length = self.length as isize;
        let mut delete = 0;
        for i in 0..self.chords.len() {
            let active = self.chords[i..].to_vec();
            let first = self.size(active[0]);
            let last = self.size(*active.last().expect("not empty"));
            if i > 0 {
                active_length -= self.size(self.chords[i - 1]) as isize;
            }
            let inner = active_length - (first + last) as isize;
            if active_length >= length && inner <= length - 2 {
                if rows_only {
                    let row = self.pitch_classes(&active);
                    let lower =
                        (row.len() as isize - self.length as isize - last as isize + 1).max(0);
                    let upper = (first as isize).min(row.len() as isize - self.length as isize + 1);
                    let has_row = (lower..upper).any(|j| {
                        let j = j as usize;
                        let mut window = row[j..j + self.length].to_vec();
                        window.sort_unstable();
                        window.dedup();
                        window.len() == self.length
                    });
                    if !has_row {
                        continue;
                    }
                }
                self.found.push(active);
            } else if active_length >= length {
                delete += 1;
            } else {
                break;
            }
        }
        self.drop_front(delete);
    }

    fn rows_only_exclude(&mut self, event: usize) {
        if self.size(event) > 1 {
            self.chords.clear();
            return;
        }
        if self.chords.len() == self.length {
            self.chords.remove(0);
        }
        let class = pitch_class(&self.events[event][0]);
        if self
            .chords
            .iter()
            .any(|&e| pitch_class(&self.events[e][0]) == class)
        {
            self.chords = vec![event];
        } else {
            self.chords.push(event);
        }
        if self.chords.len() == self.length {
            self.found.push(self.chords.clone());
        }
    }

    fn ignore_all_exclude(&mut self, event: usize) {
        if self.size(event) > 1 {
            self.chords.clear();
            return;
        }
        self.chords.push(event);
        let mut delete = 0;
        for i in 0..self.chords.len() {
            let active = self.chords[i..].to_vec();
            let mut classes = self.pitch_classes(&active);
            classes.sort_unstable();
            classes.dedup();
            if classes.len() == self.length {
                self.found.push(active);
            } else if classes.len() > self.length {
                delete += 1;
            }
        }
        self.drop_front(delete);
    }

    fn ignore_all_include(&mut self, event: usize) {
        self.chords.push(event);
        let mut delete = 0;
        for i in 0..self.chords.len() {
            let active = self.chords[i..].to_vec();
            let mut all = self.pitch_classes(&active);
            all.sort_unstable();
            all.dedup();
            if all.len() < self.length {
                break;
            }
            let mut check = self.pitch_classes(&active[1..active.len().saturating_sub(1).max(1)]);
            if active.len() < 2 {
                check.clear();
            }
            let first = &self.events[active[0]];
            let last = &self.events[*active.last().expect("not empty")];
            check.push(pitch_class(first.last().expect("pitches")) as u8);
            check.push(pitch_class(&last[0]) as u8);
            check.sort_unstable();
            check.dedup();
            if check.len() > self.length {
                delete += 1;
            } else {
                self.found.push(active);
            }
        }
        self.drop_front(delete);
    }
}

/// music21's `ContiguousSegmentSearcher(line, reps, includeChords).byLength(length)`
/// on one line: the index lists of every segment found, in music21's order.
pub fn contiguous_segments(
    events: &[Vec<Pitch>],
    length: usize,
    repeats: SegmentRepeats,
    include_chords: bool,
) -> Vec<Vec<usize>> {
    let mut searcher = Searcher {
        events,
        length,
        repeats,
        include_chords,
        chords: Vec::new(),
        total: 0,
        found: Vec::new(),
    };
    for (event, pitches) in events.iter().enumerate() {
        if !pitches.is_empty() {
            searcher.push(event);
        }
    }
    searcher.found
}

fn intervals(row: &[u8]) -> Vec<u8> {
    row.windows(2).map(|w| (w[1] + 12 - w[0]) % 12).collect()
}

/// music21 `ToneRow.findZeroCenteredTransformations`: whether `other` is a
/// zero-centred P, I, R or RI form of `row`.
fn is_transformation(row: &[u8], other: &[u8]) -> bool {
    if row.len() != other.len() || row.is_empty() {
        return false;
    }
    let first_self = i32::from(row[0]);
    let (first, last) = (
        i32::from(other[0]),
        i32::from(*other.last().expect("not empty")),
    );
    let n = row.len();
    let form = |f: &dyn Fn(usize) -> i32| -> bool {
        (0..n).all(|i| f(i).rem_euclid(12) == i32::from(other[i]))
    };
    let pc = |i: usize| i32::from(row[i]);
    form(&|i| pc(i) - first_self + first)
        || form(&|i| first + first_self - pc(i))
        || form(&|i| last + pc(n - 1 - i) - first_self)
        || form(&|i| last - pc(n - 1 - i) + first_self)
}

fn counts(values: impl IntoIterator<Item = u8>) -> [u8; 12] {
    let mut out = [0u8; 12];
    for v in values {
        out[usize::from(v % 12)] += 1;
    }
    out
}

impl SegmentMatch {
    fn normalize(self, segment: &[u8]) -> Vec<u8> {
        match self {
            SegmentMatch::Transposed => intervals(segment),
            _ => segment.iter().map(|p| p % 12).collect(),
        }
    }

    fn includes_duplicates(self) -> bool {
        matches!(
            self,
            SegmentMatch::Multiset
                | SegmentMatch::TransposedMultiset
                | SegmentMatch::TransposedInvertedMultiset
        )
    }

    fn equal(self, search: &[u8], subset: &[u8]) -> bool {
        match self {
            SegmentMatch::Exact | SegmentMatch::Transposed => search == subset,
            SegmentMatch::Transformed => is_transformation(subset, search),
            SegmentMatch::Multiset => {
                counts(search.iter().copied()) == counts(subset.iter().copied())
            }
            SegmentMatch::TransposedMultiset | SegmentMatch::TransposedInvertedMultiset => {
                let target = counts(subset.iter().copied());
                let transposed =
                    (0..12).any(|i| counts(search.iter().map(|p| (p + i) % 12)) == target);
                transposed
                    || (self == SegmentMatch::TransposedInvertedMultiset
                        && (0..12u8).any(|i| {
                            counts(search.iter().map(|p| (24 - (p + i) % 12) % 12)) == target
                        }))
            }
        }
    }
}

/// music21's `find` on a matcher: every segment of the line that matches
/// one of `rows`, with the matched row. A segment that matches more than
/// one row appears once per match, and like music21's shared segment object
/// it shows the last row it matched each time.
pub fn find_segments(
    events: &[Vec<Pitch>],
    rows: &[Vec<u8>],
    kind: SegmentMatch,
    repeats: SegmentRepeats,
    include_chords: bool,
) -> Vec<ContiguousSegment> {
    let mut searched: Vec<Vec<u8>> = Vec::new();
    let mut searched_counts: Vec<[u8; 12]> = Vec::new();
    let mut by_length: std::collections::BTreeMap<usize, Vec<ContiguousSegment>> =
        std::collections::BTreeMap::new();
    let mut matches: Vec<(usize, usize)> = Vec::new();
    for row in rows {
        // checkSearchedAlready
        let normalized = kind.normalize(row);
        let seen = match kind {
            SegmentMatch::Transformed => {
                let seen = searched
                    .iter()
                    .any(|used| is_transformation(used, &normalized));
                if !seen {
                    searched.push(normalized.clone());
                }
                seen
            }
            SegmentMatch::TransposedMultiset | SegmentMatch::TransposedInvertedMultiset => {
                let inverted = kind == SegmentMatch::TransposedInvertedMultiset
                    && (0..12u8).any(|i| {
                        searched_counts
                            .contains(&counts(row.iter().map(|p| (24 - (p + i) % 12) % 12)))
                    });
                let seen = inverted
                    || (0..12u8).any(|i| {
                        searched_counts.contains(&counts(row.iter().map(|p| (p + i) % 12)))
                    });
                if !seen {
                    searched_counts.push(counts(row.iter().map(|p| (p + 11) % 12)));
                }
                seen
            }
            _ => {
                let seen = searched.contains(&normalized);
                if !seen {
                    searched.push(normalized.clone());
                }
                seen
            }
        };
        if seen {
            continue;
        }
        let length = row.len();
        let segments = by_length.entry(length).or_insert_with(|| {
            contiguous_segments(events, length, repeats, include_chords)
                .into_iter()
                .map(|events| ContiguousSegment {
                    events,
                    active: Vec::new(),
                    matched: Vec::new(),
                })
                .collect()
        });
        for (index, segment) in segments.iter_mut().enumerate() {
            let first_classes: Vec<u8> = events[segment.events[0]]
                .iter()
                .map(|p| pitch_class(p) as u8)
                .collect();
            let classes: Vec<u8> = segment
                .events
                .iter()
                .flat_map(|&e| events[e].iter().map(|p| pitch_class(p) as u8))
                .collect();
            if repeats == SegmentRepeats::IgnoreAll {
                let mut distinct: Vec<u8> = Vec::new();
                for &c in &classes {
                    if !distinct.contains(&c) {
                        distinct.push(c);
                    }
                }
                let start_classes: Vec<u8> = segment.events[..segment.events.len() - 1]
                    .iter()
                    .flat_map(|&e| events[e].iter().map(|p| pitch_class(p) as u8))
                    .collect();
                let last_start = distinct.len() as isize - normalized.len() as isize + 1;
                for i in 0..last_start.max(0) as usize {
                    let subset = &distinct[i..(i + length).min(distinct.len())];
                    if subset.is_empty() {
                        // music21 raises IndexError here.
                        break;
                    }
                    let check = kind.normalize(subset);
                    if !kind.equal(&normalized, &check) {
                        continue;
                    }
                    if !first_classes.contains(&subset[0]) {
                        continue;
                    }
                    if kind.includes_duplicates()
                        || !start_classes.contains(subset.last().expect("not empty"))
                    {
                        segment.active = check;
                        segment.matched = row.clone();
                        matches.push((length, index));
                        break;
                    }
                }
            } else {
                let last_size = events[*segment.events.last().expect("not empty")].len();
                let lower =
                    (classes.len() as isize - length as isize - last_size as isize + 1).max(0);
                let upper = (first_classes.len() as isize)
                    .min(classes.len() as isize + 1 - length as isize);
                for i in lower..upper {
                    let i = i as usize;
                    let check = kind.normalize(&classes[i..i + length]);
                    if kind.equal(&normalized, &check) {
                        segment.active = check;
                        segment.matched = row.clone();
                        matches.push((length, index));
                        break;
                    }
                }
            }
        }
    }
    matches
        .into_iter()
        .map(|(length, index)| by_length[&length][index].clone())
        .collect()
}
