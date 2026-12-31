//! Compact, LLM-friendly note text for the MCP server.
//!
//! A note token is `<pitch|[chord]|r>/<duration>[.]*[~]`, for example `C4/4`, `F#5/8.`,
//! `[C4 E4 G4]/2~` or `r/4`. Pitches are a step letter, accidentals (`#`, `##`, `b`, `bb`)
//! and an octave in scientific pitch notation (middle C is `C4`). Durations are the note
//! value's denominator (`1` whole … `128`), or `breve`/`longa`; each `.` adds a dot and a
//! trailing `~` starts a tie to the next note. `read_measures` writes the same tokens that
//! `set_voice_notes` accepts.

use acorde_core::{Duration, Note, Pitch, Score, Step};
use serde_json::{Map, Value, json};

/// Spells a pitch as `C#4`.
pub(crate) fn pitch_name(pitch: &Pitch) -> String {
    let accidental = match pitch.alter {
        a if a > 0 => "#".repeat(a as usize),
        a if a < 0 => "b".repeat(a.unsigned_abs() as usize),
        _ => String::new(),
    };
    format!("{}{accidental}{}", pitch.step.to_char(), pitch.octave)
}

/// Parses `C#4`, `Bb3`, `Fx5` (double sharp) or `c4`.
pub(crate) fn parse_pitch(text: &str) -> Result<Pitch, String> {
    let bad =
        || format!("invalid pitch '{text}'; expected a step, accidentals and octave such as C#4");
    let mut chars = text.trim().chars().peekable();
    let step = chars.next().and_then(Step::from_char).ok_or_else(bad)?;
    let mut alter: i8 = 0;
    while let Some(&c) = chars.peek() {
        match c {
            '#' | '♯' => alter += 1,
            'x' | '𝄪' => alter += 2,
            'b' | '♭' => alter -= 1,
            '♮' | 'n' => {}
            _ => break,
        }
        chars.next();
    }
    if !(-2..=2).contains(&alter) {
        return Err(bad());
    }
    let octave: String = chars.collect();
    let octave: i8 = octave.parse().map_err(|_| bad())?;
    if !(-1..=9).contains(&octave) {
        return Err(bad());
    }
    Ok(Pitch::with_alter(step, octave, alter))
}

fn duration_code(duration: &Duration) -> &'static str {
    match duration {
        Duration::Longa => "longa",
        Duration::Breve => "breve",
        Duration::Whole => "1",
        Duration::Half => "2",
        Duration::Quarter => "4",
        Duration::Eighth => "8",
        Duration::Sixteenth => "16",
        Duration::ThirtySecond => "32",
        Duration::SixtyFourth => "64",
        _ => "128",
    }
}

/// Parses a duration code (`4`, `q`, `quarter`, `Quarter`, `16th`, `breve`, …).
pub(crate) fn parse_duration(text: &str) -> Result<Duration, String> {
    Ok(match text.trim().to_ascii_lowercase().as_str() {
        "longa" => Duration::Longa,
        "breve" | "0" => Duration::Breve,
        "1" | "w" | "whole" => Duration::Whole,
        "2" | "h" | "half" => Duration::Half,
        "4" | "q" | "quarter" => Duration::Quarter,
        "8" | "e" | "eighth" | "8th" => Duration::Eighth,
        "16" | "s" | "sixteenth" | "16th" => Duration::Sixteenth,
        "32" | "thirtysecond" | "thirty_second" | "32nd" => Duration::ThirtySecond,
        "64" | "sixtyfourth" | "sixty_fourth" | "64th" => Duration::SixtyFourth,
        "128" | "hundredtwentyeighth" | "hundred_twenty_eighth" | "128th" => {
            Duration::HundredTwentyEighth
        }
        _ => {
            return Err(format!(
                "invalid duration '{text}'; use 1, 2, 4, 8, 16, 32, 64, 128, breve or longa"
            ));
        }
    })
}

/// Writes a note as a token (`[C4 E4]/4.~`).
pub(crate) fn note_token(note: &Note) -> String {
    let head = if note.is_rest || note.pitches.is_empty() {
        "r".to_string()
    } else if note.pitches.len() == 1 {
        pitch_name(&note.pitches[0])
    } else {
        let names: Vec<_> = note.pitches.iter().map(pitch_name).collect();
        format!("[{}]", names.join(" "))
    };
    format!(
        "{head}/{}{}{}",
        duration_code(&note.duration),
        ".".repeat(note.dot_count as usize),
        if note.tie_start && !note.is_rest {
            "~"
        } else {
            ""
        }
    )
}

