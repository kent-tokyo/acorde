mod voice_grouping;

use crate::note_is_beamable as abc_note_is_beamable;
use crate::{Diagnostic, DiagnosticSeverity, Error, MAX_ABC_LINE_BYTES, MAX_INPUT_BYTES};
/// Parse ABC notation (.abc) into a Score.
///
/// Supports a useful subset of ABC notation:
///   - Header fields: X, T, C, M (meter), L (unit length), Q (tempo), K (key), w (lyrics)
///   - Notes: C D E F G A B (uppercase = octave 4), c d e f g a b (octave 5)
///   - Octave: , lowers by one octave, ' raises by one octave (stackable)
///   - Accidentals: ^ = sharp, _ = flat, = = natural (before note)
///   - Duration: number after note multiplies, / divides (C2 = half, C/ = 1/8 unit)
///   - Rests: z (normal rest), Z (whole-measure rest)
///   - Bar lines: |, ||, |:, :|, ::
///   - Chords: [CEG] simultaneous notes
///   - Voice grouping: %%score / %%staves (braces, brackets, voices and barlines)
///   - Comments: % to end of line
///
/// Reference: <https://abcnotation.com/wiki/abc:standard:v2.1>
use acorde_core::{
    Barline, BeamState, ChordSymbol, Clef, Duration, Dynamic, HairpinKind, KeySignature, Measure,
    Note, Part, Pitch, Score, Staff, Step, StyledText, TextStyle, TimeSignature, TupletBoundary,
    TupletInfo,
};
use std::collections::BTreeMap;

mod export;
pub use export::*;
mod header;
use header::*;
mod notes;
use notes::*;
mod body;
use body::*;
mod lyrics;
use lyrics::*;

const MAX_LINES: usize = 10_000;
const MAX_NOTES: usize = 100_000;
const MAX_DIAGNOSTICS: usize = 1_024;
const MAX_TUNES: usize = 10_000;
/// A longer tunebook default is ignored, since it is repeated for every tune.
const MAX_DEFAULT_FIELD_BYTES: usize = 256;
type AbcChord = Vec<AbcParsedPitch>;

/// One pitch as it appears in ABC, before key and bar accidentals are applied.
///
/// `None` means that ABC did not spell an accidental. This distinction is essential: an
/// unmarked F in `K:G` sounds F-sharp, while `=F` explicitly cancels it for the bar.
#[derive(Clone)]
struct AbcParsedPitch {
    step: Step,
    octave: i8,
    alter: Option<i8>,
    microtone_cents: Option<i16>,
}

#[derive(Clone, Copy)]
struct AbcAccidental {
    alter: i8,
    microtone_cents: i16,
}

/// Accidentals in ABC last to the end of the bar for a written pitch and octave.
#[derive(Default)]
struct AbcAccidentalScope {
    values: BTreeMap<(char, i8), AbcAccidental>,
}

impl AbcAccidentalScope {
    fn clear(&mut self) {
        self.values.clear();
    }

    fn get(&self, step: &Step, octave: i8) -> Option<AbcAccidental> {
        self.values.get(&(step.to_char(), octave)).copied()
    }

    fn set(&mut self, step: &Step, octave: i8, accidental: AbcAccidental) {
        self.values.insert((step.to_char(), octave), accidental);
    }
}

/// Report ABC constructs that are accepted as input but have no canonical model field.
///
/// This deliberately reports only constructs that can be identified without guessing at the
/// body grammar. Unknown headers and standard decoration delimiters are source-located; ordinary
/// comments remain lossless by definition because they are not score semantics.
pub fn loss_diagnostics(text: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut tunes = 0usize;
    for (line_index, raw_line) in text.lines().enumerate() {
        let line_number = line_index + 1;
        let line = raw_line.split('%').next().unwrap_or_default();
        // `|:` opening a music line is a repeat, not a field.
        if line.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && line.as_bytes().get(1) == Some(&b':')
        {
            let field = &line[0..1];
            if field == "X" {
                tunes += 1;
                if tunes == 2 {
                    let mut diagnostic = Diagnostic::warning(
                        "abc.multiple-tunes",
                        "ABC input holds several tunes and only the last one is read; \
                         split it with split_abc_tunes first",
                    );
                    diagnostic.source_location = Some(format!("/line/{line_number}/header/X"));
                    diagnostic.preserved_value = Some(line[2..].trim().to_string());
                    diagnostics.push(diagnostic);
                }
            }
            if !matches!(field, "X" | "T" | "C" | "M" | "L" | "Q" | "K" | "V" | "w") {
                let mut diagnostic = Diagnostic::warning(
                    "abc.unsupported-header",
                    format!("ABC header field '{field}' is outside acorde's supported subset"),
                );
                diagnostic.severity = DiagnosticSeverity::Warning;
                diagnostic.source_location = Some(format!("/line/{line_number}/header/{field}"));
                diagnostic.preserved_value = Some(line[2..].trim().to_string());
                diagnostics.push(diagnostic);
            }
        }

        let chars: Vec<char> = line.chars().collect();
        let mut index = 0;
        while index < chars.len() {
            let delimiter = chars[index];
            if delimiter == '[' && chars.get(index + 1).is_some_and(char::is_ascii_digit) {
                let mut end = index + 1;
                while chars.get(end).is_some_and(char::is_ascii_digit) {
                    end += 1;
                }
                if chars.get(end) == Some(&',') {
                    let mut value_end = end + 1;
                    while chars
                        .get(value_end)
                        .is_some_and(|character| character.is_ascii_digit() || *character == ',')
                    {
                        value_end += 1;
                    }
                    let value: String = chars[index..value_end].iter().collect();
                    let mut diagnostic = Diagnostic::warning(
                        "abc.unsupported-volta",
                        "ABC multi-number volta endings are outside the canonical subset",
                    );
                    diagnostic.source_location =
                        Some(format!("/line/{line_number}/volta/{}", index + 1));
                    diagnostic.preserved_value = Some(value);
                    diagnostics.push(diagnostic);
                    index = value_end;
                    if diagnostics.len() >= MAX_DIAGNOSTICS {
                        return diagnostics;
                    }
                    continue;
                }
            }
            if delimiter != '!' && delimiter != '+' {
                index += 1;
                continue;
            }
            let Some(end) = chars[index + 1..]
                .iter()
                .position(|character| *character == delimiter)
                .map(|offset| index + offset + 1)
            else {
                break;
            };
            let value: String = chars[index + 1..end].iter().collect();
            if abc_decoration_articulation(&value).is_none()
                && Dynamic::from_musicxml_str(value.trim()).is_none()
                && !matches!(
                    value.trim(),
                    "crescendo("
                        | "<("
                        | "diminuendo("
                        | ">("
                        | "crescendo)"
                        | "<)"
                        | "diminuendo)"
                        | ">)"
                )
            {
                let mut diagnostic = Diagnostic::warning(
                    "abc.unsupported-decoration",
                    "ABC decoration is not represented by the canonical score model",
                );
                diagnostic.source_location =
                    Some(format!("/line/{line_number}/decoration/{}", index + 1));
                diagnostic.preserved_value = Some(value);
                diagnostics.push(diagnostic);
            }
            index = end + 1;
            if diagnostics.len() >= MAX_DIAGNOSTICS {
                return diagnostics;
            }
        }
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            return diagnostics;
        }
    }
    diagnostics
}

