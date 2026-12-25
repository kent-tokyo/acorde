//! Choosing the model voice a finished `<note>` goes to.

use super::*;

/// Give up a slot that only holds moved hidden notes when a further numbered voice needs it.
pub(super) fn reclaim_hidden_slot(
    m: &mut Measure,
    cursor: &mut CursorState,
    note_state: &NoteState,
    tolerated: &mut Vec<crate::Diagnostic>,
    target: usize,
) {
    // A slot that only holds hidden notes and rests moved out of
    // another voice (overlapping rests, hidden chord members) is
    // given up when a fifth numbered voice needs it: the model has
    // four voices per staff, and these draw nothing.
    if !cursor
        .source_voice_slots
        .contains_key(&(target, note_state.note_voice))
        && (0..m.voices.len()).all(|slot| {
            cursor
                .source_voice_slots
                .iter()
                .any(|(&(staff, _), &mapped)| staff == target && mapped == slot)
        })
    {
        let reclaimable = cursor
            .source_voice_slots
            .iter()
            .filter(|&(&(staff, number), &slot)| {
                staff == target
                    && number >= OVERLAP_VOICE_BASE
                    && m.voices[slot].iter().all(|note| note.hidden)
            })
            .map(|(&key, &slot)| (key, slot))
            .min_by_key(|&(_, slot)| slot);
        if let Some((key, slot)) = reclaimable {
            cursor.source_voice_slots.remove(&key);
            m.voices[slot].clear();
            m.source_voice_numbers[slot] = None;
            cursor.voice_cursor_ticks.remove(&(target, slot));
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.dropped-hidden-voice",
                "hidden notes or rests moved out of their voice were dropped to make room for a further numbered voice (four voices per staff)",
            );
            diagnostic.source_location = Some(format!(
                "/score-partwise/measure[{n}]/note",
                n = cursor.current_measure_number
            ));
            tolerated.push(diagnostic);
        }
    }
}

/// Move a full-measure rest that overlaps notes of its numbered voice to a free slot.
/// Returns the slot it moved to, or `None` when it does not need to move.
pub(super) fn detach_measure_rest(
    m: &mut Measure,
    cursor: &mut CursorState,
    note_state: &NoteState,
    tolerated: &mut Vec<crate::Diagnostic>,
    target: usize,
    voice_index: usize,
) -> Result<Option<usize>, Error> {
    let detached_measure_rest = note_state.note_is_measure_rest
        && !note_state.note_chord
        && !m.voices[voice_index].is_empty();
    if !detached_measure_rest {
        return Ok(None);
    }
    let slot = (0..m.voices.len()).find(|slot| {
        m.voices[*slot].is_empty()
            && !cursor
                .source_voice_slots
                .iter()
                .any(|(&(staff, _), &mapped)| staff == target && mapped == *slot)
    });
    let slot = slot.ok_or_else(|| {
        Error::Xml(format!(
            "MusicXML overlaid measure rest needs another voice in measure {}",
            cursor.current_measure_number
        ))
    })?;
    let synthetic_number = 1_000_000 - slot as u32;
    m.source_voice_numbers[slot] = Some(synthetic_number);
    cursor
        .source_voice_slots
        .insert((target, synthetic_number), slot);
    let mut diagnostic = crate::Diagnostic::warning(
        "musicxml.recovered-overlaid-measure-rest",
        "a measure rest overlapping notes of its numbered voice was moved to a separate voice",
    );
    diagnostic.source_location = Some(format!(
        "/score-partwise/measure[{n}]/note",
        n = cursor.current_measure_number
    ));
    tolerated.push(diagnostic);
    Ok(Some(slot))
}

/// Where a `<chord/>` member goes: the onset of its chord, and whether it has
/// to become its own (hidden) note in `voice_index` instead of joining the chord.
pub(super) struct ChordMember {
    pub(super) start: u32,
    pub(super) split: bool,
    pub(super) hidden: bool,
}