/// Parses a token into a fresh note (new id, no notation beyond pitches, rhythm and tie).
pub(crate) fn parse_note_token(token: &str) -> Result<Note, String> {
    let bad = |why: &str| format!("invalid note '{token}': {why}");
    let (head, rhythm) = token
        .trim()
        .rsplit_once('/')
        .ok_or_else(|| bad("expected <pitch>/<duration>, for example C4/4 or r/2"))?;
    let tie = rhythm.ends_with('~');
    let rhythm = rhythm.trim_end_matches('~');
    let dots = rhythm.len() - rhythm.trim_end_matches('.').len();
    let duration = parse_duration(rhythm.trim_end_matches('.')).map_err(|e| bad(&e))?;
    if dots > 3 {
        return Err(bad("at most 3 dots"));
    }
    let head = head.trim();
    let mut note = if head.eq_ignore_ascii_case("r") {
        if tie {
            return Err(bad("a rest cannot be tied"));
        }
        Note::rest(duration)
    } else {
        let inner = head
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .unwrap_or(head);
        let pitches = inner
            .split_whitespace()
            .map(parse_pitch)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| bad(&e))?;
        let Some(first) = pitches.first().cloned() else {
            return Err(bad("no pitch"));
        };
        let mut note = Note::new(first, duration);
        note.pitches = pitches;
        note.tie_start = tie;
        note
    };
    note.dot_count = dots as u8;
    Ok(note)
}

/// Marks tie ends after tie starts inside one voice, so `C4/2~ C4/2` is a complete tie.
pub(crate) fn link_ties(notes: &mut [Note]) {
    for i in 1..notes.len() {
        if notes[i - 1].tie_start && !notes[i].is_rest && notes[i].pitches == notes[i - 1].pitches {
            notes[i].tie_end = true;
        }
    }
}

fn note_json(index: usize, note: &Note) -> Value {
    let mut entry = Map::new();
    entry.insert("note_index".into(), json!(index));
    entry.insert("id".into(), json!(note.id));
    entry.insert("token".into(), json!(note_token(note)));
    if note.tie_end {
        entry.insert("tie_end".into(), json!(true));
    }
    if let Some(t) = &note.tuplet {
        entry.insert(
            "tuplet".into(),
            json!(format!("{}:{}", t.actual_notes, t.normal_notes)),
        );
    }
    if note.is_grace {
        entry.insert("grace".into(), json!(true));
    }
    if let Some(cents) = note.pitches.iter().find(|p| p.microtone_cents != 0) {
        entry.insert("microtone_cents".into(), json!(cents.microtone_cents));
    }
    if let Some(d) = &note.dynamic {
        entry.insert("dynamic".into(), json!(d));
    }
    if !note.articulations.is_empty() {
        entry.insert("articulations".into(), json!(note.articulations));
    }
    if let Some(l) = &note.lyric {
        entry.insert("lyric".into(), json!(l.text));
    }
    if let Some(c) = &note.chord_symbol {
        let mut text = format!("{} {}", c.root, c.kind);
        if let Some(bass) = &c.bass {
            text.push_str(&format!("/{bass}"));
        }
        entry.insert("chord_symbol".into(), json!(text));
    }
    if note.slur_start {
        entry.insert("slur_start".into(), json!(true));
    }
    if note.slur_end {
        entry.insert("slur_end".into(), json!(true));
    }
    Value::Object(entry)
}

/// Largest number of measures one `read_measures` call returns.
pub(crate) const MAX_READ_MEASURES: usize = 32;