/// Split an ABC tunebook into its tunes, each a text [`parse_abc`] can read by itself.
///
/// A tune starts at an `X:` line and ends at the first empty line after its `K:` field (ABC 2.1
/// §2.2), so notes between tunes are left out. `C:`, `L:` and `M:` fields before the first tune
/// are defaults for every tune and are repeated in front of each one. Text without an `X:` line
/// gives an empty list.
pub fn split_abc_tunes(text: &str) -> Result<Vec<String>, Error> {
    if text.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge(text.len()));
    }
    let mut defaults: BTreeMap<&str, &str> = BTreeMap::new();
    let mut tunes: Vec<String> = Vec::new();
    let mut in_body = false;
    let mut ended = false;
    for line in text.lines() {
        if line.starts_with("X:") {
            if tunes.len() >= MAX_TUNES {
                return Err(Error::Abc(format!("input exceeds {MAX_TUNES} tunes")));
            }
            let mut tune = String::new();
            for default in defaults.values() {
                tune.push_str(default);
                tune.push('\n');
            }
            tunes.push(tune);
            in_body = false;
            ended = false;
        }
        let Some(tune) = tunes.last_mut() else {
            if let Some(field @ ("C:" | "L:" | "M:")) = line.get(..2)
                && line.len() <= MAX_DEFAULT_FIELD_BYTES
            {
                defaults.insert(field, line);
            }
            continue;
        };
        ended |= in_body && line.trim().is_empty();
        if ended {
            continue;
        }
        in_body |= line.starts_with("K:");
        tune.push_str(line);
        tune.push('\n');
    }
    Ok(tunes)
}

/// Cut a music line at its inline `[V:id]` fields, giving each `V:id` field (`true`) and each
/// stretch of music (`false`) in order. Quoted text is left alone.
fn split_inline_voices(line: &str) -> Vec<(bool, &str)> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    for (index, ch) in line.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        }
        if index < start || quoted || !line[index..].starts_with("[V:") {
            continue;
        }
        let Some(length) = line[index..].find(']') else {
            break;
        };
        pieces.push((false, &line[start..index]));
        pieces.push((true, &line[index + 1..index + length]));
        start = index + length + 1;
    }
    pieces.push((false, &line[start..]));
    pieces.retain(|(is_field, piece)| *is_field || !piece.trim().is_empty());
    pieces
}

/// Read one ABC tune.
///
/// Given a tunebook, this keeps the music of the last tune only. Use [`split_abc_tunes`] to read
/// all of them.
pub fn parse_abc(text: &str) -> Result<Score, Error> {
    parse_abc_with_grouping_diagnostics(text).map(|(score, _)| score)
}

