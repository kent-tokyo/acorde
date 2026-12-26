//! Humdrum `**kern` import (a documented common subset) and export (see [`serialize_kern`]).
//!
//! Supported:
//!   - Records: exclusive interpretations, tandem interpretations, barlines, data, comments
//!     (`!`/`!!`, ignored), reference records `!!!OTL` (title), `!!!COM` (composer) and
//!     `!!!LYR` (lyricist).
//!   - Spines: each top-level `**kern` spine becomes one part with one staff; Humdrum lists
//!     the lowest staff first, so parts are reversed. `*^` / `*v` split and join a spine into
//!     voices 2–4 of the same staff, `*x` exchanges spines, `*-` terminates one.
//!   - Interpretations: `*clef…` (G2, Gv2, G^2, F4, Fv4, C1–C5, X), `*k[…]`, key designation
//!     (`*G:`, `*e:`), `*M3/4`, `*met(c)` / `*met(c|)`, `*MM120`, `*I"name`, `*I'abbr`.
//!   - Tokens: reciprocal durations (including tuplets such as 3/6/12/5/20 and `0`/`00` for
//!     breve/longa), dots, pitch letters with octave repetition, `#` `-` `n`, rests `r`,
//!     chords (space-separated), ties `[` `_` `]`, slurs `(` `)`, beams `L` `J`, grace notes
//!     `q` (acciaccatura) / `Q` (appoggiatura), staccato `'`, accent `^`, tenuto `~`,
//!     fermata `;`, trill `T` `t`.
//!   - Barlines: `=`, `==` (final), `=||` (double), `=-` (invisible), `:|` / `|:` repeats.
//!
//! Everything else (other spine types, `*+`, rational `%` durations, unknown signifiers and
//! interpretations, other reference records, mid-bar clef/key/meter changes) is reported as an
//! import diagnostic with a `/line/N/spine/M` location.
//! Extra trailing empty tab fields, missing trailing null interpretations, and
//! missing trailing identical barline fields are recovered with line diagnostics.
//! A missing reciprocal duration may be inferred when at least two other
//! active music spines on that line show the same plain duration. Missing data
//! fields and ambiguous spine operations remain errors.
//!
//! Reference: <https://www.humdrum.org/rep/kern/>

pub(crate) mod export;
pub use export::serialize_kern;

use crate::{
    Diagnostic, Error, ImportReport, MAX_INPUT_BYTES, REPORT_SCHEMA_VERSION, blank_measure,
    finish_text_measure, pad_voice_to, push_text_diagnostic, voice_beats,
};
use acorde_core::{
    Articulation, Barline, BeamState, Clef, Duration, KeySignature, Measure, Note, Part, Pitch,
    Score, Staff, Step, TimeSignature, TimeSymbol, TupletInfo,
};

const MAX_NOTES: usize = 100_000;
const MAX_SPINES: usize = 256;

/// One active spine: the part it feeds (`None` for a non-`**kern` spine) and its voice.
#[derive(Clone, Copy)]
struct Spine {
    part: Option<usize>,
    voice: usize,
}

struct KernPart {
    name: Option<String>,
    short_name: Option<String>,
    measures: Vec<Measure>,
    current: Measure,
    meter: TimeSignature,
    mode: String,
    beam_open: [bool; 4],
}

impl KernPart {
    fn new() -> Self {
        Self {
            name: None,
            short_name: None,
            measures: Vec::new(),
            current: blank_measure(),
            meter: TimeSignature::default(),
            mode: "major".to_string(),
            beam_open: [false; 4],
        }
    }

    fn has_content(&self) -> bool {
        self.current.voices.iter().any(|voice| !voice.is_empty())
    }
}

/// Parse a Humdrum `**kern` document into a Score, discarding diagnostics.
pub fn parse_kern(text: &str) -> Result<Score, Error> {
    parse_kern_with_report(text).map(|report| report.score)
}

fn malformed(message: String) -> Error {
    Error::Xml(format!("Humdrum: {message}"))
}

