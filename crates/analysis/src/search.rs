//! Melodic and rhythmic search, as music21's `search.base` does it: exact
//! searches for a run of note names and durations (with wildcards),
//! similarity ranking of melodies through Python's
//! `difflib.SequenceMatcher` on music21's byte encodings of a melody, the
//! encodings themselves, and the most common rhythms of the bars of a part.

use crate::chord_identity::pitch_name;
use acorde_core::{NoteAddr, Pitch, Score};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A tie as music21 types it on a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SearchTie {
    Start,
    Continue,
    Stop,
}

/// What an event is, for music21's tests on element classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SearchEventKind {
    Note,
    Chord,
    Rest,
    /// A percussion note without pitch (music21 `Unpitched`).
    Unpitched,
}

/// One note, chord or rest of a melody, in music21's `notesAndRests` order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SearchEvent {
    pub kind: SearchEventKind,
    /// Sounding pitches, lowest written first (empty for rests).
    pub pitches: Vec<Pitch>,
    pub quarter_length: f64,
    pub tie: Option<SearchTie>,
    /// Index of the bar in its staff.
    pub measure: usize,
    /// The event in the score, when it comes from one.
    pub address: Option<NoteAddr>,
}

impl SearchEvent {
    /// A note, chord (several pitches) or rest (no pitches) not taken from
    /// a score.
    pub fn new(pitches: Vec<Pitch>, quarter_length: f64, tie: Option<SearchTie>) -> Self {
        let kind = match pitches.len() {
            0 => SearchEventKind::Rest,
            1 => SearchEventKind::Note,
            _ => SearchEventKind::Chord,
        };
        SearchEvent {
            kind,
            pitches,
            quarter_length,
            tie,
            measure: 0,
            address: None,
        }
    }

    /// music21's `name`: the pitch name of a note, `rest` for a rest;
    /// chords and unpitched notes have none.
    pub fn name(&self) -> Option<String> {
        match self.kind {
            SearchEventKind::Note => self.pitches.first().map(pitch_name),
            SearchEventKind::Rest => Some("rest".to_string()),
            _ => None,
        }
    }

    fn midi(&self) -> Option<i32> {
        match self.kind {
            SearchEventKind::Note | SearchEventKind::Chord => self
                .pitches
                .first()
                .map(|p| (f64::from(p.to_midi_cents()) / 100.0).round() as i32),
            _ => None,
        }
    }
}

/// The notes and rests of one staff in music21's `flatten().notesAndRests`
/// order (by onset, then voice), at sounding pitch, without cue notes and
/// without the hidden rest that fills out an incomplete last bar.
pub fn staff_search_events(score: &Score, part: usize, staff: usize) -> Vec<SearchEvent> {
    let starts = crate::vertical_measure_starts(score);
    let Some(staff_ref) = score.parts.get(part).and_then(|p| p.staves.get(staff)) else {
        return Vec::new();
    };
    let mut events = Vec::new();
    for (measure_index, &offset) in starts[part][staff]
        .iter()
        .enumerate()
        .take(staff_ref.measures.len())
    {
        for written in crate::written_staff_measure_events(score, part, staff, measure_index) {
            if written.note.is_cue {
                continue;
            }
            let transpose = crate::sounding_transpose(score, &written.address).unwrap_or(0);
            events.push((offset + written.start, written, transpose, measure_index));
        }
    }
    events.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(a.1.address.measure.cmp(&b.1.address.measure))
            .then(a.1.address.voice.cmp(&b.1.address.voice))
            .then(a.1.address.note.cmp(&b.1.address.note))
    });
    while events
        .last()
        .is_some_and(|e| e.1.note.is_rest && e.1.note.hidden)
    {
        events.pop();
    }
    events
        .into_iter()
        .map(|(_, written, transpose, measure)| {
            let note = &written.note;
            let kind = if note.is_rest {
                SearchEventKind::Rest
            } else if note.is_unpitched {
                SearchEventKind::Unpitched
            } else if note.pitches.len() > 1 {
                SearchEventKind::Chord
            } else {
                SearchEventKind::Note
            };
            let pitches = if matches!(kind, SearchEventKind::Note | SearchEventKind::Chord) {
                note.pitches
                    .iter()
                    .map(|p| crate::chordify::concert_pitch(p, transpose))
                    .collect()
            } else {
                Vec::new()
            };
            let tie = if note.is_rest || note.pitches.is_empty() {
                None
            } else {
                match (note.pitch_tie_end(0), note.pitch_tie_start(0)) {
                    (true, true) => Some(SearchTie::Continue),
                    (false, true) => Some(SearchTie::Start),
                    (true, false) => Some(SearchTie::Stop),
                    (false, false) => None,
                }
            };
            SearchEvent {
                kind,
                pitches,
                quarter_length: written.end - written.start,
                tie,
                measure,
                address: Some(written.address.clone()),
            }
        })
        .collect()
}