pub(super) fn parse_abc_with_grouping_diagnostics(
    text: &str,
) -> Result<(Score, Vec<Diagnostic>), Error> {
    if text.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge(text.len()));
    }
    if text.trim().is_empty() {
        return Err(Error::Empty);
    }

    let mut score = Score::default();
    score.parts.clear();

    let mut part = Part::new("Piano", "Pno.");
    part.staves.push(Staff::new(Clef::Treble));
    score.parts.push(part);

    let mut in_header = true;
    let mut unit_den: u32 = 8;
    let mut time = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let mut current_measure_number = 0u32;
    let mut note_count = 0usize;
    let mut current_part_index = 0usize;
    let mut lyric_lines: Vec<AbcLyricLine> = Vec::new();
    // Per voice: its first note on the latest music line, and the verse its next `w:` gives.
    let mut line_starts: Vec<usize> = Vec::new();
    let mut next_verse: Vec<u8> = Vec::new();
    let mut pending_tie_end = false;
    let mut pending_slur_start = false;
    let mut grace_group_active = false;
    let mut voice_ids: Vec<String> = Vec::new();
    // Per part: the `stem=up`/`stem=down` a `V:` field gave, if any.
    let mut voice_stems: Vec<Option<bool>> = Vec::new();
    let mut grouping = None;
    let mut grouping_diagnostics = Vec::new();
    let mut part_states = vec![AbcPartParseState::new(score.settings.key_signature.clone())];

    for (line_idx, raw_line) in text.lines().enumerate() {
        if line_idx >= MAX_LINES {
            return Err(Error::Abc(format!("input exceeds {MAX_LINES} lines")));
        }

        if raw_line.len() > MAX_ABC_LINE_BYTES {
            return Err(Error::Abc(format!(
                "line exceeds {MAX_ABC_LINE_BYTES} bytes"
            )));
        }
        let trimmed = raw_line.trim();
        match voice_grouping::parse(trimmed) {
            Ok(Some(directive)) if in_header && grouping.is_none() => {
                grouping = Some((directive, line_idx + 1, trimmed.to_string()));
                continue;
            }
            Ok(Some(_)) => {
                let mut diagnostic = Diagnostic::warning(
                    "abc.unsupported-voice-grouping",
                    "repeated or body voice grouping cannot be represented for the whole score",
                );
                diagnostic.source_location = Some(format!("/line/{}/directive", line_idx + 1));
                diagnostic.preserved_value = Some(trimmed.to_string());
                if grouping_diagnostics.len() < MAX_DIAGNOSTICS {
                    grouping_diagnostics.push(diagnostic);
                }
                continue;
            }
            Err(reason) => {
                let mut diagnostic = Diagnostic::warning("abc.invalid-voice-grouping", reason);
                diagnostic.source_location = Some(format!("/line/{}/directive", line_idx + 1));
                diagnostic.preserved_value = Some(trimmed.to_string());
                if grouping_diagnostics.len() < MAX_DIAGNOSTICS {
                    grouping_diagnostics.push(diagnostic);
                }
                continue;
            }
            Ok(None) => {}
        }
        let line = if let Some(p) = raw_line.find('%') {
            &raw_line[..p]
        } else {
            raw_line
        };
        let line = line.trim_end();
        if line.len() > MAX_ABC_LINE_BYTES {
            return Err(Error::Abc(format!(
                "line exceeds {MAX_ABC_LINE_BYTES} bytes"
            )));
        }
        if line.is_empty() {
            continue;
        }

        // `w:` lines under a music line are its verses, in order.
        if let Some(text) = line.strip_prefix("w:") {
            if !in_header {
                let part = current_part_index;
                let first_note = line_starts.get(part).copied().unwrap_or(0);
                let verse = next_verse.get(part).copied().unwrap_or(1);
                lyric_lines.push(AbcLyricLine {
                    part,
                    first_note,
                    verse,
                    text: text.trim().to_string(),
                });
                if let Some(next) = next_verse.get_mut(part) {
                    *next = next
                        .saturating_add(1)
                        .min(acorde_core::VerseLyric::MAX_VERSE);
                }
            }
            continue;
        }

        // `[V:id]` inside a music line changes voice there; each piece is read as its own line.
        let pieces = if !in_header && line.contains("[V:") {
            split_inline_voices(line)
        } else {
            vec![(true, line)]
        };
        // Voices whose first note on this line is already known, for the `w:` lines below it.
        let mut started: Vec<usize> = Vec::new();
        for (is_field, line) in pieces {
            let was_header = in_header;
            let is_key_field = line.starts_with("K:");
            let (previous_part, open_tie) = (current_part_index, pending_tie_end);
            if is_field
                && parse_abc_header_line(
                    line,
                    AbcHeaderContext {
                        score: &mut score,
                        unit_den: &mut unit_den,
                        time: &mut time,
                        current_measure_number: &mut current_measure_number,
                        current_part_index: &mut current_part_index,
                        in_header: &mut in_header,
                        lyric_lines: &mut lyric_lines,
                        pending_tie_end: &mut pending_tie_end,
                        pending_slur_start: &mut pending_slur_start,
                        grace_group_active: &mut grace_group_active,
                        voice_ids: &mut voice_ids,
                        voice_stems: &mut voice_stems,
                    },
                )?
            {
                while part_states.len() <= current_part_index {
                    part_states.push(AbcPartParseState::new(score.settings.key_signature.clone()));
                }
                if line.starts_with("V:") {
                    part_states[previous_part].open_tie = open_tie;
                    pending_tie_end = std::mem::take(&mut part_states[current_part_index].open_tie);
                } else if line.starts_with("X:") {
                    for state in &mut part_states {
                        state.open_tie = false;
                    }
                }
                if is_key_field {
                    let key = if was_header {
                        score.settings.key_signature.clone()
                    } else {
                        score
                            .parts
                            .get(current_part_index)
                            .and_then(|part| part.staves.first())
                            .and_then(|staff| staff.measures.last())
                            .and_then(|measure| measure.key_sig.clone())
                            .unwrap_or_else(|| score.settings.key_signature.clone())
                    };
                    part_states[current_part_index].set_key(key);
                }
                continue;
            }

            if !in_header {
                let part = current_part_index;
                if line_starts.len() <= part {
                    line_starts.resize(part + 1, 0);
                    next_verse.resize(part + 1, 1);
                }
                if !started.contains(&part) {
                    started.push(part);
                    line_starts[part] = score
                        .parts
                        .get(part)
                        .and_then(|p| p.staves.first())
                        .map_or(0, |staff| {
                            staff
                                .measures
                                .iter()
                                .flat_map(|measure| measure.voices[0].iter())
                                .filter(|note| !note.is_rest)
                                .count()
                        });
                    next_verse[part] = 1;
                }
                parse_body_line(
                    line,
                    AbcBodyContext {
                        score: &mut score,
                        unit_den: &mut unit_den,
                        time: &mut time,
                        current_measure_number: &mut current_measure_number,
                        note_count: &mut note_count,
                        pending_tie_end: &mut pending_tie_end,
                        pending_slur_start: &mut pending_slur_start,
                        grace_group_active: &mut grace_group_active,
                        part_index: current_part_index,
                        key_state: &mut part_states[current_part_index],
                    },
                )?;
            }
        }
    }

    // A barline opens the next bar even at the end of a line; the last one stays empty.
    for part in &mut score.parts {
        if let Some(staff) = part.staves.first_mut() {
            while staff.measures.len() > 1
                && staff
                    .measures
                    .last()
                    .is_some_and(|m| m.voices.iter().all(Vec::is_empty))
            {
                staff.measures.pop();
            }
            close_abc_volta_spans(staff);
        }
    }
    // Finish a final bar even when the source omits its closing barline. A short
    // cadence has its own written length and must not acquire synthetic rests.
    let beats = time.total_beats();
    for part in &mut score.parts {
        if let Some(m) = part
            .staves
            .first_mut()
            .and_then(|staff| staff.measures.last_mut())
        {
            finish_abc_measure(m, beats);
        }
    }

    apply_abc_lyrics(&mut score, &lyric_lines);

    // Renumber and annotate first measure with the header's key and meter (body K:/M: fields
    // are changes on their own bars).
    let key = score.settings.key_signature.clone();
    let ts = score.settings.time_signature.clone();
    for part in &mut score.parts {
        if let Some(staff) = part.staves.first_mut() {
            for (i, m) in staff.measures.iter_mut().enumerate() {
                m.number = i as u32 + 1;
                if i == 0 {
                    m.time_sig.get_or_insert_with(|| ts.clone());
                    m.key_sig.get_or_insert_with(|| key.clone());
                }
            }
        }
    }

    let measure_count: usize = score
        .parts
        .iter()
        .map(|part| part.staves.first().map_or(0, |staff| staff.measures.len()))
        .sum();

    if measure_count == 0 {
        return Err(Error::Empty);
    }

    // ABC whitespace is an authored beam boundary. A short note left outside an explicit
    // run must stay unbeamed when a renderer opts into default grouping for other formats.
    for note in score
        .parts
        .iter_mut()
        .flat_map(|part| &mut part.staves)
        .flat_map(|staff| &mut staff.measures)
        .flat_map(|measure| measure.voices.iter_mut().flatten())
    {
        if abc_note_is_beamable(note) && note.beam == BeamState::None {
            note.explicit_unbeamed = true;
        }
    }

    // `V: stem=up|down` fixes the stem direction of every pitched note in that voice.
    for (part, direction) in score.parts.iter_mut().zip(&voice_stems) {
        let Some(up) = *direction else { continue };
        for note in part
            .staves
            .iter_mut()
            .flat_map(|staff| &mut staff.measures)
            .flat_map(|measure| measure.voices.iter_mut().flatten())
            .filter(|note| !note.is_rest)
        {
            note.stem_up = Some(up);
        }
    }

    if let Some((directive, line, source)) = grouping {
        let result = directive
            .flatten()
            .and_then(|group| voice_grouping::apply(&mut score, &voice_ids, &group));
        let reasons = match result {
            Ok(reasons) => reasons,
            Err(reason) => vec![reason.to_string()],
        };
        for reason in reasons
            .into_iter()
            .take(MAX_DIAGNOSTICS.saturating_sub(grouping_diagnostics.len()))
        {
            let mut diagnostic = Diagnostic::warning("abc.voice-grouping-loss", reason);
            diagnostic.source_location = Some(format!("/line/{line}/directive"));
            diagnostic.preserved_value = Some(source.clone());
            grouping_diagnostics.push(diagnostic);
        }
    }
    Ok((score, grouping_diagnostics))
}

