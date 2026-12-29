//! Notes, rests and chords of a tune body.
use super::*;

/// Where the staff's last note is (bar count, notes in its last bar's first voice).
pub(super) fn abc_last_note_position(staff: &Staff) -> (usize, usize) {
    (
        staff.measures.len(),
        staff
            .measures
            .last()
            .map_or(0, |measure| measure.voices[0].len()),
    )
}

/// One note of a broken-rhythm pair: lengthened by `count` dots, or shortened by as many
/// halvings (`a>b` is a dotted `a` and a halved `b`).
pub(super) fn apply_abc_broken_rhythm(note: &mut Note, lengthen: bool, count: u8) {
    if lengthen {
        note.dot_count = note.dot_count.saturating_add(count).min(3);
    } else {
        for _ in 0..count {
            note.duration = match note.duration {
                Duration::Longa => Duration::Breve,
                Duration::Breve => Duration::Whole,
                Duration::Whole => Duration::Half,
                Duration::Half => Duration::Quarter,
                Duration::Quarter => Duration::Eighth,
                Duration::Eighth => Duration::Sixteenth,
                Duration::Sixteenth => Duration::ThirtySecond,
                Duration::ThirtySecond => Duration::SixtyFourth,
                Duration::SixtyFourth | Duration::HundredTwentyEighth => {
                    Duration::HundredTwentyEighth
                }
                _ => Duration::HundredTwentyEighth,
            };
        }
    }
}