/// Lists parts and the notes of a measure range as tokens, measure by measure.
pub(crate) fn read_measures(
    score: &Score,
    start: usize,
    end: Option<usize>,
    part: Option<usize>,
) -> Result<Value, String> {
    let count = score
        .parts
        .iter()
        .flat_map(|p| p.staves.iter())
        .map(|s| s.measures.len())
        .max()
        .unwrap_or(0);
    let end = end.unwrap_or(start.saturating_add(8));
    if end.saturating_sub(start) > MAX_READ_MEASURES {
        return Err(format!(
            "at most {MAX_READ_MEASURES} measures per call; narrow start_measure..end_measure"
        ));
    }
    let end = end.min(count);
    if start >= end {
        return Err(format!(
            "empty measure range {start}..{end}; the score has {count} measures (0-based)"
        ));
    }
    if let Some(p) = part
        && p >= score.parts.len()
    {
        return Err(format!(
            "part_index {p} is out of range; the score has {} parts",
            score.parts.len()
        ));
    }
    let parts: Vec<Value> = score
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            json!({
                "part_index": i,
                "name": p.name,
                "staves": p.staves.iter().map(|s| json!(s.clef)).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut measures = Vec::new();
    for m in start..end {
        let mut entry = Map::new();
        entry.insert("measure_index".into(), json!(m));
        let mut staves = Vec::new();
        for (pi, p) in score.parts.iter().enumerate() {
            if part.is_some_and(|want| want != pi) {
                continue;
            }
            for (si, staff) in p.staves.iter().enumerate() {
                let Some(measure) = staff.measures.get(m) else {
                    continue;
                };
                if !entry.contains_key("number") {
                    entry.insert("number".into(), json!(measure.number));
                    if let Some(ts) = &measure.time_sig {
                        entry.insert(
                            "time_signature".into(),
                            json!(format!("{}/{}", ts.numerator, ts.denominator)),
                        );
                    }
                    if let Some(k) = &measure.key_sig {
                        entry.insert("key_signature".into(), json!(k));
                    }
                    if let Some(t) = measure.tempo {
                        entry.insert("tempo_bpm".into(), json!(t));
                    }
                    if let Some(length) = &measure.actual_length {
                        entry.insert("actual_length".into(), json!(length));
                    }
                    if let Some(r) = &measure.rehearsal {
                        entry.insert("rehearsal".into(), json!(r));
                    }
                }
                let voices: Vec<Value> = measure
                    .voices
                    .iter()
                    .enumerate()
                    .filter(|(_, notes)| !notes.is_empty())
                    .map(|(vi, notes)| {
                        json!({
                            "voice": vi,
                            "notes": notes.iter().enumerate().map(|(ni, n)| note_json(ni, n)).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                let mut staff_entry =
                    json!({ "part_index": pi, "staff_index": si, "voices": voices });
                if let Some(clef) = &measure.clef {
                    staff_entry["clef"] = json!(clef);
                }
                staves.push(staff_entry);
            }
        }
        entry.insert("staves".into(), json!(staves));
        measures.push(Value::Object(entry));
    }
    let ts = &score.settings.time_signature;
    Ok(json!({
        "measure_count": count,
        "start_measure": start,
        "end_measure": end,
        "time_signature": format!("{}/{}", ts.numerator, ts.denominator),
        "key_signature": score.settings.key_signature,
        "parts": parts,
        "measures": measures,
        "token_format": "pitch/duration[.][~]: C4/4, F#5/8., [C4 E4 G4]/2~, r/4; durations 1 2 4 8 16 32 64 128 breve longa",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_round_trip() {
        for token in [
            "C4/4",
            "F#5/8.",
            "[C4 E4 G4]/2~",
            "r/1",
            "Bbb3/16..",
            "D##-1/breve",
        ] {
            let note = parse_note_token(token).expect(token);
            assert_eq!(note_token(&note), token);
        }
        assert_eq!(
            note_token(&parse_note_token("cx4/quarter").expect("alias")),
            "C##4/4"
        );
    }

    #[test]
    fn rejects_malformed_tokens() {
        for token in [
            "C4", "H4/4", "C4/3", "r/4~", "C10/4", "C###4/4", "[]/4", "C4/4....",
        ] {
            assert!(parse_note_token(token).is_err(), "{token}");
        }
    }

    #[test]
    fn links_ties_between_equal_pitches() {
        let mut notes: Vec<_> = ["C4/2~", "C4/2", "D4/2~", "E4/2"]
            .iter()
            .map(|t| parse_note_token(t).expect(t))
            .collect();
        link_ties(&mut notes);
        assert!(notes[1].tie_end);
        assert!(!notes[3].tie_end);
    }

    #[test]
    fn every_duration_has_a_code_that_reads_back() {
        for code in [
            "longa", "breve", "1", "2", "4", "8", "16", "32", "64", "128",
        ] {
            assert_eq!(duration_code(&parse_duration(code).expect(code)), code);
        }
        for (alias, code) in [("32nd", "32"), ("64th", "64"), ("128th", "128"), ("e", "8")] {
            assert_eq!(duration_code(&parse_duration(alias).expect(alias)), code);
        }
        assert_eq!(pitch_name(&parse_pitch("F♯4").expect("sharp")), "F#4");
        assert_eq!(pitch_name(&parse_pitch("Bn4").expect("natural")), "B4");
        assert!(parse_pitch("C#").is_err());
    }

    #[test]
    fn a_note_entry_lists_only_the_marks_it_has() {
        let plain = parse_note_token("C4/4").expect("note");
        let value = note_json(0, &plain);
        assert_eq!(value.as_object().map(Map::len), Some(3), "{value}");
        let mut marked = plain.clone();
        marked.tie_end = true;
        marked.is_grace = true;
        marked.slur_start = true;
        marked.slur_end = true;
        marked.dynamic = Some(acorde_core::Dynamic::Mf);
        marked.pitches[0].microtone_cents = 50;
        marked.tuplet = serde_json::from_value(json!({
            "actual_notes": 3, "normal_notes": 2
        }))
        .ok();
        let value = note_json(1, &marked);
        for (key, expected) in [
            ("tie_end", json!(true)),
            ("grace", json!(true)),
            ("slur_start", json!(true)),
            ("slur_end", json!(true)),
            ("dynamic", json!(acorde_core::Dynamic::Mf)),
            ("microtone_cents", json!(50)),
        ] {
            assert_eq!(value[key], expected, "{key}");
        }
    }
}