/// ABC marks the start of an ending with `[1`, `[2`, etc. Its end is implicit
/// at a repeat/final barline or just before the next ending. Record that end
/// so playback can skip the complete ending on the other passes.
fn close_abc_volta_spans(staff: &mut Staff) {
    let starts: Vec<usize> = staff
        .measures
        .iter()
        .enumerate()
        .filter_map(|(index, measure)| {
            measure
                .volta
                .as_ref()
                .is_some_and(|volta| volta.kind == "begin")
                .then_some(index)
        })
        .collect();

    for (position, &start) in starts.iter().enumerate() {
        let next_start = starts
            .get(position + 1)
            .copied()
            .unwrap_or(staff.measures.len());
        let end = (start..next_start)
            .find(|&index| {
                matches!(
                    staff.measures[index].barline_right,
                    Barline::RepeatEnd | Barline::RepeatBoth | Barline::Final
                )
            })
            .unwrap_or(next_start - 1);
        if end == start {
            if let Some(volta) = staff.measures[start].volta.as_mut() {
                volta.kind = "begin_end".to_string();
            }
        } else {
            let mut volta = staff.measures[start].volta.clone().expect("volta start");
            volta.kind = "end".to_string();
            staff.measures[end].volta = Some(volta);
        }
    }
}

// ── body line parser ──────────────────────────────────────────────────────────