/// Parse a Humdrum `**kern` document, reporting every record outside the supported subset.
pub fn parse_kern_with_report(text: &str) -> Result<ImportReport, Error> {
    if text.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge(text.len()));
    }
    let mut diagnostics = Vec::new();
    let mut spines: Vec<Spine> = Vec::new();
    let mut started = false;
    let mut parts: Vec<KernPart> = Vec::new();
    let mut score = Score::default();
    score.parts.clear();
    let mut tempo: Option<u16> = None;
    let mut note_count = 0usize;

    for (index, raw_line) in text.lines().enumerate() {
        let line_number = index + 1;
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if let Some(reference) = line.strip_prefix("!!!") {
            let (key, value) = reference.split_once(':').unwrap_or((reference, ""));
            let value = value.trim().to_string();
            match key.trim() {
                "OTL" => score.metadata.title = value,
                "COM" => score.metadata.composer = value,
                "LYR" => score.metadata.lyricist = value,
                other => push_text_diagnostic(
                    &mut diagnostics,
                    "humdrum.unsupported-reference",
                    "Humdrum reference record is not represented in the score model",
                    format!("/line/{line_number}/reference/{other}"),
                    &value,
                ),
            }
            continue;
        }
        if line.starts_with('!') {
            continue;
        }
        let mut tokens: Vec<&str> = line.split('\t').collect();
        if !started {
            if !tokens.iter().all(|token| token.starts_with("**")) {
                return Err(malformed(format!(
                    "line {line_number}: expected exclusive interpretations (**kern)"
                )));
            }
            if tokens.len() > MAX_SPINES {
                return Err(malformed(format!("more than {MAX_SPINES} spines")));
            }
            for (column, token) in tokens.iter().enumerate() {
                if *token == "**kern" {
                    parts.push(KernPart::new());
                    spines.push(Spine {
                        part: Some(parts.len() - 1),
                        voice: 0,
                    });
                } else {
                    push_text_diagnostic(
                        &mut diagnostics,
                        "humdrum.unsupported-spine",
                        "only **kern spines are imported",
                        format!("/line/{line_number}/spine/{}", column + 1),
                        token,
                    );
                    spines.push(Spine {
                        part: None,
                        voice: 0,
                    });
                }
            }
            if parts.is_empty() {
                return Err(Error::Empty);
            }
            started = true;
            continue;
        }
        if spines.is_empty() {
            push_text_diagnostic(
                &mut diagnostics,
                "humdrum.unsupported-segment",
                "records after every spine terminated are not imported",
                format!("/line/{line_number}"),
                line,
            );
            break;
        }
        let original_count = tokens.len();
        if tokens.len() > spines.len()
            && tokens[spines.len()..].iter().all(|token| token.is_empty())
        {
            tokens.truncate(spines.len());
            push_text_diagnostic(
                &mut diagnostics,
                "humdrum.trailing-empty-field",
                "trailing empty tab fields were ignored",
                format!("/line/{line_number}"),
                line,
            );
        } else if tokens.len() < spines.len()
            && line.starts_with('*')
            && tokens.iter().all(|token| {
                token.starts_with('*') && !matches!(*token, "*^" | "*v" | "*x" | "*+" | "*-")
            })
        {
            tokens.resize(spines.len(), "*");
            push_text_diagnostic(
                &mut diagnostics,
                "humdrum.missing-null-interpretation",
                "missing trailing interpretation fields were treated as null interpretations",
                format!("/line/{line_number}"),
                line,
            );
        } else if tokens.len() < spines.len()
            && tokens.len() >= 2
            && line.starts_with('=')
            && tokens.iter().all(|token| *token == tokens[0])
        {
            tokens.resize(spines.len(), tokens[0]);
            push_text_diagnostic(
                &mut diagnostics,
                "humdrum.missing-barline-field",
                "missing trailing barline fields were copied from identical barlines",
                format!("/line/{line_number}"),
                line,
            );
        }
        if tokens.len() != spines.len() {
            return Err(malformed(format!(
                "line {line_number} has {} tokens for {} active spines",
                original_count,
                spines.len()
            )));
        }
        let location = |column: usize| format!("/line/{line_number}/spine/{}", column + 1);

        if line.starts_with('*') {
            if !tokens.iter().all(|token| token.starts_with('*')) {
                return Err(malformed(format!(
                    "line {line_number} mixes interpretations with other tokens"
                )));
            }
            let mut next: Vec<Spine> = Vec::with_capacity(spines.len() + 1);
            // (index in `next`, parent voice) of sub-spines that still need a voice.
            let mut splits: Vec<(usize, usize)> = Vec::new();
            let mut column = 0;
            while column < tokens.len() {
                let token = tokens[column];
                let spine = spines[column];
                match token {
                    "*^" => {
                        next.push(spine);
                        if spine.part.is_some() {
                            splits.push((next.len(), spine.voice));
                        }
                        next.push(Spine {
                            part: spine.part,
                            voice: usize::MAX,
                        });
                    }
                    "*v" => {
                        next.push(spine);
                        while tokens.get(column + 1) == Some(&"*v") {
                            column += 1;
                        }
                    }
                    "*-" => {}
                    "*x" if tokens.get(column + 1) == Some(&"*x") => {
                        next.push(spines[column + 1]);
                        next.push(spine);
                        column += 1;
                    }
                    "*+" => {
                        push_text_diagnostic(
                            &mut diagnostics,
                            "humdrum.unsupported-spine-add",
                            "a spine added with *+ is not imported",
                            location(column),
                            token,
                        );
                        next.push(spine);
                        next.push(Spine {
                            part: None,
                            voice: 0,
                        });
                    }
                    _ => {
                        if let Some(part_index) = spine.part
                            && let Some(part) = parts.get_mut(part_index)
                        {
                            apply_interpretation(
                                part,
                                token,
                                &mut tempo,
                                &mut diagnostics,
                                location(column),
                            );
                        }
                        next.push(spine);
                    }
                }
                column += 1;
            }
            for (slot, parent_voice) in splits {
                let Some(part_index) = next[slot].part else {
                    continue;
                };
                let free = (0..4).find(|voice| {
                    !next
                        .iter()
                        .any(|other| other.part == Some(part_index) && other.voice == *voice)
                });
                let Some(voice) = free else {
                    return Err(malformed(format!(
                        "line {line_number}: a part has more than 4 sub-spines"
                    )));
                };
                next[slot].voice = voice;
                if let Some(part) = parts.get_mut(part_index) {
                    let elapsed = voice_beats(&part.current.voices[parent_voice]);
                    pad_voice_to(&mut part.current.voices[voice], elapsed, true);
                }
            }
            if next.len() > MAX_SPINES {
                return Err(malformed(format!("more than {MAX_SPINES} spines")));
            }
            spines = next;
            continue;
        }

        if line.starts_with('=') {
            let token = spines
                .iter()
                .zip(&tokens)
                .find(|(spine, _)| spine.part.is_some())
                .map_or(tokens[0], |(_, token)| *token);
            let (right, left) = kern_barline(token);
            if parts.iter().any(KernPart::has_content) {
                close_measures(&mut parts, right, left);
            } else if left != Barline::Normal {
                for part in &mut parts {
                    part.current.barline_left = left.clone();
                }
            }
            continue;
        }

        for (column, token) in tokens.iter().enumerate() {
            let spine = spines[column];
            let Some(part_index) = spine.part else {
                continue;
            };
            if *token == "." {
                continue;
            }
            let Some(part) = parts.get_mut(part_index) else {
                continue;
            };
            let voice = spine.voice.min(3);
            let inferred_duration = if plain_pitch_without_duration(token) {
                uniform_peer_reciprocal(&tokens, &spines, column)
            } else {
                None
            };
            let Some(mut note) = parse_kern_token(
                token,
                inferred_duration.as_deref(),
                &mut diagnostics,
                location(column),
            ) else {
                continue;
            };
            note_count += 1;
            if note_count > MAX_NOTES {
                return Err(malformed(format!("input exceeds {MAX_NOTES} notes")));
            }
            apply_beam(&mut note, token, &mut part.beam_open[voice]);
            part.current.voices[voice].push(note);
        }
    }

    if !started {
        return Err(Error::Empty);
    }
    if parts.iter().any(KernPart::has_content) {
        close_measures(&mut parts, Barline::Normal, Barline::Normal);
    }
    if note_count == 0 {
        return Err(Error::Empty);
    }

    for (index, kern_part) in parts.into_iter().enumerate().rev() {
        let fallback = format!("Spine {}", index + 1);
        let name = kern_part.name.unwrap_or(fallback);
        let short = kern_part.short_name.unwrap_or_default();
        let mut part = Part::new(&name, &short);
        let clef = kern_part
            .measures
            .first()
            .and_then(|measure| measure.clef.clone())
            .unwrap_or(Clef::Treble);
        let mut staff = Staff::new(clef);
        staff.measures = kern_part.measures;
        part.staves.push(staff);
        score.parts.push(part);
    }
    if let Some(first) = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .and_then(|staff| staff.measures.first())
    {
        if let Some(time) = &first.time_sig {
            score.settings.time_signature = time.clone();
        }
        if let Some(key) = &first.key_sig {
            score.settings.key_signature = key.clone();
        }
    }
    if let Some(bpm) = tempo {
        score.settings.tempo_bpm = bpm;
    }
    Ok(ImportReport {
        schema_version: REPORT_SCHEMA_VERSION,
        format: "humdrum".to_string(),
        score,
        diagnostics,
    })
}

