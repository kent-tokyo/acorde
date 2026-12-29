//! Measure score reading against reference scores.
//!
//! Usage: `omr_bench <pages-dir> <reference-dir> <id>...`
//! Pages are `<pages-dir>/<id>-<n>.png`, references `<reference-dir>/score_file_<id>.mscz`.

#![allow(clippy::print_stdout)]

use acorde_core::Score;
use std::path::Path;

/// `(onset in 64ths, step and octave, alter, duration in 64ths)`.
type NoteKey = (i64, i32, i8, i64);

/// Notes of every staff, measure by measure.
fn notes(score: &Score) -> Vec<Vec<Vec<NoteKey>>> {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| {
            staff
                .measures
                .iter()
                .map(|measure| {
                    let mut found = Vec::new();
                    for voice in &measure.voices {
                        let mut onset = 0.0;
                        for note in voice.iter().filter(|n| !n.is_grace) {
                            let length = note.duration.beats(note.dot_count);
                            if !note.is_rest {
                                for pitch in &note.pitches {
                                    let index =
                                        i32::from(pitch.octave) * 7 + pitch.step.clone() as i32;
                                    found.push((
                                        (onset * 16.0_f64).round() as i64,
                                        index,
                                        pitch.alter,
                                        (length * 16.0).round() as i64,
                                    ));
                                }
                            }
                            onset += length;
                        }
                    }
                    found
                })
                .collect()
        })
        .collect()
}

/// Matching notes of two measures under `key`.
fn matches<K: PartialEq>(a: &[NoteKey], b: &[NoteKey], key: impl Fn(&NoteKey) -> K) -> usize {
    let mut used = vec![false; b.len()];
    a.iter()
        .filter(|x| {
            let hit = (0..b.len()).find(|&i| !used[i] && key(&b[i]) == key(x));
            if let Some(i) = hit {
                used[i] = true;
            }
            hit.is_some()
        })
        .count()
}

/// Best total matches over order-preserving alignments of measures.
fn aligned<K: PartialEq>(
    a: &[Vec<NoteKey>],
    b: &[Vec<NoteKey>],
    key: impl Fn(&NoteKey) -> K + Copy,
) -> usize {
    let mut row = vec![0usize; b.len() + 1];
    for measure in a {
        let mut diagonal = 0;
        for (j, other) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + matches(measure, other, key))
                .max(above)
                .max(row[j]);
            diagonal = above;
        }
    }
    row[b.len()]
}

/// Order-preserving pairing of staves with the most matching pitches.
fn staff_pairs(a: &[Vec<Vec<NoteKey>>], b: &[Vec<Vec<NoteKey>>]) -> Vec<(usize, usize)> {
    let mut best = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    let value: Vec<Vec<usize>> = a
        .iter()
        .map(|x| b.iter().map(|y| aligned(x, y, |k| (k.1, k.2))).collect())
        .collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            best[i][j] = (best[i - 1][j - 1] + value[i - 1][j - 1])
                .max(best[i - 1][j])
                .max(best[i][j - 1]);
        }
    }
    let (mut i, mut j) = (a.len(), b.len());
    let mut pairs = Vec::new();
    while i > 0 && j > 0 {
        if best[i][j] == best[i - 1][j - 1] + value[i - 1][j - 1] {
            pairs.push((i - 1, j - 1));
            i -= 1;
            j -= 1;
        } else if best[i][j] == best[i - 1][j] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    pairs
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [pages, references, ids @ ..] = args.as_slice() else {
        return Err("usage: omr_bench <pages-dir> <reference-dir> <id>...".into());
    };
    let mut page_files: Vec<_> = std::fs::read_dir(pages)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|entry| entry.path())
        .collect();
    page_files.sort();
    // truth, found, exact, pitch only
    let mut totals = [0usize; 4];
    let mut f1s = Vec::new();
    let mut durations = std::collections::BTreeMap::new();
    let mut onsets = [0usize; 2];
    for id in ids {
        let bytes = std::fs::read(Path::new(references).join(format!("score_file_{id}.mscz")))?;
        let truth = acorde_io::parse_mscz(&bytes)?;
        let prefix = format!("{id}-");
        let mut images = Vec::new();
        for file in &page_files {
            let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with(&prefix) {
                images.push(std::fs::read(file)?);
            }
        }
        let started = std::time::Instant::now();
        let slices: Vec<&[u8]> = images.iter().map(Vec::as_slice).collect();
        let read = acorde_omr::page::read_pages(&slices);
        let seconds = started.elapsed().as_secs_f32() / images.len().max(1) as f32;
        let expected = notes(&truth);
        let found = read.as_ref().map(|d| notes(&d.score)).unwrap_or_default();
        let count = |s: &[Vec<Vec<NoteKey>>]| -> usize { s.iter().flatten().map(Vec::len).sum() };
        let (mut exact, mut pitch) = (0, 0);
        // Staves that are empty in the print may be hidden, so match staves in order.
        for (i, j) in staff_pairs(&expected, &found) {
            exact += aligned(&expected[i], &found[j], |k| *k);
            pitch += aligned(&expected[i], &found[j], |k| (k.1, k.2));
        }
        // Duration confusion of notes matched by pitch within the same measure.
        for (a, b) in expected.iter().zip(&found) {
            for (x, y) in a.iter().zip(b) {
                let mut used = vec![false; y.len()];
                for t in x {
                    if let Some(i) = (0..y.len()).find(|&i| !used[i] && y[i].1 == t.1) {
                        used[i] = true;
                        *durations.entry((t.3, y[i].3)).or_insert(0usize) += 1;
                        onsets[usize::from(t.0 != y[i].0)] += 1;
                    }
                }
            }
        }
        let (n, m) = (count(&expected), count(&found));
        let f1 = |hit: usize| 2.0 * hit as f32 / (n + m).max(1) as f32;
        totals[0] += n;
        totals[1] += m;
        totals[2] += exact;
        totals[3] += pitch;
        f1s.push(f1(exact));
        println!(
            "{id}\tnotes {m}/{n}\tF1 {:.2}\tpitch {:.2}\tmeasures {}/{}\t{:.1}s/page",
            f1(exact),
            f1(pitch),
            found.first().map_or(0, Vec::len),
            expected.first().map_or(0, Vec::len),
            seconds,
        );
    }
    let f1 = |hit: usize| 2.0 * hit as f32 / (totals[0] + totals[1]).max(1) as f32;
    f1s.sort_by(f32::total_cmp);
    println!(
        "total F1 {:.3} pitch {:.3} median {:.3} over {} scores",
        f1(totals[2]),
        f1(totals[3]),
        f1s.get(f1s.len() / 2).copied().unwrap_or(0.0),
        f1s.len()
    );
    let mut confusion: Vec<_> = durations.into_iter().collect();
    confusion.sort_by_key(|c| std::cmp::Reverse(c.1));
    confusion.truncate(14);
    println!("duration (truth, read) x count in 64ths: {confusion:?}");
    println!("onset same/different: {onsets:?}");
    Ok(())
}