/// Parse one ABC barline token and return its right-side and next-measure forms.
fn parse_barline(chars: &[char], index: usize) -> Option<(Barline, Barline, usize)> {
    let first = *chars.get(index)?;
    let second = chars.get(index + 1).copied();
    let (barline, consumed) = match (first, second) {
        ('|', Some(':')) => (Barline::RepeatStart, 2),
        (':', Some('|')) => (Barline::RepeatEnd, 2),
        (':', Some(':')) => (Barline::RepeatBoth, 2),
        ('|', Some('|')) => (Barline::Double, 2),
        ('|', Some(']')) => (Barline::Final, 2),
        ('|', _) => (Barline::Normal, 1),
        _ => return None,
    };
    let left = match barline {
        Barline::RepeatStart | Barline::RepeatBoth | Barline::Double => barline.clone(),
        Barline::RepeatEnd | Barline::Normal => Barline::Normal,
        _ => Barline::Normal,
    };
    Some((barline, left, index + consumed))
}

fn abc_decoration_articulation(value: &str) -> Option<acorde_core::Articulation> {
    match value.trim().to_ascii_lowercase().as_str() {
        "dot" | "staccato" => Some(acorde_core::Articulation::Staccato),
        "staccatissimo" => Some(acorde_core::Articulation::Staccatissimo),
        "accent" => Some(acorde_core::Articulation::Accent),
        "tenuto" => Some(acorde_core::Articulation::Tenuto),
        "marcato" => Some(acorde_core::Articulation::Marcato),
        "fermata" => Some(acorde_core::Articulation::Fermata),
        "trill" => Some(acorde_core::Articulation::Trill),
        "mordent" | "uppermordent" => Some(acorde_core::Articulation::Mordent),
        "invertedmordent" | "lowermordent" => Some(acorde_core::Articulation::InvertedMordent),
        "turn" => Some(acorde_core::Articulation::Turn),
        "invertedturn" | "inverted-turn" => Some(acorde_core::Articulation::InvertedTurn),
        "shake" => Some(acorde_core::Articulation::Shake),
        "breath" | "breathmark" | "breath-mark" => Some(acorde_core::Articulation::BreathMark),
        "caesura" => Some(acorde_core::Articulation::Caesura),
        "upbow" => Some(acorde_core::Articulation::UpBow),
        "downbow" => Some(acorde_core::Articulation::DownBow),
        "open" => Some(acorde_core::Articulation::OpenString),
        "plus" | "+" => Some(acorde_core::Articulation::Stopped),
        "snap" => Some(acorde_core::Articulation::SnapPizzicato),
        _ => None,
    }
}

fn abc_articulation_decoration(articulation: &acorde_core::Articulation) -> Option<&'static str> {
    match articulation {
        acorde_core::Articulation::Staccato => Some("staccato"),
        acorde_core::Articulation::Staccatissimo => Some("staccatissimo"),
        acorde_core::Articulation::Accent => Some("accent"),
        acorde_core::Articulation::Tenuto => Some("tenuto"),
        acorde_core::Articulation::Marcato => Some("marcato"),
        acorde_core::Articulation::Fermata => Some("fermata"),
        acorde_core::Articulation::Trill => Some("trill"),
        acorde_core::Articulation::Mordent => Some("mordent"),
        acorde_core::Articulation::InvertedMordent => Some("invertedmordent"),
        acorde_core::Articulation::Turn => Some("turn"),
        acorde_core::Articulation::InvertedTurn => Some("invertedturn"),
        acorde_core::Articulation::Shake => Some("shake"),
        acorde_core::Articulation::BreathMark => Some("breath"),
        acorde_core::Articulation::Caesura => Some("caesura"),
        acorde_core::Articulation::UpBow => Some("upbow"),
        acorde_core::Articulation::DownBow => Some("downbow"),
        acorde_core::Articulation::OpenString => Some("open"),
        acorde_core::Articulation::Stopped => Some("+"),
        acorde_core::Articulation::SnapPizzicato => Some("snap"),
        // ABC 2.1 has no harmonic decoration.
        acorde_core::Articulation::Harmonic
        | acorde_core::Articulation::Tremolo(_)
        | acorde_core::Articulation::Tap
        | acorde_core::Articulation::LeftHandTap
        | acorde_core::Articulation::Vibrato
        | acorde_core::Articulation::Scoop
        | acorde_core::Articulation::Plop
        | acorde_core::Articulation::Doit
        | acorde_core::Articulation::Falloff => None,
        _ => None,
    }
}

/// Parse an ABC tuplet marker `(p[:q[:r]]`.
fn parse_abc_tuplet(chars: &[char], index: usize) -> Option<(TupletInfo, usize, usize)> {
    if chars.get(index) != Some(&'(') {
        return None;
    }
    let mut cursor = index + 1;
    let start = cursor;
    while chars.get(cursor).is_some_and(char::is_ascii_digit) {
        cursor += 1;
    }
    if start == cursor {
        return None;
    }
    let actual = chars[start..cursor]
        .iter()
        .collect::<String>()
        .parse::<u8>()
        .ok()
        .filter(|value| *value >= 2)?;
    let mut normal = match actual {
        2 => 3,
        3 => 2,
        4 => 3,
        _ => actual.saturating_sub(1),
    };
    if chars.get(cursor) == Some(&':') {
        cursor += 1;
        let start_normal = cursor;
        while chars.get(cursor).is_some_and(char::is_ascii_digit) {
            cursor += 1;
        }
        normal = chars[start_normal..cursor]
            .iter()
            .collect::<String>()
            .parse::<u8>()
            .ok()
            .filter(|value| *value > 0)?;
    }
    let mut count = usize::from(actual);
    if chars.get(cursor) == Some(&':') {
        cursor += 1;
        let start_count = cursor;
        while chars.get(cursor).is_some_and(char::is_ascii_digit) {
            cursor += 1;
        }
        count = chars[start_count..cursor]
            .iter()
            .collect::<String>()
            .parse::<usize>()
            .ok()
            .filter(|value| *value > 0)?;
    }
    Some((
        TupletInfo {
            actual_notes: actual,
            normal_notes: normal,
        },
        count,
        cursor,
    ))
}

