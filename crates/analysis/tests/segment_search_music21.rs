//! Contiguous segments and serial matches agree with music21 10.5.2's
//! `search.serial` (`ContiguousSegmentSearcher.byLength` and the six
//! matchers' `find`) under every `reps` setting, with and without chords
//! (`scripts/generate_music21_segment_search_oracle.py`).

use acorde_analysis::{SegmentMatch, SegmentRepeats, contiguous_segments, find_segments};
use acorde_core::{Pitch, Step};
use std::collections::HashMap;

fn pitch(text: &str) -> Pitch {
    let mut chars = text.chars();
    let step = match chars.next().unwrap() {
        'C' => Step::C,
        'D' => Step::D,
        'E' => Step::E,
        'F' => Step::F,
        'G' => Step::G,
        'A' => Step::A,
        'B' => Step::B,
        other => panic!("step {other}"),
    };
    let rest: String = chars.collect();
    let sharps = rest.chars().filter(|c| *c == '#').count() as i8;
    let flats = rest.chars().filter(|c| *c == '-').count() as i8;
    let mut pitch = Pitch::new(step, rest.trim_start_matches(['#', '-']).parse().unwrap());
    pitch.alter = sharps - flats;
    pitch
}

fn repeats(text: &str) -> SegmentRepeats {
    match text {
        "skipConsecutive" => SegmentRepeats::SkipConsecutive,
        "rowsOnly" => SegmentRepeats::RowsOnly,
        "includeAll" => SegmentRepeats::IncludeAll,
        "ignoreAll" => SegmentRepeats::IgnoreAll,
        other => panic!("reps {other}"),
    }
}

fn kind(text: &str) -> SegmentMatch {
    match text {
        "exact" => SegmentMatch::Exact,
        "transposed" => SegmentMatch::Transposed,
        "transformed" => SegmentMatch::Transformed,
        "multiset" => SegmentMatch::Multiset,
        "transposedMultiset" => SegmentMatch::TransposedMultiset,
        "transposedInvertedMultiset" => SegmentMatch::TransposedInvertedMultiset,
        other => panic!("matcher {other}"),
    }
}

fn join(values: &[impl ToString]) -> String {
    values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn segments_and_matches_agree_with_music21() {
    let oracle = include_str!("fixtures/music21_segment_search.tsv");
    let mut lines: HashMap<&str, Vec<Vec<Pitch>>> = HashMap::new();
    let (mut rows, mut mismatches) = (0, Vec::new());
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "L" => {
                let events = f[2]
                    .split(" | ")
                    .map(|chord| chord.split(' ').map(pitch).collect())
                    .collect();
                lines.insert(f[1], events);
            }
            "S" => {
                let events = &lines[f[1]];
                let found =
                    contiguous_segments(events, f[4].parse().unwrap(), repeats(f[2]), f[3] == "1");
                let actual = found.iter().map(|s| join(s)).collect::<Vec<_>>().join(";");
                rows += 1;
                if actual != f[5] {
                    mismatches.push(format!("{line}\n   Acorde {actual}"));
                }
            }
            _ => {
                let events = &lines[f[1]];
                let searched: Vec<Vec<u8>> = f[5]
                    .split(' ')
                    .map(|r| r.split(',').map(|v| v.parse().unwrap()).collect())
                    .collect();
                let found =
                    find_segments(events, &searched, kind(f[4]), repeats(f[2]), f[3] == "1");
                let actual = found
                    .iter()
                    .map(|s| {
                        format!(
                            "{}:{}:{}",
                            join(&s.events),
                            join(&s.active),
                            join(&s.matched)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(";");
                rows += 1;
                if actual != f.get(6).copied().unwrap_or("") {
                    mismatches.push(format!("{line}\n   Acorde {actual}"));
                }
            }
        }
    }
    assert!(rows > 5_000, "{rows} rows");
    assert!(
        mismatches.is_empty(),
        "{} of {rows} rows differ:\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