/// A quoted ABC chord symbol (`"Am7"`, `"G/B"`, `"F#dim"`); `None` for other text.
pub(super) fn parse_abc_chord_symbol(text: &str) -> Option<ChordSymbol> {
    let text = text.trim();
    let (label, bass) = match text.split_once('/') {
        Some((label, bass)) => (label, Some(bass.trim())),
        None => (text, None),
    };
    let mut chars = label.chars();
    let step = chars.next().filter(|c| matches!(c, 'A'..='G'))?;
    let accidental = match chars.clone().next() {
        Some('#' | '♯') => "#",
        Some('b' | '♭') => "b",
        _ => "",
    };
    let suffix: String = if accidental.is_empty() {
        chars.collect()
    } else {
        chars.skip(1).collect()
    };
    if let Some(bass) = bass
        && !bass.chars().next().is_some_and(|c| matches!(c, 'A'..='G'))
    {
        return None;
    }
    let kind = ChordSymbol::kind_for_suffix(&suffix)
        .map(str::to_string)
        .unwrap_or_else(|| match suffix.as_str() {
            "min" | "-" => "minor".to_string(),
            "maj" => "major".to_string(),
            "+" => "augmented".to_string(),
            "o" => "diminished".to_string(),
            "sus" => "suspended-fourth".to_string(),
            other => other.to_string(),
        });
    Some({
        let mut value = ChordSymbol::default();
        value.root = format!("{step}{accidental}");
        value.kind = kind;
        value.bass = bass.map(|bass| bass.replace('♯', "#").replace('♭', "b"));
        value
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_abc_chord_note(
    chars: &[char],
    cursor: &mut usize,
    staff: &mut Staff,
    unit_den: u32,
    is_grace: bool,
    note_count: &mut usize,
    pending_tie_end: &mut bool,
    pending_slur_start: &mut bool,
    pending_articulations: &mut Vec<acorde_core::Articulation>,
    pending_tuplet: &mut PendingAbcTuplet,
    key_signature: &KeySignature,
    accidentals: &mut AbcAccidentalScope,
) -> Result<bool, Error> {
    if chars.get(*cursor) != Some(&'[') {
        return Ok(false);
    }
    let Some((chord, next_index)) = parse_abc_chord(chars, *cursor) else {
        *cursor += 1;
        return Ok(true);
    };
    *cursor = next_index;
    let (cn, cd, ni) = parse_duration_suffix(chars, *cursor);
    *cursor = ni;
    let Some(first_pitch) = chord.first() else {
        return Ok(true);
    };
    *note_count += 1;
    if *note_count > MAX_NOTES {
        return Err(Error::Abc(format!("input exceeds {MAX_NOTES} notes")));
    }
    let mut note = Note::new(
        resolve_abc_pitch(first_pitch, key_signature, accidentals),
        unit_to_duration(unit_den, cn, cd),
    );
    note.dot_count = abc_dot_count(unit_den, cn, cd);
    note.is_grace = is_grace;
    apply_abc_note_annotations(
        chars,
        cursor,
        &mut note,
        pending_tie_end,
        pending_slur_start,
    );
    note.articulations.append(pending_articulations);
    apply_abc_tuplet(&mut note, pending_tuplet);
    for pitch in chord.iter().skip(1) {
        note.pitches
            .push(resolve_abc_pitch(pitch, key_signature, accidentals));
    }
    if let Some(measure) = staff.measures.last_mut() {
        measure.voices[0].push(note);
    }
    Ok(true)
}

pub(super) fn append_abc_rest_note(
    chars: &[char],
    cursor: &mut usize,
    staff: &mut Staff,
    timing: AbcRestTiming,
    note_count: &mut usize,
    pending_articulations: &mut Vec<acorde_core::Articulation>,
    pending_tuplet: &mut PendingAbcTuplet,
) -> Result<bool, Error> {
    let Some(&kind) = chars.get(*cursor) else {
        return Ok(false);
    };
    if !matches!(kind, 'z' | 'Z' | 'x' | 'X') {
        return Ok(false);
    }
    *cursor += 1;
    let (numerator, denominator, next_index) = parse_duration_suffix(chars, *cursor);
    *cursor = next_index;
    *note_count += 1;
    if *note_count > MAX_NOTES {
        return Err(Error::Abc(format!("input exceeds {MAX_NOTES} notes")));
    }
    let whole_bar = matches!(kind, 'Z' | 'X');
    let duration = if whole_bar {
        Duration::whole_filling_beats(timing.measure_beats)
    } else {
        unit_to_duration(timing.unit_den, numerator, denominator)
    };
    let mut rest = Note::rest(duration);
    rest.hidden = matches!(kind, 'x' | 'X');
    rest.dot_count = if whole_bar {
        0
    } else {
        abc_dot_count(timing.unit_den, numerator, denominator)
    };
    rest.articulations.append(pending_articulations);
    apply_abc_tuplet(&mut rest, pending_tuplet);
    if let Some(measure) = staff.measures.last_mut() {
        measure.voices[0].push(rest);
    }
    Ok(true)
}

pub(super) fn append_abc_pitched_note(
    chars: &[char],
    cursor: &mut usize,
    staff: &mut Staff,
    unit_den: u32,
    is_grace: bool,
    state: &mut AbcPendingNoteState<'_>,
) -> Result<bool, Error> {
    let start = *cursor;
    let mut alter: Option<i8> = None;
    let mut microtone_accidental = false;
    if chars.get(*cursor).is_some_and(|ch| matches!(ch, '^' | '_')) {
        let accidental = chars[*cursor];
        let sign = if accidental == '^' { 1 } else { -1 };
        while *cursor < chars.len() && chars[*cursor] == accidental {
            alter = Some(alter.unwrap_or(0).saturating_add(sign));
            *cursor += 1;
        }
        // ABC's slash accidental is a quarter-tone only for a single
        // sharp/flat. Leave compound slash spellings outside the subset
        // rather than silently interpreting them as a different pitch.
        if alter.is_some_and(|value| value.abs() == 1) && chars.get(*cursor) == Some(&'/') {
            microtone_accidental = true;
            *cursor += 1;
        }
    } else if chars.get(*cursor) == Some(&'=') {
        alter = Some(0);
        *cursor += 1;
    }

    let Some(&note_char) = chars.get(*cursor) else {
        return Ok(*cursor != start);
    };
    if !"ABCDEFGabcdefg".contains(note_char) {
        if *cursor != start {
            *cursor += 1;
            return Ok(true);
        }
        return Ok(false);
    }

    let (step, mut octave) = abc_note_char(note_char);
    *cursor += 1;
    while chars.get(*cursor) == Some(&',') {
        octave -= 1;
        *cursor += 1;
    }
    while chars.get(*cursor) == Some(&'\'') {
        octave += 1;
        *cursor += 1;
    }
    let (numerator, denominator, next_index) = parse_duration_suffix(chars, *cursor);
    *cursor = next_index;
    *state.note_count += 1;
    if *state.note_count > MAX_NOTES {
        return Err(Error::Abc(format!("input exceeds {MAX_NOTES} notes")));
    }
    // In acorde's declared ABC subset `^/` and `_/` are quarter-sharp and
    // quarter-flat spellings, not a semitone plus a quarter-tone.
    let microtone = if microtone_accidental {
        alter.unwrap_or(0) * 50
    } else {
        0
    };
    if microtone_accidental {
        alter = Some(0);
    }
    let pitch = resolve_abc_pitch(
        &AbcParsedPitch {
            step,
            octave,
            alter,
            microtone_cents: microtone_accidental.then_some(microtone.into()),
        },
        state.key_signature,
        state.accidentals,
    );
    let mut note = Note::new(pitch, unit_to_duration(unit_den, numerator, denominator));
    note.dot_count = abc_dot_count(unit_den, numerator, denominator);
    note.is_grace = is_grace;
    apply_abc_note_annotations(
        chars,
        cursor,
        &mut note,
        state.pending_tie_end,
        state.pending_slur_start,
    );
    note.articulations.append(state.pending_articulations);
    apply_abc_tuplet(&mut note, state.pending_tuplet);
    if let Some(measure) = staff.measures.last_mut() {
        measure.voices[0].push(note);
    }
    Ok(true)
}

pub(super) fn apply_abc_note_annotations(
    chars: &[char],
    cursor: &mut usize,
    note: &mut Note,
    pending_tie_end: &mut bool,
    pending_slur_start: &mut bool,
) {
    note.tie_end = *pending_tie_end;
    *pending_tie_end = false;
    note.slur_start = *pending_slur_start;
    *pending_slur_start = false;
    while let Some(marker) = chars.get(*cursor) {
        match marker {
            '-' => {
                note.tie_start = true;
                *pending_tie_end = true;
                *cursor += 1;
            }
            ')' => {
                note.slur_end = true;
                *cursor += 1;
            }
            _ => break,
        }
    }
}

pub(super) fn parse_abc_chord(chars: &[char], index: usize) -> Option<(AbcChord, usize)> {
    if chars.get(index) != Some(&'[') {
        return None;
    }
    let mut cursor = index + 1;
    let mut chord = Vec::new();
    let mut last_alter: Option<i8> = None;
    let mut last_microtone: Option<i16> = None;
    while cursor < chars.len() && chars[cursor] != ']' {
        match chars[cursor] {
            '^' => {
                if last_alter.is_none() && chars.get(cursor + 1) == Some(&'/') {
                    last_alter = Some(0);
                    last_microtone = Some(50);
                    cursor += 2;
                } else {
                    last_alter = Some(last_alter.unwrap_or(0).saturating_add(1));
                    last_microtone = None;
                    cursor += 1;
                }
            }
            '_' => {
                if last_alter.is_none() && chars.get(cursor + 1) == Some(&'/') {
                    last_alter = Some(0);
                    last_microtone = Some(-50);
                    cursor += 2;
                } else {
                    last_alter = Some(last_alter.unwrap_or(0).saturating_sub(1));
                    last_microtone = None;
                    cursor += 1;
                }
            }
            '=' => {
                last_alter = Some(0);
                last_microtone = None;
                cursor += 1;
            }
            c if "ABCDEFGabcdefg".contains(c) => {
                let (step, mut octave) = abc_note_char(c);
                cursor += 1;
                while cursor < chars.len() && chars[cursor] == ',' {
                    octave -= 1;
                    cursor += 1;
                }
                while cursor < chars.len() && chars[cursor] == '\'' {
                    octave += 1;
                    cursor += 1;
                }
                chord.push(AbcParsedPitch {
                    step,
                    octave,
                    alter: last_alter,
                    microtone_cents: last_microtone,
                });
                last_alter = None;
                last_microtone = None;
            }
            _ => cursor += 1,
        }
    }
    if cursor < chars.len() {
        cursor += 1;
    }
    Some((chord, cursor))
}