type PendingAbcTuplet = Option<(TupletInfo, usize, usize)>;

fn apply_abc_tuplet(note: &mut Note, pending: &mut PendingAbcTuplet) {
    let Some((tuplet, remaining, written_count)) = pending.as_mut() else {
        return;
    };
    note.tuplet = Some(tuplet.clone());
    note.tuplet_boundary = match (*remaining == *written_count, *remaining == 1) {
        (true, true) => Some(TupletBoundary::StartStop),
        (true, false) => Some(TupletBoundary::Start),
        (false, true) => Some(TupletBoundary::Stop),
        (false, false) => None,
    };
    if *remaining <= 1 {
        *pending = None;
    } else {
        *remaining -= 1;
    }
}

// ── helpers ───────────────────────────────────────────────────────────────────

fn abc_note_char(c: char) -> (Step, i8) {
    let octave = if c.is_uppercase() { 4 } else { 5 };
    let step = match c.to_ascii_uppercase() {
        'C' => Step::C,
        'D' => Step::D,
        'E' => Step::E,
        'F' => Step::F,
        'G' => Step::G,
        'A' => Step::A,
        'B' => Step::B,
        _ => Step::C,
    };
    (step, octave)
}

fn abc_key_alter(key: &KeySignature, step: &Step) -> i8 {
    const SHARPS: [char; 7] = ['F', 'C', 'G', 'D', 'A', 'E', 'B'];
    const FLATS: [char; 7] = ['B', 'E', 'A', 'D', 'G', 'C', 'F'];
    let name = step.to_char();
    if key.fifths > 0 && SHARPS[..key.fifths.min(7) as usize].contains(&name) {
        1
    } else if key.fifths < 0 && FLATS[..key.fifths.unsigned_abs().min(7) as usize].contains(&name) {
        -1
    } else {
        0
    }
}

fn resolve_abc_pitch(
    parsed: &AbcParsedPitch,
    key: &KeySignature,
    accidentals: &mut AbcAccidentalScope,
) -> Pitch {
    let accidental = if let Some(alter) = parsed.alter {
        let accidental = AbcAccidental {
            alter,
            microtone_cents: parsed.microtone_cents.unwrap_or(0),
        };
        accidentals.set(&parsed.step, parsed.octave, accidental);
        accidental
    } else {
        accidentals
            .get(&parsed.step, parsed.octave)
            .unwrap_or(AbcAccidental {
                alter: abc_key_alter(key, &parsed.step),
                microtone_cents: 0,
            })
    };
    Pitch::with_microtone(
        parsed.step.clone(),
        parsed.octave,
        accidental.alter,
        accidental.microtone_cents,
    )
}

/// Parses an `M:` value. Unparsable parts fall back to 4; a zero numerator or
/// denominator is rejected, since it has no finite measure length.
fn parse_meter(m: &str) -> Result<(u8, u8), Error> {
    let (num, den) = match m.trim() {
        "C" => (4, 4),
        "C|" | "c|" => (2, 2),
        _ => {
            let mut parts = m.splitn(2, '/');
            let num = parts
                .next()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(4);
            let den = parts
                .next()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(4);
            (num, den)
        }
    };
    if num == 0 || den == 0 {
        return Err(Error::Abc(format!("invalid ABC meter: {}", m.trim())));
    }
    Ok((num, den))
}

/// Parses the denominator of an `L:` value. Unparsable text keeps `fallback`;
/// zero is rejected.
fn parse_unit_denominator(text: &str, fallback: u32) -> Result<u32, Error> {
    match text.trim().parse::<u32>() {
        Ok(0) => Err(Error::Abc(format!(
            "invalid ABC unit note length denominator: {}",
            text.trim()
        ))),
        Ok(den) => Ok(den),
        Err(_) => Ok(fallback),
    }
}

/// The modes of an ABC `K:` field (ABC 2.1 §3.1.14): the first three letters that identify the
/// mode, the name kept in [`KeySignature::mode`] (MusicXML's `<mode>` values), and the number of
/// fifths between the mode's signature and the tonic's major key.
const ABC_MODES: [(&str, &str, i8); 9] = [
    ("Maj", "major", 0),
    ("Ion", "ionian", 0),
    ("Min", "minor", -3),
    ("Aeo", "aeolian", -3),
    ("Mix", "mixolydian", -1),
    ("Dor", "dorian", -2),
    ("Phr", "phrygian", -4),
    ("Lyd", "lydian", 1),
    ("Loc", "locrian", -5),
];

