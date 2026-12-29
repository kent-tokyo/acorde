//! Aligned `w:` lyric lines.
use super::*;

/// One `w:` line: the voice, the first note of the music line it sits under, and its verse.
pub(super) struct AbcLyricLine {
    pub(super) part: usize,
    pub(super) first_note: usize,
    pub(super) verse: u8,
    pub(super) text: String,
}

/// Split a `w:` line into syllable tokens: `hel-lo` is `hel-` and `-lo`.
pub(super) fn abc_lyric_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for word in line.split_whitespace() {
        if matches!(word, "*" | "_" | "|") || !word.trim_matches('-').contains('-') {
            tokens.push(word.to_string());
            continue;
        }
        let pieces: Vec<&str> = word.split('-').filter(|piece| !piece.is_empty()).collect();
        let last = pieces.len().saturating_sub(1);
        for (index, piece) in pieces.iter().enumerate() {
            let before = if index > 0 || word.starts_with('-') {
                "-"
            } else {
                ""
            };
            let after = if index < last || word.ends_with('-') {
                "-"
            } else {
                ""
            };
            tokens.push(format!("{before}{piece}{after}"));
        }
    }
    tokens
}

pub(super) fn apply_abc_lyrics(score: &mut Score, lyric_lines: &[AbcLyricLine]) {
    for line in lyric_lines {
        let Some(staff) = score
            .parts
            .get_mut(line.part)
            .and_then(|part| part.staves.first_mut())
        else {
            continue;
        };
        let mut notes: Vec<&mut Note> = staff
            .measures
            .iter_mut()
            .flat_map(|measure| measure.voices[0].iter_mut())
            .filter(|note| !note.is_rest)
            .skip(line.first_note)
            .collect();
        let mut cursor = 0usize;
        for token in abc_lyric_tokens(&line.text) {
            match token.as_str() {
                // A bar marker aligns nothing here; `*` skips a note; `_` holds the syllable.
                "|" => continue,
                "*" => {
                    cursor += 1;
                    continue;
                }
                "_" => {
                    if let Some(previous) = cursor.checked_sub(1).and_then(|i| notes.get_mut(i)) {
                        let lyric = if line.verse == 1 {
                            previous.lyric.as_mut()
                        } else {
                            previous
                                .additional_lyrics
                                .iter_mut()
                                .find(|entry| entry.verse == line.verse)
                                .map(|entry| &mut entry.lyric)
                        };
                        if let Some(lyric) = lyric {
                            lyric.extend = true;
                        }
                    }
                    cursor += 1;
                    continue;
                }
                _ => {}
            }
            let Some(note) = notes.get_mut(cursor) else {
                break;
            };
            cursor += 1;
            let text = token.trim_matches('-').replace('~', " ");
            if text.is_empty() {
                continue;
            }
            let syllabic = match (token.starts_with('-'), token.ends_with('-')) {
                (false, false) => "single",
                (false, true) => "begin",
                (true, false) => "end",
                (true, true) => "middle",
            };
            let lyric = acorde_core::Lyric {
                placement_above: None,
                text,
                syllabic: syllabic.to_string(),
                extend: false,
            };
            if line.verse <= 1 {
                note.lyric = Some(lyric);
            } else {
                note.additional_lyrics
                    .retain(|entry| entry.verse != line.verse);
                note.additional_lyrics.push(acorde_core::VerseLyric {
                    verse: line.verse,
                    lyric,
                });
                note.additional_lyrics.sort_by_key(|entry| entry.verse);
            }
        }
    }
}