/// Close every part's bar in lockstep, so all parts keep the same bar count.
fn close_measures(parts: &mut [KernPart], right: Barline, left: Barline) {
    let length = parts
        .iter()
        .flat_map(|part| part.current.voices.iter().map(|voice| voice_beats(voice)))
        .fold(0.0_f64, f64::max);
    for part in parts {
        let mut measure = std::mem::replace(&mut part.current, blank_measure());
        // A missing trailing event is silence, not an authored rest. Keep the
        // shared bar length without inventing hidden rests in active voices.
        finish_text_measure(&mut measure, length, Some(part.meter.total_beats()), false);
        measure.barline_right = right.clone();
        measure.number = u32::try_from(part.measures.len() + 1).unwrap_or(u32::MAX);
        if part.measures.is_empty() {
            measure.time_sig.get_or_insert_with(|| part.meter.clone());
            measure.key_sig.get_or_insert_with(KeySignature::default);
        }
        part.measures.push(measure);
        part.current.barline_left = left.clone();
    }
}

/// Right barline of the closing bar and left barline of the next one.
fn kern_barline(token: &str) -> (Barline, Barline) {
    let body = token.trim_start_matches('=');
    let repeat_end = body.contains(":|") || body.contains(":!");
    let repeat_start = body.contains("|:") || body.contains("!:");
    let right = if repeat_end {
        Barline::RepeatEnd
    } else if token.starts_with("==") {
        Barline::Final
    } else if body.contains("||") {
        Barline::Double
    } else if body.contains('-') {
        Barline::Invisible
    } else {
        Barline::Normal
    };
    let left = if repeat_start {
        Barline::RepeatStart
    } else {
        Barline::Normal
    };
    (right, left)
}