pub(super) fn place_chord_member(
    m: &Measure,
    cursor: &CursorState,
    note_state: &NoteState,
    tolerated: &mut Vec<crate::Diagnostic>,
    target: usize,
    voice_index: &mut usize,
) -> Result<ChordMember, Error> {
    let mut split_chord_member = false;
    let mut hidden_chord_member = false;
    let (staff, voice, start) = cursor
        .last_note_start
        .ok_or_else(|| Error::Xml("MusicXML chord has no preceding note".into()))?;
    let head_visible = m.voices[voice]
        .last()
        .is_some_and(|head| !head.hidden && !head.is_rest);
    if staff == target
        && note_state.note_hidden
        && head_visible
        && !note_state.note_is_grace
        && spare_voice_slot(
            m,
            &cursor.source_voice_slots,
            &cursor.voice_cursor_ticks,
            target,
            voice,
            start,
        )
        .is_some()
    {
        // The model hides whole chords. A hidden member of a
        // visible chord sounds from a hidden note in a spare
        // voice instead of being drawn with its chord.
        let mut diagnostic = crate::Diagnostic::warning(
            "musicxml.hidden-chord-member",
            "a hidden <chord/> member of a visible chord is imported as a hidden note in a separate voice",
        );
        diagnostic.source_location = Some(format!(
            "/score-partwise/measure[{n}]/note",
            n = cursor.current_measure_number
        ));
        tolerated.push(diagnostic);
        *voice_index = voice;
        split_chord_member = true;
        hidden_chord_member = true;
    } else if staff == target
        && !note_state.note_hidden
        && m.voices[voice]
            .last()
            .is_some_and(|head| head.hidden && !head.is_rest)
        && !note_state.note_is_grace
        && spare_voice_slot(
            m,
            &cursor.source_voice_slots,
            &cursor.voice_cursor_ticks,
            target,
            voice,
            start,
        )
        .is_some()
    {
        // The reverse case: a visible member of a chord whose
        // first note is hidden is drawn from a spare voice,
        // so hiding the chord does not hide it too. Later
        // members of the chord join it there.
        let mut diagnostic = crate::Diagnostic::warning(
            "musicxml.visible-chord-member",
            "a visible <chord/> member of a chord whose first note is hidden is imported as a visible note in a separate voice",
        );
        diagnostic.source_location = Some(format!(
            "/score-partwise/measure[{n}]/note",
            n = cursor.current_measure_number
        ));
        tolerated.push(diagnostic);
        *voice_index = voice;
        split_chord_member = true;
    } else if staff == target
        && !note_state.note_is_grace
        && m.voices[voice]
            .last()
            .is_some_and(|head| head.is_cue != note_state.note_is_cue)
        && spare_voice_slot(
            m,
            &cursor.source_voice_slots,
            &cursor.voice_cursor_ticks,
            target,
            voice,
            start,
        )
        .is_some()
    {
        // The model's cue size belongs to a whole chord. A cue
        // member of a full-size chord (or the reverse) is drawn
        // from a spare voice at the chord's onset instead.
        let mut diagnostic = crate::Diagnostic::warning(
            "musicxml.cue-chord-member",
            "a <chord/> member whose cue size differs from its chord is imported as a separate note in another voice",
        );
        diagnostic.source_location = Some(format!(
            "/score-partwise/measure[{n}]/note",
            n = cursor.current_measure_number
        ));
        tolerated.push(diagnostic);
        *voice_index = voice;
        split_chord_member = true;
    } else if staff == target && voice != *voice_index {
        // Some exporters number a chord member's <voice>
        // differently; it still belongs to its chord.
        *voice_index = voice;
    } else if staff != target {
        let mut diagnostic = crate::Diagnostic::warning(
            "musicxml.chord-staff-mismatch",
            "a <chord/> member sits on another staff than its chord (cross-staff chord); it is imported as a separate note at the same onset on its own staff",
        );
        diagnostic.source_location = Some(format!(
            "/score-partwise/measure[{n}]/note",
            n = cursor.current_measure_number
        ));
        tolerated.push(diagnostic);
        split_chord_member = true;
    }
    Ok(ChordMember {
        start,
        split: split_chord_member,
        hidden: hidden_chord_member,
    })
}

/// Move a note that starts before its voice's cursor to a spare voice.
pub(super) fn move_overlapping_note(
    m: &mut Measure,
    cursor: &mut CursorState,
    tolerated: &mut Vec<crate::Diagnostic>,
    target: usize,
    voice_index: &mut usize,
    note_start: u32,
    hidden_chord_member: bool,
) {
    let voice_end = *cursor
        .voice_cursor_ticks
        .get(&(target, *voice_index))
        .unwrap_or(&0);
    let overlap = voice_end.saturating_sub(note_start);
    let rounded = cursor.current_divisions >= 1000 && overlap <= cursor.current_divisions / 1000;
    if overlap > 0 && !rounded {
        let spare = spare_voice_slot(
            m,
            &cursor.source_voice_slots,
            &cursor.voice_cursor_ticks,
            target,
            *voice_index,
            note_start,
        );
        if let Some(slot) = spare {
            let synthetic_number = OVERLAP_VOICE_BASE + slot as u32;
            // The moved note still belongs to its written voice;
            // only its slot is separate (the synthetic number
            // keys the slot while this measure is read).
            m.source_voice_numbers[slot] =
                m.source_voice_numbers[*voice_index].or(Some(synthetic_number));
            cursor
                .source_voice_slots
                .insert((target, synthetic_number), slot);
            *voice_index = slot;
            if !hidden_chord_member {
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.recovered-overlapping-voice",
                    "a note starting before the end of the previous note in its numbered voice was moved to a separate voice at its written time",
                );
                diagnostic.source_location = Some(format!(
                    "/score-partwise/measure[{n}]/note",
                    n = cursor.current_measure_number
                ));
                tolerated.push(diagnostic);
            }
        }
    }
}

/// Fill the voice with rests up to the note's start, returning that start
/// (moved onto the voice cursor when the overlap is only rounding).
pub(super) fn advance_voice_to(
    voice: &mut Vec<Note>,
    cursor: &CursorState,
    note_state: &NoteState,
    tolerated: &mut Vec<crate::Diagnostic>,
    target: usize,
    voice_index: usize,
    mut model_note_start: u32,
) -> Result<u32, Error> {
    let voice_cursor = *cursor
        .voice_cursor_ticks
        .get(&(target, voice_index))
        .unwrap_or(&0);
    if voice_cursor > model_note_start {
        let overlap = voice_cursor - model_note_start;
        let rounded =
            cursor.current_divisions >= 1000 && overlap <= cursor.current_divisions / 1000;
        if rounded {
            model_note_start = voice_cursor;
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.rounded-voice-cursor",
                "a sub-millibeat overlap from exported divisions was aligned with the preceding note",
            );
            diagnostic.source_location = Some(format!(
                "/score-partwise/measure[{n}]/note",
                n = cursor.current_measure_number
            ));
            tolerated.push(diagnostic);
        } else {
            return Err(Error::Xml(format!(
                "MusicXML voice cursor moves backward in measure {} voice {} ({} > {}, divisions {})",
                cursor.current_measure_number,
                note_state.note_voice,
                voice_cursor,
                model_note_start,
                cursor.current_divisions,
            )));
        }
    }
    append_gap_rests(
        voice,
        model_note_start - voice_cursor,
        cursor.current_divisions,
    )?;
    Ok(model_note_start)
}