/// Read an ABC key (ABC 2.1 §3.1.14): a tonic `A`-`G` with an optional `#` or `b`, then an
/// optional mode, of which only the first three letters count, in any case and with or without a
/// space (`E dor`, `Edorian`, `F#MIX`); `m` stands for minor. The signature is the tonic's major
/// key moved by the mode's offset. What follows the mode, such as modifying accidentals
/// (`K:D Phr ^f`), is not read. An unknown tonic or mode, or a signature of more than seven
/// accidentals, gives no accidentals.
fn parse_key(k: &str) -> (i8, String) {
    let k = k.trim();
    let mut chars = k.chars();
    // The tonic's major key in fifths: F C G D A E B are -1 to 5; a sharp adds 7, a flat takes 7.
    let letter_fifths: Option<i8> = match chars.next() {
        Some('F') => Some(-1),
        Some('C') => Some(0),
        Some('G') => Some(1),
        Some('D') => Some(2),
        Some('A') => Some(3),
        Some('E') => Some(4),
        Some('B') => Some(5),
        _ => None,
    };
    let rest = chars.as_str();
    let (accidental, rest) = if let Some(rest) = rest.strip_prefix('#') {
        (7, rest)
    } else if let Some(rest) = rest.strip_prefix('b') {
        (-7, rest)
    } else {
        (0, rest)
    };
    let word = rest
        .trim_start()
        .split(|c: char| !c.is_ascii_alphabetic())
        .next()
        .unwrap_or_default();
    let mode = if word.is_empty() {
        Some(("major", 0))
    } else if word.eq_ignore_ascii_case("m") {
        Some(("minor", -3))
    } else if word.len() >= 3 {
        ABC_MODES
            .iter()
            .find(|(prefix, _, _)| word[..3].eq_ignore_ascii_case(prefix))
            .map(|&(_, name, offset)| (name, offset))
    } else {
        None
    };
    let Some((mode, offset)) = mode else {
        return (0, "major".to_string());
    };
    let fifths = letter_fifths
        .map(|fifths| fifths + accidental + offset)
        .filter(|fifths| (-7..=7).contains(fifths))
        .unwrap_or(0);
    (fifths, mode.to_string())
}

/// The note value and dot count of an ABC length `num/den` of the unit note `1/unit_den`:
/// the exact one (with up to three dots), or else the longest that fits.
fn abc_note_value(unit_den: u32, num: u32, den: u32) -> (Duration, u8) {
    // Length in whole notes is num / (den * unit_den); compare cross-multiplied.
    let (length_num, length_den) = (u64::from(num), u64::from(den) * u64::from(unit_den.max(1)));
    let mut best: Option<(Duration, u8, u64, u64)> = None;
    for value in [
        Duration::Longa,
        Duration::Breve,
        Duration::Whole,
        Duration::Half,
        Duration::Quarter,
        Duration::Eighth,
        Duration::Sixteenth,
        Duration::ThirtySecond,
        Duration::SixtyFourth,
        Duration::HundredTwentyEighth,
    ] {
        for dots in 0u8..=3 {
            let (value_num, value_den) = value.as_fraction();
            // value * (2^(dots+1) - 1) / 2^dots
            let candidate_num = u64::from(value_num) * ((2u64 << dots) - 1);
            let candidate_den = u64::from(value_den) << dots;
            let order = (candidate_num * length_den).cmp(&(length_num * candidate_den));
            if order.is_eq() {
                return (value, dots);
            }
            let fits_longer = order.is_lt()
                && best.as_ref().is_none_or(|(_, _, best_num, best_den)| {
                    candidate_num * best_den > *best_num * candidate_den
                });
            if fits_longer {
                best = Some((value.clone(), dots, candidate_num, candidate_den));
            }
        }
    }
    best.map_or((Duration::Quarter, 0), |(value, dots, _, _)| (value, dots))
}

fn unit_to_duration(unit_den: u32, num: u32, den: u32) -> Duration {
    abc_note_value(unit_den, num, den).0
}