/// One element of a search pattern. `name: None` is music21's `Wildcard`
/// (any element); `quarter_length: None` is its `WildcardDuration`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SearchItem {
    /// A pitch name (`C#`, `B-`) or `rest`.
    pub name: Option<String>,
    pub quarter_length: Option<f64>,
}

impl SearchItem {
    pub fn new(name: Option<&str>, quarter_length: Option<f64>) -> Self {
        SearchItem {
            name: name.map(str::to_string),
            quarter_length,
        }
    }
}

fn search_with(
    events: &[SearchEvent],
    pattern: &[SearchItem],
    matches: impl Fn(&SearchEvent, &SearchItem) -> bool,
) -> Vec<usize> {
    if pattern.is_empty() || pattern.len() > events.len() {
        return Vec::new();
    }
    events
        .windows(pattern.len())
        .enumerate()
        .filter(|(_, window)| window.iter().zip(pattern).all(|(e, p)| matches(e, p)))
        .map(|(start, _)| start)
        .collect()
}

/// music21 `search.rhythmicSearch`: the start of every run of events whose
/// quarter lengths are the pattern's.
pub fn rhythmic_search(events: &[SearchEvent], pattern: &[SearchItem]) -> Vec<usize> {
    search_with(events, pattern, |event, item| {
        item.quarter_length
            .is_none_or(|length| length == event.quarter_length)
    })
}

/// music21 `search.noteNameSearch`: runs of the pattern's note names.
pub fn note_name_search(events: &[SearchEvent], pattern: &[SearchItem]) -> Vec<usize> {
    search_with(events, pattern, |event, item| match &item.name {
        None => true,
        Some(name) => event.name().as_ref() == Some(name),
    })
}

/// music21 `search.noteNameRhythmicSearch`: runs of the pattern's names
/// and quarter lengths.
pub fn note_name_rhythmic_search(events: &[SearchEvent], pattern: &[SearchItem]) -> Vec<usize> {
    search_with(events, pattern, |event, item| match &item.name {
        None => true,
        Some(name) => {
            event.name().as_ref() == Some(name)
                && item
                    .quarter_length
                    .is_none_or(|length| length == event.quarter_length)
        }
    })
}

fn note_byte(event: &SearchEvent) -> char {
    char::from_u32(event.midi().unwrap_or(127).clamp(0, 127) as u32).unwrap_or('\u{7f}')
}

fn duration_byte(event: &SearchEvent) -> char {
    let mut value = 1;
    if event.quarter_length != 0.0 {
        value = ((event.quarter_length * 256.0).log2() * 10.0) as i64;
        value = value.clamp(1, 127);
    }
    char::from_u32(value as u32).unwrap_or('\u{1}')
}

fn tie_byte(event: &SearchEvent) -> &'static str {
    match event.tie {
        Some(SearchTie::Start) => "s",
        Some(SearchTie::Continue) => "c",
        Some(SearchTie::Stop) => "e",
        None => "",
    }
}

/// music21 `translateStreamToString`: per event, its MIDI number as a
/// character (127 for rests), its duration (`10 log2(256 q)`, 1 to 127) and
/// `s`, `c` or `e` for a tie.
pub fn translate_stream_to_string(events: &[SearchEvent]) -> String {
    let mut out = String::new();
    for event in events {
        out.push(note_byte(event));
        out.push(duration_byte(event));
        out.push_str(tie_byte(event));
    }
    out
}

/// music21 `translateStreamToStringNoRhythm`: the MIDI characters only.
pub fn translate_stream_to_string_no_rhythm(events: &[SearchEvent]) -> String {
    events.iter().map(note_byte).collect()
}

/// music21 `translateStreamToStringOnlyRhythm`: the duration characters only.
pub fn translate_stream_to_string_only_rhythm(events: &[SearchEvent]) -> String {
    events.iter().map(duration_byte).collect()
}

/// music21 `translateDiatonicStreamToString`: a letter per attack (`A`–`G`
/// when the duration stays, `H`–`N` when it grows, `O`–`U` when it
/// shrinks), `Z` for a run of rests, tied continuations left out.
pub fn translate_diatonic_stream_to_string(events: &[SearchEvent]) -> String {
    let mut out = String::new();
    let (mut previous_rest, mut previous_tie) = (false, false);
    let mut previous_length: Option<f64> = None;
    for event in events {
        if event.kind == SearchEventKind::Rest {
            if !previous_rest {
                previous_rest = true;
                out.push('Z');
            }
            continue;
        }
        previous_rest = false;
        if previous_tie {
            if matches!(event.tie, None | Some(SearchTie::Stop)) {
                previous_tie = false;
            }
            continue;
        } else if event.tie.is_some() {
            previous_tie = true;
        }
        let length = event.quarter_length;
        let shift = match previous_length {
            None => 0,
            Some(previous) if previous == length => 0,
            Some(previous) if previous > length => 14,
            Some(_) => 7,
        };
        previous_length = Some(length);
        let Some(pitch) = event.pitches.first() else {
            continue;
        };
        let letter = pitch.step.to_char() as u32 + shift;
        out.push(char::from_u32(letter).unwrap_or('?'));
    }
    out
}