fn apply_interpretation(
    part: &mut KernPart,
    token: &str,
    tempo: &mut Option<u16>,
    diagnostics: &mut Vec<Diagnostic>,
    location: String,
) {
    let body = &token[1..];
    if body.is_empty() {
        return;
    }
    let is_attribute = body.starts_with("clef")
        || body.starts_with("k[")
        || (body.starts_with('M') && body[1..].starts_with(|c: char| c.is_ascii_digit()))
        || body.starts_with("met(");
    if is_attribute && part.has_content() {
        push_text_diagnostic(
            diagnostics,
            "humdrum.unsupported-mid-measure-change",
            "clef, key and meter changes inside a bar are not imported",
            location,
            token,
        );
        return;
    }
    let unsupported = |diagnostics: &mut Vec<Diagnostic>, reason: &str| {
        push_text_diagnostic(
            diagnostics,
            "humdrum.unsupported-interpretation",
            reason,
            location.clone(),
            token,
        );
    };
    if let Some(clef) = body.strip_prefix("clef") {
        let clef = match clef {
            "G2" => Clef::Treble,
            "Gv2" => Clef::Treble8vb,
            "G^2" => Clef::Treble8va,
            "F4" => Clef::Bass,
            "Fv4" => Clef::Bass8vb,
            "C1" => Clef::Soprano,
            "C2" => Clef::MezzoSoprano,
            "C3" => Clef::Alto,
            "C4" => Clef::Tenor,
            "C5" => Clef::Baritone,
            "X" => Clef::Percussion,
            _ => return unsupported(diagnostics, "clef is outside the supported subset"),
        };
        part.current.clef = Some(clef);
    } else if let Some(signature) = body.strip_prefix("k[") {
        let Some(signature) = signature.strip_suffix(']') else {
            return unsupported(diagnostics, "malformed key signature");
        };
        let sharps = signature.matches('#').count();
        let flats = signature.matches('-').count();
        if signature.len() != 2 * (sharps + flats)
            || (sharps > 0 && flats > 0)
            || sharps + flats > 7
        {
            return unsupported(diagnostics, "non-standard key signature");
        }
        let fifths = i8::try_from(sharps).unwrap_or(0) - i8::try_from(flats).unwrap_or(0);
        part.current.key_sig = Some(KeySignature {
            fifths,
            mode: part.mode.clone(),
        });
    } else if let Some(meter) = body.strip_prefix('M')
        && meter.starts_with(|c: char| c.is_ascii_digit())
    {
        let parsed = meter.split_once('/').and_then(|(numerator, denominator)| {
            Some(TimeSignature {
                numerator: numerator.parse().ok().filter(|value| *value > 0)?,
                denominator: denominator
                    .parse()
                    .ok()
                    .filter(|value: &u8| value.is_power_of_two())?,
            })
        });
        let Some(time) = parsed else {
            return unsupported(diagnostics, "meter is outside the supported subset");
        };
        part.meter = time.clone();
        part.current.time_sig = Some(time);
    } else if let Some(symbol) = body.strip_prefix("met(") {
        part.current.time_symbol = Some(match symbol {
            "c)" => TimeSymbol::Common,
            "c|)" => TimeSymbol::Cut,
            _ => return unsupported(diagnostics, "mensuration sign is outside the subset"),
        });
    } else if let Some(bpm) = body.strip_prefix("MM") {
        let Some(bpm) = bpm
            .parse::<f64>()
            .ok()
            .filter(|bpm| bpm.is_finite() && *bpm >= 1.0 && *bpm <= f64::from(u16::MAX))
        else {
            return unsupported(diagnostics, "tempo is outside the supported subset");
        };
        let bpm = bpm.round() as u16;
        part.current.tempo = Some(bpm);
        tempo.get_or_insert(bpm);
    } else if let Some(name) = body.strip_prefix("I\"") {
        part.name = Some(name.to_string());
    } else if let Some(name) = body.strip_prefix("I'") {
        part.short_name = Some(name.to_string());
    } else if let Some(tonic) = body.strip_suffix(':')
        && tonic.starts_with(|c: char| matches!(c.to_ascii_lowercase(), 'a'..='g'))
        && tonic.len() <= 3
    {
        let mode = if tonic.starts_with(|c: char| c.is_ascii_uppercase()) {
            "major"
        } else {
            "minor"
        };
        part.mode = mode.to_string();
        if let Some(key) = part.current.key_sig.as_mut() {
            key.mode = mode.to_string();
        }
    } else {
        unsupported(
            diagnostics,
            "interpretation is outside the supported subset",
        );
    }
}