fn abc_dot_count(unit_den: u32, num: u32, den: u32) -> u8 {
    abc_note_value(unit_den, num, den).1
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

fn parse_duration_suffix(chars: &[char], mut i: usize) -> (u32, u32, usize) {
    let mut num = 1u32;
    let mut den = 1u32;
    if i < chars.len() && chars[i].is_ascii_digit() {
        let mut s = String::new();
        while i < chars.len() && chars[i].is_ascii_digit() {
            s.push(chars[i]);
            i += 1;
        }
        num = s.parse().unwrap_or(1);
    }
    if i < chars.len() && chars[i] == '/' {
        i += 1;
        if i < chars.len() && chars[i].is_ascii_digit() {
            let mut s = String::new();
            while i < chars.len() && chars[i].is_ascii_digit() {
                s.push(chars[i]);
                i += 1;
            }
            den = s.parse().unwrap_or(2);
        } else {
            den = 2;
        }
    }
    (num, den, i)
}

fn finish_abc_measure(measure: &mut Measure, beats: f64) {
    let used: f64 = measure.voices[0].iter().map(Note::beats).sum();
    // A written short bar, including a pickup or closing cadence, has no
    // implicit rests. Keep the older padding behavior for an empty bar.
    if used > 1e-9 && used < beats - 1e-9 {
        measure.actual_length = acorde_core::MeasureLength::from_beats(used);
    }
    if measure.actual_length.is_none() {
        pad_voice(&mut measure.voices[0], beats);
    }
}

fn pad_voice(voice: &mut Vec<Note>, max_beats: f64) {
    let mut used: f64 = voice.iter().map(|n| n.beats()).sum();
    // Never overfill: a remainder shorter than a sixty-fourth stays open.
    while max_beats - used >= Duration::SixtyFourth.beats(0) - 1e-9 {
        let remaining = max_beats - used;
        let rest = Note::rest(Duration::whole_filling_beats(remaining));
        used += rest.beats();
        voice.push(rest);
    }
}

/// Apply a body `M:`/`K:` field (or inline `[M:]`/`[K:]`) to the current voice's bar: the one
/// being written, which a preceding barline has already opened.
fn apply_abc_body_change(
    score: &mut Score,
    part_index: usize,
    time: Option<TimeSignature>,
    key: Option<KeySignature>,
) {
    let Some(measure) = score
        .parts
        .get_mut(part_index)
        .and_then(|part| part.staves.first_mut())
        .and_then(|staff| staff.measures.last_mut())
    else {
        return;
    };
    if let Some(time) = time {
        measure.time_sig = Some(time);
    }
    if let Some(key) = key {
        measure.key_sig = Some(key);
    }
}

/// A `Q:` tempo in quarter-note beats per minute: `1/4=120`, `3/8=60` (converted), or `120`.
fn parse_abc_tempo(value: &str) -> Option<u16> {
    // Quoted text such as `"Allegro" 1/4=120` is not part of the tempo.
    let value: String = value.split('"').step_by(2).collect::<Vec<_>>().join(" ");
    let (beat, bpm) = match value.split_once('=') {
        Some((beat, bpm)) => (Some(beat.trim()), bpm.trim()),
        None => (None, value.trim()),
    };
    let bpm: f64 = bpm.split_whitespace().next()?.parse().ok()?;
    let quarters = match beat {
        Some(beat) => {
            let (num, den) = beat.split_once('/')?;
            let num: f64 = num.trim().parse().ok()?;
            let den: f64 = den.trim().parse().ok()?;
            (den > 0.0).then_some(num * 4.0 / den)?
        }
        None => 1.0,
    };
    let quarter_bpm = (bpm * quarters).round();
    (quarter_bpm >= 1.0).then(|| quarter_bpm.clamp(1.0, 999.0) as u16)
}

/// Split a `K:`/`V:` value into the part before its properties and a `clef=` (or bare clef
/// word) it names.
fn split_abc_clef(value: &str) -> Result<(String, Option<Clef>), Error> {
    let mut rest = Vec::new();
    let mut clef = None;
    let mut middle = None;
    let mut has_explicit_clef = false;
    for token in value.split_whitespace() {
        let explicit = token.strip_prefix("clef=");
        if let Some(value) = token.strip_prefix("middle=") {
            middle = Some(value);
            continue;
        }
        let parsed = match explicit.unwrap_or(token).to_ascii_lowercase().as_str() {
            "treble" => Some(Clef::Treble),
            "bass" => Some(Clef::Bass),
            "alto" => Some(Clef::Alto),
            "tenor" => Some(Clef::Tenor),
            "soprano" => Some(Clef::Soprano),
            "mezzosoprano" => Some(Clef::MezzoSoprano),
            "baritone" => Some(Clef::Baritone),
            "g" | "g2" if explicit.is_some() => Some(Clef::Treble),
            "f" | "f4" if explicit.is_some() => Some(Clef::Bass),
            "c3" if explicit.is_some() => Some(Clef::Alto),
            "c4" if explicit.is_some() => Some(Clef::Tenor),
            _ => None,
        };
        if parsed.is_some() {
            has_explicit_clef |= explicit.is_some();
            clef = parsed;
        } else if !token.contains('=') {
            rest.push(token);
        }
    }
    if let Some(value) = middle {
        if !has_explicit_clef {
            return Err(Error::Abc(format!(
                "ABC middle={value} requires an explicit clef= in the same field"
            )));
        }
        let base =
            clef.ok_or_else(|| Error::Abc(format!("unsupported ABC clef for middle={value}")))?;
        let middle = parse_abc_middle_pitch(value)?;
        let placed = Clef::with_abc_middle(base, middle)
            .ok_or_else(|| Error::Abc(format!("unsupported ABC clef placement middle={value}")))?;
        clef = Some(placed);
    }
    Ok((rest.join(" "), clef))
}

/// Parse ABC's `middle=` pitch without changing the score's written or sounding pitches.
/// Accidentals are deliberately rejected: a clef's line mapping is diatonic, and accidental
/// spellings would describe the same line ambiguously.
fn parse_abc_middle_pitch(value: &str) -> Result<Pitch, Error> {
    let mut chars = value.chars();
    let note = chars
        .next()
        .filter(|ch| "ABCDEFGabcdefg".contains(*ch))
        .ok_or_else(|| Error::Abc(format!("invalid ABC middle={value}")))?;
    let (step, mut octave) = abc_note_char(note);
    for modifier in chars {
        match modifier {
            ',' => octave -= 1,
            '\'' => octave += 1,
            _ => return Err(Error::Abc(format!("invalid ABC middle={value}"))),
        }
    }
    Ok(Pitch::new(step, octave))
}

/// A `key="value"` (or `key=value`) property of a `V:` field.
fn abc_voice_property(value: &str, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        // Match whole property names only: `name=` must not match inside `subname=`.
        let pattern = format!("{key}=");
        let start = value
            .match_indices(&pattern)
            .find(|(at, _)| {
                value[..*at]
                    .chars()
                    .next_back()
                    .is_none_or(char::is_whitespace)
            })?
            .0
            + pattern.len();
        let tail = &value[start..];
        let text = if let Some(quoted) = tail.strip_prefix('"') {
            quoted.split('"').next()?
        } else {
            tail.split_whitespace().next()?
        };
        (!text.is_empty()).then(|| text.to_string())
    })
}

#[cfg(test)]
mod tests;