/// music21 `translateIntervalsAndSpeed`: a character per attack for the
/// semitones from the previous attack (clamped to ±13) and whether the
/// duration stayed, shrank or grew; a space for a run of rests.
pub fn translate_intervals_and_speed(events: &[SearchEvent]) -> String {
    let mut out = String::new();
    let (mut previous_rest, mut previous_tie) = (false, false);
    let mut previous_length: Option<f64> = None;
    let mut previous_midi = events
        .iter()
        .find(|e| e.kind == SearchEventKind::Note)
        .and_then(SearchEvent::midi)
        .unwrap_or(60);
    for event in events {
        if event.kind == SearchEventKind::Rest {
            if !previous_rest {
                previous_rest = true;
                out.push(' ');
            }
            continue;
        }
        previous_rest = false;
        if previous_tie {
            if matches!(event.tie, None | Some(SearchTie::Stop)) {
                previous_tie = false;
            }
            continue;
        } else if event.tie.is_some() {
            previous_tie = true;
        }
        let length = event.quarter_length;
        let shift = match previous_length {
            None => 27 + 14,
            Some(previous) if previous == length => 27 + 14,
            Some(previous) if previous > length => 27 * 2 + 14,
            Some(_) => 14,
        };
        previous_length = Some(length);
        let Some(midi) = event.midi() else {
            continue;
        };
        let difference = (previous_midi - midi).clamp(-13, 13);
        previous_midi = midi;
        out.push(char::from_u32((32 + difference + shift) as u32).unwrap_or('?'));
    }
    out
}

/// Python's `difflib.SequenceMatcher(None, a, b).ratio()`, with its
/// default `autojunk`: in a `b` of 200 or more elements, an element that
/// occurs more than `len(b) / 100 + 1` times is left out of match seeds.
pub fn sequence_matcher_ratio<T: Eq + std::hash::Hash>(a: &[T], b: &[T]) -> f64 {
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    let mut b2j: HashMap<&T, Vec<usize>> = HashMap::new();
    for (j, item) in b.iter().enumerate() {
        b2j.entry(item).or_default().push(j);
    }
    if b.len() >= 200 {
        let limit = b.len() / 100 + 1;
        b2j.retain(|_, indices| indices.len() <= limit);
    }
    let longest = |alo: usize, ahi: usize, blo: usize, bhi: usize| -> (usize, usize, usize) {
        let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0);
        let mut j2len: HashMap<usize, usize> = HashMap::new();
        for (i, item) in a.iter().enumerate().take(ahi).skip(alo) {
            let mut next: HashMap<usize, usize> = HashMap::new();
            if let Some(indices) = b2j.get(item) {
                for &j in indices {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    let k = j
                        .checked_sub(1)
                        .and_then(|p| j2len.get(&p))
                        .copied()
                        .unwrap_or(0)
                        + 1;
                    next.insert(j, k);
                    if k > bestsize {
                        besti = i + 1 - k;
                        bestj = j + 1 - k;
                        bestsize = k;
                    }
                }
            }
            j2len = next;
        }
        while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
            besti -= 1;
            bestj -= 1;
            bestsize += 1;
        }
        while besti + bestsize < ahi
            && bestj + bestsize < bhi
            && a[besti + bestsize] == b[bestj + bestsize]
        {
            bestsize += 1;
        }
        (besti, bestj, bestsize)
    };
    let mut matches = 0;
    let mut queue = vec![(0, a.len(), 0, b.len())];
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest(alo, ahi, blo, bhi);
        if k > 0 {
            matches += k;
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    2.0 * matches as f64 / total as f64
}

/// Which encoding a similarity search compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ApproximateSearch {
    /// `approximateNoteSearch`: pitches, durations and ties.
    Notes,
    /// `approximateNoteSearchNoRhythm`: pitches only.
    NoRhythm,
    /// `approximateNoteSearchOnlyRhythm`: durations only.
    OnlyRhythm,
    /// `approximateNoteSearchWeighted`: three parts pitch, one part rhythm.
    Weighted,
}

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