/// Written value and tuplet ratio of a kern reciprocal duration (`4`, `3`, `12`, `0`, `00`).
fn kern_duration(digits: &str) -> Option<(Duration, Option<TupletInfo>)> {
    if digits.bytes().all(|byte| byte == b'0') {
        return match digits.len() {
            1 => Some((Duration::Breve, None)),
            2 => Some((Duration::Longa, None)),
            _ => None,
        };
    }
    if digits.len() > 4 {
        return None;
    }
    let reciprocal: u32 = digits.parse().ok()?;
    let base = 1u32 << (31 - reciprocal.leading_zeros());
    let duration = match base {
        1 => Duration::Whole,
        2 => Duration::Half,
        4 => Duration::Quarter,
        8 => Duration::Eighth,
        16 => Duration::Sixteenth,
        32 => Duration::ThirtySecond,
        64 => Duration::SixtyFourth,
        128 => Duration::HundredTwentyEighth,
        _ => return None,
    };
    if reciprocal == base {
        return Some((duration, None));
    }
    let divisor = gcd(reciprocal, base);
    Some((
        duration,
        Some(TupletInfo {
            actual_notes: u8::try_from(reciprocal / divisor).ok()?,
            normal_notes: u8::try_from(base / divisor).ok()?,
        }),
    ))
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A deliberately narrow repair for a missing duration in one aligned spine.
/// Dotted notes, chords, null tokens and mixed peer durations are ambiguous.
fn plain_pitch_without_duration(token: &str) -> bool {
    let Some(first) = token.chars().next() else {
        return false;
    };
    matches!(first, 'a'..='g' | 'A'..='G')
        && token
            .chars()
            .skip_while(|character| *character == first)
            .all(|character| matches!(character, '#' | '-' | 'n'))
}

fn uniform_peer_reciprocal(tokens: &[&str], spines: &[Spine], column: usize) -> Option<String> {
    let mut reciprocal: Option<&str> = None;
    let mut peer_count = 0;
    for (index, (token, spine)) in tokens.iter().zip(spines).enumerate() {
        if index == column || spine.part.is_none() {
            continue;
        }
        if *token == "." {
            return None;
        }
        if token.bytes().any(|byte| matches!(byte, b' ' | b'.' | b'%')) {
            return None;
        }
        let digit_count = token.bytes().take_while(u8::is_ascii_digit).count();
        if digit_count == 0 || digit_count == token.len() {
            return None;
        }
        let peer_reciprocal = &token[..digit_count];
        kern_duration(peer_reciprocal)?;
        if reciprocal.is_some_and(|previous| previous != peer_reciprocal) {
            return None;
        }
        reciprocal = Some(peer_reciprocal);
        peer_count += 1;
    }
    (peer_count >= 2)
        .then(|| reciprocal.map(str::to_string))
        .flatten()
}

/// Beam state from `L` (open) / `J` (close); notes between them continue the beam.
fn apply_beam(note: &mut Note, token: &str, open: &mut bool) {
    let starts = token.contains('L');
    let ends = token.contains('J');
    note.beam = match (starts, ends, *open) {
        (true, true, _) => BeamState::None,
        (true, false, _) => BeamState::Begin,
        (false, true, true) => BeamState::End,
        (false, false, true) => BeamState::Continue,
        _ => BeamState::None,
    };
    if starts && !ends {
        *open = true;
    } else if ends {
        *open = false;
    }
}

/// One space-separated sub-token of a kern data token.
#[derive(Default)]
struct KernEvent {
    duration: Option<String>,
    dots: u8,
    pitch: Option<Pitch>,
    rest: bool,
}

/// Parse one data token (a note, rest, or space-separated chord) into a Note.
fn parse_kern_token(
    token: &str,
    inferred_duration: Option<&str>,
    diagnostics: &mut Vec<Diagnostic>,
    location: String,
) -> Option<Note> {
    let mut events: Vec<KernEvent> = Vec::new();
    let mut unknown = String::new();
    let mut tie_start = false;
    let mut tie_end = false;
    let mut slur_start = false;
    let mut slur_end = false;
    let mut grace: Option<bool> = None;
    let mut articulations: Vec<Articulation> = Vec::new();
    for sub_token in token.split(' ').filter(|sub| !sub.is_empty()) {
        let chars: Vec<char> = sub_token.chars().collect();
        let mut event = KernEvent::default();
        let mut index = 0;
        while let Some(&character) = chars.get(index) {
            match character {
                '0'..='9' => {
                    let start = index;
                    while chars.get(index).is_some_and(char::is_ascii_digit) {
                        index += 1;
                    }
                    if chars.get(index) == Some(&'%') || event.duration.is_some() {
                        push_text_diagnostic(
                            diagnostics,
                            "humdrum.unsupported-duration",
                            "rational (%) or repeated durations are outside the subset",
                            location,
                            token,
                        );
                        return None;
                    }
                    event.duration = Some(chars[start..index].iter().collect());
                    continue;
                }
                '.' => event.dots = event.dots.saturating_add(1),
                'a'..='g' | 'A'..='G' => {
                    let start = index;
                    while chars.get(index) == Some(&character) {
                        index += 1;
                    }
                    let repeats = i8::try_from(index - start).unwrap_or(i8::MAX);
                    let octave = if character.is_ascii_lowercase() {
                        3_i8.saturating_add(repeats)
                    } else {
                        4_i8.saturating_sub(repeats)
                    };
                    let step = Step::from_char(character)?;
                    if event.pitch.is_some() || !(0..=9).contains(&octave) {
                        unknown.push(character);
                    } else {
                        event.pitch = Some(Pitch::new(step, octave));
                    }
                    continue;
                }
                '#' | '-' | 'n' => {
                    if let Some(pitch) = event.pitch.as_mut() {
                        pitch.alter = match character {
                            '#' => pitch.alter.saturating_add(1),
                            '-' => pitch.alter.saturating_sub(1),
                            _ => 0,
                        };
                    } else {
                        unknown.push(character);
                    }
                }
                'r' => event.rest = true,
                '[' => tie_start = true,
                ']' => tie_end = true,
                '_' => {
                    tie_start = true;
                    tie_end = true;
                }
                '(' => slur_start = true,
                ')' => slur_end = true,
                'L' | 'J' => {}
                'q' => grace = Some(true),
                'Q' => grace = Some(false),
                '\'' => articulations.push(Articulation::Staccato),
                '^' => articulations.push(Articulation::Accent),
                '~' => articulations.push(Articulation::Tenuto),
                ';' => articulations.push(Articulation::Fermata),
                'T' | 't' => articulations.push(Articulation::Trill),
                other => unknown.push(other),
            }
            index += 1;
        }
        events.push(event);
    }
    if !unknown.is_empty() {
        push_text_diagnostic(
            diagnostics,
            "humdrum.unsupported-signifier",
            "kern signifiers outside the supported subset were not imported",
            location.clone(),
            &unknown,
        );
    }
    let first = events.first()?;
    if !first.rest && events.iter().all(|event| event.pitch.is_none()) {
        push_text_diagnostic(
            diagnostics,
            "humdrum.unsupported-token",
            "data token has neither a pitch nor a rest",
            location,
            token,
        );
        return None;
    }
    let value = match first.duration.as_deref() {
        Some(digits) => match kern_duration(digits) {
            Some(value) => value,
            None => {
                push_text_diagnostic(
                    diagnostics,
                    "humdrum.unsupported-duration",
                    "reciprocal duration is outside the supported range",
                    location,
                    token,
                );
                return None;
            }
        },
        None if grace.is_some() => (Duration::Eighth, None),
        None if inferred_duration.is_some() => {
            let digits = inferred_duration?;
            let value = kern_duration(digits)?;
            push_text_diagnostic(
                diagnostics,
                "humdrum.inferred-duration",
                "missing reciprocal duration was inferred from aligned music spines",
                location.clone(),
                token,
            );
            value
        }
        None => {
            push_text_diagnostic(
                diagnostics,
                "humdrum.missing-duration",
                "a non-grace kern token needs a duration",
                location,
                token,
            );
            return None;
        }
    };
    let (duration, tuplet) = value;
    let mut note = if first.rest {
        Note::rest(duration)
    } else {
        let mut pitches = events.iter().filter_map(|event| event.pitch.clone());
        let mut note = Note::new(pitches.next()?, duration);
        note.pitches.extend(pitches);
        note
    };
    note.dot_count = first.dots.min(3);
    note.tuplet = tuplet;
    note.tie_start = tie_start && !note.is_rest;
    note.tie_end = tie_end && !note.is_rest;
    note.slur_start = slur_start;
    note.slur_end = slur_end;
    if let Some(slash) = grace {
        note.is_grace = true;
        note.grace_slash = slash;
    }
    note.articulations = articulations;
    Some(note)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(score: &Score, part: usize, measure: usize, voice: usize) -> &[Note] {
        &score.parts[part].staves[0].measures[measure].voices[voice]
    }

    #[test]
    fn reciprocal_durations_cover_tuplets_and_long_values() {
        let triplet = |actual, normal| {
            Some(TupletInfo {
                actual_notes: actual,
                normal_notes: normal,
            })
        };
        assert_eq!(kern_duration("4"), Some((Duration::Quarter, None)));
        assert_eq!(kern_duration("3"), Some((Duration::Half, triplet(3, 2))));
        assert_eq!(kern_duration("6"), Some((Duration::Quarter, triplet(3, 2))));
        assert_eq!(kern_duration("12"), Some((Duration::Eighth, triplet(3, 2))));
        assert_eq!(kern_duration("5"), Some((Duration::Quarter, triplet(5, 4))));
        assert_eq!(
            kern_duration("20"),
            Some((Duration::Sixteenth, triplet(5, 4)))
        );
        assert_eq!(kern_duration("0"), Some((Duration::Breve, None)));
        assert_eq!(kern_duration("00"), Some((Duration::Longa, None)));
        assert_eq!(kern_duration("256"), None);
    }

    #[test]
    fn tokens_parse_pitch_octave_dots_chords_and_ties() {
        let kern = "**kern\n*M4/4\n4.cc#\n8BB-\n[2C E G\n=\n1C E G]\n*-\n";
        let score = parse_kern(kern).expect("kern parses");
        let bar = notes(&score, 0, 0, 0);
        assert_eq!(bar[0].pitches[0], Pitch::with_microtone(Step::C, 5, 1, 0));
        assert_eq!(bar[0].dot_count, 1);
        assert_eq!(bar[1].pitches[0], Pitch::with_microtone(Step::B, 2, -1, 0));
        assert_eq!(bar[2].pitches.len(), 3);
        assert_eq!(bar[2].pitches[0].octave, 3);
        assert!(bar[2].tie_start);
        assert!(notes(&score, 0, 1, 0)[0].tie_end);
        assert_eq!(score.parts[0].staves[0].measures.len(), 2);
    }

    #[test]
    fn recover_only_unambiguous_missing_and_empty_fields_with_diagnostics() {
        let kern = "**kern\t**kern\t**kern\t**kern\n\
                    *clefF4\t*clefG2\t*clefG2\n\
                    4C\t4e\t4g\t4cc\t\t\n\
                    =1\t=1\t=1\n\
                    4D\t4f\t4a\t4dd\n\
                    ==\t==\t==\t==\n";
        let report = parse_kern_with_report(kern).expect("recoverable record parses");
        assert_eq!(report.score.parts.len(), 4);
        assert!(report.score.parts.iter().all(|part| {
            part.staves[0].measures.len() == 2
                && part.staves[0].measures[0].voices[0].len() == 1
                && part.staves[0].measures[1].voices[0].len() == 1
        }));
        let codes: Vec<_> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        for code in [
            "humdrum.missing-null-interpretation",
            "humdrum.trailing-empty-field",
            "humdrum.missing-barline-field",
        ] {
            assert!(codes.contains(&code), "missing {code} in {codes:?}");
        }
        assert!(
            report
                .diagnostics
                .iter()
                .all(|d| d.source_location.is_some())
        );
    }

    #[test]
    fn infer_missing_reciprocal_only_from_uniform_aligned_spines() {
        let kern = "**kern\t**kern\t**kern\t**kern\n\
                    4C\t4e\t4g\t4cc\n\
                    4D\tf#\t4a\t4dd\n";
        let report = parse_kern_with_report(kern).expect("uniform peers provide a duration");
        let pitched: Vec<_> = report
            .score
            .parts
            .iter()
            .flat_map(|part| &part.staves[0].measures[0].voices[0])
            .filter(|note| !note.is_rest)
            .collect();
        assert_eq!(pitched.len(), 8);
        let inferred = pitched
            .iter()
            .find(|note| note.pitches[0].step == Step::F)
            .expect("F-sharp was retained");
        assert_eq!(inferred.duration, Duration::Quarter);
        assert_eq!(inferred.pitches[0].alter, 1);
        assert!(report.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "humdrum.inferred-duration"
                && diagnostic.source_location.as_deref() == Some("/line/3/spine/2")
                && diagnostic.preserved_value.as_deref() == Some("f#")
        }));

        let mixed = "**kern\t**kern\t**kern\t**kern\n4C\t8e\t4g\t4cc\n\
                     4D\tf#\t4a\t8dd\n";
        let report = parse_kern_with_report(mixed).expect("other notes still parse");
        assert!(report.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "humdrum.missing-duration"
                && diagnostic.source_location.as_deref() == Some("/line/3/spine/2")
        }));
        assert!(
            !report
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "humdrum.inferred-duration")
        );

        let null_peer = "**kern\t**kern\t**kern\t**kern\n\
                         4C\t4e\t4g\t4cc\n\
                         4D\tf#\t.\t4dd\n";
        let report = parse_kern_with_report(null_peer).expect("other notes still parse");
        assert!(
            report
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "humdrum.missing-duration")
        );
        assert!(!plain_pitch_without_duration("f#X"));
        assert!(!plain_pitch_without_duration("4f#"));
    }

    #[test]
    fn reject_ambiguous_missing_spine_fields() {
        assert!(parse_kern("**kern\t**kern\n4c\n4d\t4e\n").is_err());
        assert!(parse_kern("**kern\t**kern\n*^\n4c\t4e\n").is_err());
        assert!(parse_kern("**kern\t**kern\n=1\t=2\n4c\t4e\n=1\n").is_err());
        assert!(parse_kern("**kern\t**kern\n4c\t4e\t4g\n").is_err());
    }

    #[test]
    fn triplets_fill_the_bar_and_middle_ties_both_continue() {
        let kern = "**kern\n*M2/4\n12cL\n12d\n12eJ\n[4f\n=\n_4f\n]4f\n==\n";
        let report = parse_kern_with_report(kern).expect("kern parses");
        let score = &report.score;
        let bar = notes(score, 0, 0, 0);
        let beats: f64 = bar.iter().map(Note::beats).sum();
        assert!((beats - 2.0).abs() < 1e-9);
        assert_eq!(bar[0].beam, BeamState::Begin);
        assert_eq!(bar[1].beam, BeamState::Continue);
        assert_eq!(bar[2].beam, BeamState::End);
        let second = notes(score, 0, 1, 0);
        assert!(second[0].tie_start && second[0].tie_end);
        assert!(second[1].tie_end && !second[1].tie_start);
        assert_eq!(
            score.parts[0].staves[0].measures[1].barline_right,
            Barline::Final
        );
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    }

    #[test]
    fn spine_split_and_join_become_voices() {
        let kern = "**kern\n*M2/4\n4c\n*^\n4e\t4g\n=\t=\n4d\t4f\n*v\t*v\n4c\n*-\n";
        let report = parse_kern_with_report(kern).expect("kern parses");
        let score = &report.score;
        let first = notes(score, 0, 0, 0);
        assert_eq!(first.len(), 2);
        let second_voice = notes(score, 0, 0, 1);
        assert!(second_voice[0].is_rest && second_voice[0].hidden);
        assert_eq!(second_voice[1].pitches[0].step, Step::G);
        let bar2_voice2 = notes(score, 0, 1, 1);
        assert_eq!(bar2_voice2[0].pitches[0].step, Step::F);
        assert_eq!(
            bar2_voice2.len(),
            1,
            "trailing silence is not an authored rest"
        );
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    }

    #[test]
    fn underfull_part_does_not_gain_an_unwritten_rest() {
        let kern = "**kern\t**kern\n*M4/4\t*M4/4\n8C\t4c\n4D\t4d\n4E\t4e\n4F\t4f\n=1\t=1\n4G\t4g\n==\t==\n";
        let score = parse_kern(kern).expect("kern parses");
        let bass = &score.parts[1].staves[0].measures;
        assert_eq!(bass[0].voices[0].len(), 4);
        assert!(bass[0].voices[0].iter().all(|note| !note.is_rest));
        assert!((voice_beats(&bass[0].voices[0]) - 3.5).abs() < 1e-9);
        assert_eq!(bass[0].actual_length, None);
        assert_eq!(bass[1].voices[0][0].pitches[0].step, Step::G);
        assert_eq!(
            bass[1].actual_length.and_then(|length| length.beats()),
            Some(1.0)
        );
    }

    #[test]
    fn spines_reverse_into_parts_and_attributes_apply() {
        let kern = "!!!OTL: Test\n**kern\t**kern\n*I\"Bass\t*I\"Soprano\n*clefF4\t*clefG2\n\
                    *k[f#]\t*k[f#]\n*G:\t*G:\n*M3/4\t*M3/4\n*MM90\t*MM90\n4G\t4b\n=1\t=1\n";
        let score = parse_kern(kern).expect("kern parses");
        assert_eq!(score.metadata.title, "Test");
        assert_eq!(score.parts[0].name, "Soprano");
        assert_eq!(score.parts[1].name, "Bass");
        assert_eq!(score.parts[1].staves[0].clef, Clef::Bass);
        let measure = &score.parts[0].staves[0].measures[0];
        assert_eq!(measure.key_sig.as_ref().map(|key| key.fifths), Some(1));
        assert_eq!(measure.time_sig.as_ref().map(|t| t.numerator), Some(3));
        assert_eq!(score.settings.tempo_bpm, 90);
        // A one-beat pickup bar keeps its written length instead of padding to 3/4.
        let length = measure.actual_length.and_then(|length| length.beats());
        assert_eq!(length, Some(1.0));
    }

    #[test]
    fn repeats_and_grace_notes() {
        let kern = "**kern\n*M2/4\n=!|:\n8qd\n2c\n=:|!\n2r\n==\n";
        let score = parse_kern(kern).expect("kern parses");
        let measures = &score.parts[0].staves[0].measures;
        assert_eq!(measures[0].barline_left, Barline::RepeatStart);
        assert_eq!(measures[0].barline_right, Barline::RepeatEnd);
        assert!(measures[0].voices[0][0].is_grace && measures[0].voices[0][0].grace_slash);
        assert!(measures[1].voices[0][0].is_rest);
    }

    #[test]
    fn unsupported_records_are_located_diagnostics() {
        let kern = "!!!CDT: 1700\n**kern\t**dynam\n*Ipiano\t*\n*stria5\t*\n4c/\tp\n\
                    3%2d\t.\n4e\t.\n*+\t*\n*\t*\t**text\n";
        let report = parse_kern_with_report(kern).expect("kern parses");
        let codes: Vec<(&str, Option<&str>)> = report
            .diagnostics
            .iter()
            .map(|d| (d.code.as_str(), d.source_location.as_deref()))
            .collect();
        for expected in [
            (
                "humdrum.unsupported-reference",
                Some("/line/1/reference/CDT"),
            ),
            ("humdrum.unsupported-spine", Some("/line/2/spine/2")),
            (
                "humdrum.unsupported-interpretation",
                Some("/line/3/spine/1"),
            ),
            (
                "humdrum.unsupported-interpretation",
                Some("/line/4/spine/1"),
            ),
            ("humdrum.unsupported-signifier", Some("/line/5/spine/1")),
            ("humdrum.unsupported-duration", Some("/line/6/spine/1")),
            ("humdrum.unsupported-spine-add", Some("/line/8/spine/1")),
        ] {
            assert!(
                codes.contains(&expected),
                "missing {expected:?} in {codes:?}"
            );
        }
    }

    #[test]
    fn empty_and_garbage_inputs_are_errors() {
        assert!(matches!(parse_kern(""), Err(Error::Empty)));
        assert!(parse_kern("garbage\x00\u{fffd}").is_err());
        assert!(matches!(parse_kern("**text\nhello\n"), Err(Error::Empty)));
        assert!(matches!(parse_kern("**kern\n*-\n"), Err(Error::Empty)));
        assert!(parse_kern("**kern\n4c\t4d\n").is_err());
        let huge = "4c\n".repeat(MAX_INPUT_BYTES / 3 + 1);
        assert!(matches!(parse_kern(&huge), Err(Error::TooLarge(_))));
    }

    fn one_spine(interpretations: &str, data: &str) -> ImportReport {
        let text = format!("**kern\n{interpretations}\n{data}\n*-\n");
        parse_kern_with_report(&text).unwrap_or_else(|error| panic!("{text:?}: {error}"))
    }

    #[test]
    fn clef_key_meter_and_name_interpretations() {
        for (code, clef) in [
            ("G2", Clef::Treble),
            ("Gv2", Clef::Treble8vb),
            ("G^2", Clef::Treble8va),
            ("F4", Clef::Bass),
            ("Fv4", Clef::Bass8vb),
            ("C1", Clef::Soprano),
            ("C2", Clef::MezzoSoprano),
            ("C3", Clef::Alto),
            ("C4", Clef::Tenor),
            ("C5", Clef::Baritone),
            ("X", Clef::Percussion),
        ] {
            let report = one_spine(&format!("*clef{code}"), "4c");
            assert!(
                report.diagnostics.is_empty(),
                "{code}: {:?}",
                report.diagnostics
            );
            let measure = &report.score.parts[0].staves[0].measures[0];
            assert_eq!(measure.clef, Some(clef), "{code}");
        }
        let report = one_spine("*I\"Flute\n*I'Fl.\n*k[b-e-]\n*g:\n*M3/8\n*met(c|)", "4c");
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
        let part = &report.score.parts[0];
        assert_eq!(part.name, "Flute");
        assert_eq!(part.short_name, "Fl.");
        let measure = &part.staves[0].measures[0];
        let key = measure.key_sig.as_ref().unwrap();
        assert_eq!((key.fifths, key.mode.as_str()), (-2, "minor"));
        assert_eq!(measure.time_symbol, Some(TimeSymbol::Cut));
        assert_eq!(
            measure
                .time_sig
                .as_ref()
                .map(|t| (t.numerator, t.denominator)),
            Some((3, 8))
        );
    }

    /// Each interpretation outside the subset is reported with its token and leaves the notes.
    #[test]
    fn unsupported_interpretations_are_reported_with_their_token() {
        for token in [
            "*clefG1", "*k[f#", "*k[f#b-]", "*k[f#x]", "*M3/5", "*M0/4", "*met(O)", "*MM0",
            "*MMfast", "*tb8",
        ] {
            let report = one_spine(token, "4c");
            assert!(
                report.diagnostics.iter().any(|d| {
                    d.code == "humdrum.unsupported-interpretation"
                        && d.preserved_value.as_deref() == Some(token)
                }),
                "{token}: {:?}",
                report.diagnostics
            );
            assert_eq!(notes(&report.score, 0, 0, 0).len(), 1, "{token}");
        }
        let report = one_spine("*M2/4", "4c\n*clefF4\n4d");
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "humdrum.unsupported-mid-measure-change"),
            "{:?}",
            report.diagnostics
        );
    }

    #[test]
    fn barline_styles_and_note_signifiers() {
        let report = one_spine(
            "*M1/4",
            "4c'\n=||\n4d^\n=-\n4e~\n=:|!|:\n4f;\n=\n(4gT\n=\n4a)\n=\n8qb\n4B\n=\n8Qc\n4C\n==",
        );
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
        let measures = &report.score.parts[0].staves[0].measures;
        let rights: Vec<_> = measures.iter().map(|m| m.barline_right.clone()).collect();
        assert_eq!(
            rights[..4],
            [
                Barline::Double,
                Barline::Invisible,
                Barline::RepeatEnd,
                Barline::Normal
            ]
        );
        assert_eq!(measures[3].barline_left, Barline::RepeatStart);
        assert_eq!(rights.last(), Some(&Barline::Final));
        let first = |m: usize| &measures[m].voices[0][0];
        assert_eq!(first(0).articulations, [Articulation::Staccato]);
        assert_eq!(first(1).articulations, [Articulation::Accent]);
        assert_eq!(first(2).articulations, [Articulation::Tenuto]);
        assert_eq!(first(3).articulations, [Articulation::Fermata]);
        assert_eq!(first(4).articulations, [Articulation::Trill]);
        assert!(first(4).slur_start && first(5).slur_end);
        assert!(first(6).is_grace && first(6).grace_slash);
        assert!(first(7).is_grace && !first(7).grace_slash);
    }

    #[test]
    fn unknown_signifiers_and_tokens_without_pitch_are_reported() {
        let report = one_spine("*M2/4", "4cZ\n4ccccccccc\n4#");
        let codes: Vec<(&str, Option<&str>)> = report
            .diagnostics
            .iter()
            .map(|d| (d.code.as_str(), d.preserved_value.as_deref()))
            .collect();
        // An octave past the range is no pitch, so the token has nothing to import.
        for expected in [
            ("humdrum.unsupported-signifier", Some("Z")),
            ("humdrum.unsupported-token", Some("4ccccccccc")),
            ("humdrum.unsupported-token", Some("4#")),
        ] {
            assert!(codes.contains(&expected), "{codes:?}");
        }
    }

    #[test]
    fn records_after_every_spine_ends_are_reported() {
        let report = parse_kern_with_report("**kern\n4c\n*-\n4d\n").unwrap();
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "humdrum.unsupported-segment"),
            "{:?}",
            report.diagnostics
        );
    }
}
