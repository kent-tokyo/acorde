//! Melodic search agrees with music21 10.5.2's `search.base` on generated
//! melodies (`scripts/generate_music21_search_oracle.py`): the byte
//! encodings, exact searches with wildcards, and the similarity rankings
//! through Python's `difflib.SequenceMatcher`, ratios to the last bit.

use acorde_analysis::{
    ApproximateSearch, SearchEvent, SearchItem, SearchTie, approximate_note_search,
    note_name_rhythmic_search, note_name_search, parse_pitch_name, rhythmic_search,
    translate_diatonic_stream_to_string, translate_intervals_and_speed, translate_stream_to_string,
    translate_stream_to_string_no_rhythm, translate_stream_to_string_only_rhythm,
};

fn length(text: &str) -> f64 {
    match text.split_once('/') {
        Some((n, d)) => n.parse::<f64>().unwrap() / d.parse::<f64>().unwrap(),
        None => text.parse().unwrap(),
    }
}

fn melody(text: &str) -> Vec<SearchEvent> {
    text.split_whitespace()
        .map(|token| {
            let mut parts = token.split(':');
            let (pitches, ql, tie) = (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
            );
            let pitches = if pitches == "r" {
                Vec::new()
            } else {
                pitches
                    .split('.')
                    .map(|p| parse_pitch_name(p).unwrap())
                    .collect()
            };
            let tie = match tie {
                "s" => Some(SearchTie::Start),
                "c" => Some(SearchTie::Continue),
                "e" => Some(SearchTie::Stop),
                _ => None,
            };
            SearchEvent::new(pitches, length(ql), tie)
        })
        .collect()
}

fn pattern(text: &str) -> Vec<SearchItem> {
    text.split_whitespace()
        .map(|token| {
            if token == "*" {
                return SearchItem::new(None, None);
            }
            let (name, ql) = token.split_once(':').unwrap();
            SearchItem::new(Some(name), (ql != "*").then(|| length(ql)))
        })
        .collect()
}

fn points(text: &str) -> String {
    let joined: Vec<String> = text.chars().map(|c| (c as u32).to_string()).collect();
    if joined.is_empty() {
        "-".into()
    } else {
        joined.join(" ")
    }
}

fn found(indices: Vec<usize>) -> String {
    let joined: Vec<String> = indices.iter().map(usize::to_string).collect();
    if joined.is_empty() {
        "-".into()
    } else {
        joined.join(" ")
    }
}

#[test]
fn search_matches_music21() {
    let oracle = include_str!("fixtures/music21_search.tsv");
    let mut mismatches = Vec::new();
    let mut rows = 0;
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        rows += 1;
        let actual: Vec<String> = match fields[0] {
            "enc" => {
                let events = melody(fields[1]);
                vec![
                    points(&translate_stream_to_string(&events)),
                    points(&translate_stream_to_string_no_rhythm(&events)),
                    points(&translate_stream_to_string_only_rhythm(&events)),
                    points(&translate_diatonic_stream_to_string(&events)),
                    points(&translate_intervals_and_speed(&events)),
                ]
            }
            "search" => {
                let (events, pattern) = (melody(fields[1]), pattern(fields[2]));
                vec![
                    found(rhythmic_search(&events, &pattern)),
                    found(note_name_search(&events, &pattern)),
                    found(note_name_rhythmic_search(&events, &pattern)),
                ]
            }
            _ => {
                let query = melody(fields[1]);
                let candidates: Vec<Vec<SearchEvent>> = fields[2].split('|').map(melody).collect();
                [
                    ApproximateSearch::Notes,
                    ApproximateSearch::NoRhythm,
                    ApproximateSearch::OnlyRhythm,
                    ApproximateSearch::Weighted,
                ]
                .iter()
                .map(|&method| {
                    approximate_note_search(&query, &candidates, method)
                        .iter()
                        .map(|(index, ratio)| format!("{index}:{}", python_repr(*ratio)))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
            }
        };
        let skip = if fields[0] == "enc" || fields[0] == "rank" {
            2
        } else {
            3
        };
        let skip = if fields[0] == "rank" { 3 } else { skip };
        let expected: Vec<String> = fields[skip..].iter().map(|s| s.to_string()).collect();
        if actual != expected {
            mismatches.push(format!("{line}\n  Acorde {actual:?}"));
        }
    }
    assert_eq!(rows, 1500);
    assert!(
        mismatches.is_empty(),
        "{} rows differ:\n{}",
        mismatches.len(),
        mismatches[..mismatches.len().min(5)].join("\n")
    );
}

/// Python's `repr(float)`: the shortest text that reads back the same.
fn python_repr(value: f64) -> String {
    let text = format!("{value:?}");
    text
}