/// music21's `approximateNoteSearch` family: every candidate's similarity
/// to `query`, most similar first (ties keep the candidates' order), as
/// `(candidate index, matchProbability)`.
pub fn approximate_note_search(
    query: &[SearchEvent],
    candidates: &[Vec<SearchEvent>],
    method: ApproximateSearch,
) -> Vec<(usize, f64)> {
    let ratio = |encode: fn(&[SearchEvent]) -> String, other: &[SearchEvent]| {
        sequence_matcher_ratio(&chars(&encode(query)), &chars(&encode(other)))
    };
    let mut scored: Vec<(usize, f64)> = candidates
        .iter()
        .enumerate()
        .map(|(index, other)| {
            let score = match method {
                ApproximateSearch::Notes => ratio(translate_stream_to_string, other),
                ApproximateSearch::NoRhythm => ratio(translate_stream_to_string_no_rhythm, other),
                ApproximateSearch::OnlyRhythm => {
                    ratio(translate_stream_to_string_only_rhythm, other)
                }
                ApproximateSearch::Weighted => {
                    (3.0 * ratio(translate_stream_to_string_no_rhythm, other)
                        + ratio(translate_stream_to_string_only_rhythm, other))
                        / 4.0
                }
            };
            (index, score)
        })
        .collect();
    scored.sort_by(|a, b| (1.0 - a.1).total_cmp(&(1.0 - b.1)));
    scored
}

/// One rhythm of [`most_common_measure_rhythms`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MeasureRhythm {
    /// How many bars have it.
    pub count: usize,
    /// music21's `rhythmString`: the duration characters of the bar.
    pub rhythm_string: String,
    /// The bars (indices in the staff) that have it, in order.
    pub measures: Vec<usize>,
}

/// music21 `search.mostCommonMeasureRhythms` on one staff: its bars grouped
/// by their sequence of durations, most frequent first (ties in order of
/// first appearance). As in music21, a bar written in several voices counts
/// as an empty rhythm, because a `Measure`'s own `notesAndRests` leaves
/// out the notes inside its `Voice`s.
pub fn most_common_measure_rhythms(score: &Score, part: usize, staff: usize) -> Vec<MeasureRhythm> {
    let events = staff_search_events(score, part, staff);
    let Some(staff_ref) = score.parts.get(part).and_then(|p| p.staves.get(staff)) else {
        return Vec::new();
    };
    let mut rhythms: Vec<MeasureRhythm> = Vec::new();
    for (index, measure) in staff_ref.measures.iter().enumerate() {
        let voices = measure.voices.iter().filter(|v| !v.is_empty()).count();
        let rhythm_string = if voices > 1 {
            String::new()
        } else {
            let in_bar: Vec<SearchEvent> = events
                .iter()
                .filter(|e| e.measure == index)
                .cloned()
                .collect();
            translate_stream_to_string_only_rhythm(&in_bar)
        };
        match rhythms
            .iter_mut()
            .find(|r| r.rhythm_string == rhythm_string)
        {
            Some(found) => {
                found.count += 1;
                found.measures.push(index);
            }
            None => rhythms.push(MeasureRhythm {
                count: 1,
                rhythm_string,
                measures: vec![index],
            }),
        }
    }
    rhythms.sort_by_key(|r| std::cmp::Reverse(r.count));
    rhythms
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::Step;

    #[test]
    fn difflib_ratio_matches_python() {
        let r = |a: &str, b: &str| sequence_matcher_ratio(&chars(a), &chars(b));
        assert_eq!(r("abcd", "bcde"), 0.75);
        assert_eq!(r("", ""), 1.0);
        assert!(
            (r(
                "private Thread currentThread;",
                "private volatile Thread currentThread;"
            ) - 0.8656716417910447)
                .abs()
                < 1e-15
        );
    }

    #[test]
    fn encodings_and_searches() {
        let c = |step, ql| SearchEvent::new(vec![Pitch::new(step, 4)], ql, None);
        let events = vec![
            c(Step::C, 1.0),
            c(Step::D, 0.5),
            c(Step::E, 0.5),
            SearchEvent::new(Vec::new(), 1.0, None),
            c(Step::C, 1.0),
            c(Step::D, 0.5),
        ];
        assert_eq!(translate_stream_to_string(&events[..2]), "<P>F");
        assert_eq!(translate_diatonic_stream_to_string(&events), "CREZJR");
        let pattern = [
            SearchItem::new(Some("C"), None),
            SearchItem::new(Some("D"), Some(0.5)),
        ];
        assert_eq!(note_name_rhythmic_search(&events, &pattern), vec![0, 4]);
        assert_eq!(
            rhythmic_search(&events, &vec![SearchItem::new(None, Some(0.5)); 2]),
            vec![1]
        );
    }
}
