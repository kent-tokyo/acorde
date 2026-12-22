use super::*;

// ── helpers ──────────────────────────────────────────────────────────────────

pub(super) fn apply_set_tablature_config(
    cmd: &SetTablatureConfigCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let staff = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or_else(|| Error::InvalidCommand(format!("staff {} out of range", cmd.staff_index)))?;
    staff.tablature = cmd.config.clone();
    if staff.tablature.is_some() {
        staff.presentation.kind = StaffKind::Tablature;
    } else if staff.presentation.kind == StaffKind::Tablature {
        staff.presentation.kind = StaffKind::Standard;
    }
    if staff.tablature.is_none() {
        for measure in &mut staff.measures {
            measure.tablature_change = None;
        }
    }
    Ok(())
}

pub(super) fn apply_set_staff_presentation(
    cmd: &SetStaffPresentationCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if !(1..=64).contains(&cmd.presentation.lines) {
        return Err(Error::InvalidCommand(format!(
            "staff line count {} is outside 1..=64",
            cmd.presentation.lines
        )));
    }
    if !cmd.presentation.line_distance.is_finite()
        || !(0.1..=16.0).contains(&cmd.presentation.line_distance)
    {
        return Err(Error::InvalidCommand(
            "staff line distance must be finite and within 0.1..=16.0".into(),
        ));
    }
    let staff = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or_else(|| Error::InvalidCommand(format!("staff {} out of range", cmd.staff_index)))?;
    if cmd.presentation.kind == StaffKind::Tablature && staff.tablature.is_none() {
        return Err(Error::InvalidCommand(
            "tablature staff presentation requires a tablature configuration".into(),
        ));
    }
    staff.presentation = cmd.presentation.clone();
    Ok(())
}

pub(super) fn get_note_mut(
    score: &mut Score,
    part_index: usize,
    staff_index: usize,
    measure_index: usize,
    voice: usize,
    note_index: usize,
) -> Result<&mut Note, Error> {
    score
        .parts
        .get_mut(part_index)
        .ok_or(Error::PartNotFound(part_index))?
        .staves
        .get_mut(staff_index)
        .ok_or(Error::StaffNotFound(staff_index))?
        .measures
        .get_mut(measure_index)
        .ok_or(Error::MeasureNotFound(measure_index))?
        .voices
        .get_mut(voice)
        .ok_or(Error::VoiceOutOfRange(voice))?
        .get_mut(note_index)
        .ok_or(Error::NoteNotFound(note_index))
}

pub(super) fn for_each_measure_at(
    score: &mut Score,
    index: usize,
    mut f: impl FnMut(&mut Measure),
) {
    for part in &mut score.parts {
        for staff in &mut part.staves {
            if let Some(m) = staff.measures.get_mut(index) {
                f(m);
            }
        }
    }
}

pub(super) fn apply_set_measure_text(
    cmd: &SetMeasureTextCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let measure = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?
        .measures
        .get_mut(cmd.measure_index)
        .ok_or(Error::MeasureNotFound(cmd.measure_index))?;
    if cmd.text_index > measure.texts.len()
        || (cmd.text.is_none() && cmd.text_index == measure.texts.len())
    {
        return Err(Error::InvalidCommand(format!(
            "styled text index {} out of range for {} entries",
            cmd.text_index,
            measure.texts.len()
        )));
    }
    if let Some(text) = &cmd.text {
        if cmd.text_index == measure.texts.len() {
            measure.texts.push(text.clone());
        } else {
            measure.texts[cmd.text_index] = text.clone();
        }
    } else {
        measure.texts.remove(cmd.text_index);
    }
    Ok(())
}

pub(super) fn apply_set_score_text(cmd: &SetScoreTextCmd, score: &mut Score) -> Result<(), Error> {
    if cmd.text_index > score.texts.len()
        || (cmd.text.is_none() && cmd.text_index == score.texts.len())
    {
        return Err(Error::InvalidCommand(format!(
            "styled score text index {} out of range for {} entries",
            cmd.text_index,
            score.texts.len()
        )));
    }
    if let Some(text) = &cmd.text {
        if cmd.text_index == score.texts.len() {
            score.texts.push(text.clone());
        } else {
            score.texts[cmd.text_index] = text.clone();
        }
    } else {
        score.texts.remove(cmd.text_index);
    }
    Ok(())
}

pub(super) fn apply_set_score_style_overrides(
    cmd: &SetScoreStyleOverridesCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if cmd
        .overrides
        .iter()
        .any(|override_| !override_.value.is_finite() || !(0.05..=64.0).contains(&override_.value))
    {
        return Err(Error::InvalidCommand(
            "score typed style override values must be finite and within 0.05..=64".into(),
        ));
    }
    score.style_overrides = cmd.overrides.clone();
    Ok(())
}

pub(super) fn apply_set_object_style_overrides(
    cmd: &SetObjectStyleOverridesCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let mut candidate = score.clone();
    candidate.object_style_overrides = cmd.overrides.clone();
    if validate(&candidate).errors.iter().any(|error| {
        matches!(
            error,
            super::super::validate::ValidationError::InvalidObjectStyleOverride { .. }
        )
    }) {
        return Err(Error::InvalidCommand(
            "object style overrides require existing targets, finite values within 0.05..=64, and bounded provenance".into(),
        ));
    }
    score.object_style_overrides = cmd.overrides.clone();
    Ok(())
}

/// Capacity used by note-editing commands: a measure's authored actual length (pickup or
/// irregular bar) when present, otherwise the score time signature.
pub(super) fn editing_measure_beats(
    score: &Score,
    part: usize,
    staff: usize,
    measure: usize,
) -> f64 {
    score
        .parts
        .get(part)
        .and_then(|part| part.staves.get(staff))
        .and_then(|staff| staff.measures.get(measure))
        .and_then(|measure| measure.actual_length)
        .and_then(|length| length.beats())
        .unwrap_or_else(|| score.settings.time_signature.total_beats())
}

pub(super) fn apply_add_note(cmd: &AddNoteCmd, score: &mut Score) -> Result<(), Error> {
    let ts_beats = editing_measure_beats(score, cmd.part_index, cmd.staff_index, cmd.measure_index);
    let note = if cmd.is_rest {
        let mut n = Note::rest(cmd.duration.clone());
        n.dot_count = cmd.dot_count;
        n.tuplet = cmd.tuplet.clone();
        n
    } else {
        let pitch = cmd
            .pitch
            .clone()
            .ok_or_else(|| Error::InvalidCommand("pitch required for non-rest note".into()))?;
        let mut n = Note::new(pitch, cmd.duration.clone());
        n.dot_count = cmd.dot_count;
        n.tuplet = cmd.tuplet.clone();
        n
    };

    let pos = {
        let voice = score
            .parts
            .get_mut(cmd.part_index)
            .ok_or(Error::PartNotFound(cmd.part_index))?
            .staves
            .get_mut(cmd.staff_index)
            .ok_or(Error::StaffNotFound(cmd.staff_index))?
            .measures
            .get_mut(cmd.measure_index)
            .ok_or(Error::MeasureNotFound(cmd.measure_index))?
            .voices
            .get_mut(cmd.voice)
            .ok_or(Error::VoiceOutOfRange(cmd.voice))?;
        let pos = cmd.position.min(voice.len());
        voice.insert(pos, note);
        trim_voice_to_measure(voice, ts_beats);
        pos
    };
    remap_spanners(score, |address| {
        if same_voice(
            address,
            cmd.part_index,
            cmd.staff_index,
            cmd.measure_index,
            cmd.voice,
        ) && address.note >= pos
        {
            let mut shifted = address.clone();
            shifted.note += 1;
            Some(shifted)
        } else {
            Some(address.clone())
        }
    });
    Ok(())
}

pub(super) fn apply_add_pitch(cmd: &AddPitchCmd, score: &mut Score) -> Result<(), Error> {
    let voice = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?
        .measures
        .get_mut(cmd.measure_index)
        .ok_or(Error::MeasureNotFound(cmd.measure_index))?
        .voices
        .get_mut(cmd.voice)
        .ok_or(Error::VoiceOutOfRange(cmd.voice))?;
    let note = voice
        .get_mut(cmd.note_index)
        .ok_or(Error::NoteNotFound(cmd.note_index))?;
    if note.is_rest {
        return Err(Error::InvalidCommand("cannot add pitch to a rest".into()));
    }
    if !note
        .pitches
        .iter()
        .any(|p| p.step == cmd.pitch.step && p.octave == cmd.pitch.octave)
    {
        note.pitches.push(cmd.pitch.clone());
    }
    Ok(())
}

pub(super) fn apply_set_duration(cmd: &SetDurationCmd, score: &mut Score) -> Result<(), Error> {
    let ts_beats = editing_measure_beats(score, cmd.part_index, cmd.staff_index, cmd.measure_index);
    {
        let voice = score
            .parts
            .get_mut(cmd.part_index)
            .ok_or(Error::PartNotFound(cmd.part_index))?
            .staves
            .get_mut(cmd.staff_index)
            .ok_or(Error::StaffNotFound(cmd.staff_index))?
            .measures
            .get_mut(cmd.measure_index)
            .ok_or(Error::MeasureNotFound(cmd.measure_index))?
            .voices
            .get_mut(cmd.voice)
            .ok_or(Error::VoiceOutOfRange(cmd.voice))?;
        let note = voice
            .get_mut(cmd.note_index)
            .ok_or(Error::NoteNotFound(cmd.note_index))?;
        note.duration = cmd.duration.clone();
        note.secondary_beams.clear();
        note.dot_count = cmd.dot_count;
        trim_voice_to_measure(voice, ts_beats);
    }
    prune_orphaned_spanners(score);
    Ok(())
}

pub(super) fn apply_delete_note(cmd: &DeleteNoteCmd, score: &mut Score) -> Result<(), Error> {
    let ts_beats = editing_measure_beats(score, cmd.part_index, cmd.staff_index, cmd.measure_index);
    let deleted_position = {
        let voice = score
            .parts
            .get_mut(cmd.part_index)
            .ok_or(Error::PartNotFound(cmd.part_index))?
            .staves
            .get_mut(cmd.staff_index)
            .ok_or(Error::StaffNotFound(cmd.staff_index))?
            .measures
            .get_mut(cmd.measure_index)
            .ok_or(Error::MeasureNotFound(cmd.measure_index))?
            .voices
            .get_mut(cmd.voice)
            .ok_or(Error::VoiceOutOfRange(cmd.voice))?;
        let position = voice.iter().position(|note| note.id == cmd.note_id);
        voice.retain(|note| note.id != cmd.note_id);
        pad_voice_to_measure(voice, ts_beats);
        position
    };
    if let Some(position) = deleted_position {
        remap_spanners(score, |address| {
            if !same_voice(
                address,
                cmd.part_index,
                cmd.staff_index,
                cmd.measure_index,
                cmd.voice,
            ) {
                return Some(address.clone());
            }
            if address.note == position {
                None
            } else if address.note > position {
                let mut shifted = address.clone();
                shifted.note -= 1;
                Some(shifted)
            } else {
                Some(address.clone())
            }
        });
    } else {
        prune_orphaned_spanners(score);
    }
    Ok(())
}

pub(super) fn apply_add_measure(cmd: &AddMeasureCmd, score: &mut Score) -> Result<(), Error> {
    let ts = score.settings.time_signature.clone();
    let insert_at = cmd.after_index.saturating_add(1);
    for part in &mut score.parts {
        for staff in &mut part.staves {
            let insert_at = insert_at.min(staff.measures.len());
            let mut m = Measure::empty(ts.numerator, ts.denominator);
            m.number = insert_at as u32 + 1;
            staff.measures.insert(insert_at, m);
            for (i, measure) in staff.measures.iter_mut().enumerate() {
                measure.number = i as u32 + 1;
            }
        }
    }
    remap_spanners(score, |address| {
        if address.measure >= insert_at {
            let mut shifted = address.clone();
            shifted.measure += 1;
            Some(shifted)
        } else {
            Some(address.clone())
        }
    });
    Ok(())
}

/// Resolve an optional measure range against the first staff of the first part.
pub(super) fn score_measure_range(
    score: &Score,
    start: Option<usize>,
    end: Option<usize>,
) -> Result<(usize, usize), Error> {
    let count = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map_or(0, |staff| staff.measures.len());
    let start_measure = start.unwrap_or(0);
    let end_measure = end.unwrap_or(count);
    if start_measure >= end_measure || end_measure > count {
        return Err(Error::InvalidCommand(format!(
            "invalid measure range {start_measure}..{end_measure}"
        )));
    }
    Ok((start_measure, end_measure))
}

/// A rehearsal-mark sequence recognised from its first mark.
pub(super) enum RehearsalSequence {
    MeasureNumber,
    Number(u64),
    Letters { first: u64, lower: bool },
}

impl RehearsalSequence {
    pub(super) fn detect(text: &str, measure_number: u32) -> Option<Self> {
        if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
            let value = text.parse::<u64>().ok()?;
            return Some(if value == u64::from(measure_number) {
                Self::MeasureNumber
            } else {
                Self::Number(value)
            });
        }
        let lower = text.bytes().all(|byte| byte.is_ascii_lowercase());
        let upper = text.bytes().all(|byte| byte.is_ascii_uppercase());
        if text.is_empty() || text.len() > 6 || !(lower || upper) {
            return None;
        }
        // Bijective base 26: A = 0, Z = 25, AA = 26, AB = 27, …
        let first = text.bytes().fold(0u64, |value, byte| {
            value * 26 + u64::from(byte.to_ascii_uppercase() - b'A') + 1
        }) - 1;
        Some(Self::Letters { first, lower })
    }

    pub(super) fn nth(&self, offset: u64, measure_number: u32) -> String {
        match self {
            Self::MeasureNumber => measure_number.to_string(),
            Self::Number(first) => (first + offset).to_string(),
            Self::Letters { first, lower } => {
                let mut value = first + offset + 1;
                let mut letters = Vec::new();
                while value > 0 {
                    value -= 1;
                    letters.push(b'A' + (value % 26) as u8);
                    value /= 26;
                }
                letters.reverse();
                let text = String::from_utf8(letters).unwrap_or_default();
                if *lower {
                    text.to_ascii_lowercase()
                } else {
                    text
                }
            }
        }
    }
}

pub(super) fn apply_resequence_rehearsal_marks(
    cmd: &ResequenceRehearsalMarksCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let (start, end) = score_measure_range(score, cmd.start_measure, cmd.end_measure)?;
    let reference = &score.parts[0].staves[0].measures;
    let marks: Vec<(usize, u32)> = (start..end)
        .filter(|&index| {
            reference[index]
                .rehearsal
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
        })
        .map(|index| (index, reference[index].number))
        .collect();
    let Some(&(first_index, first_number)) = marks.first() else {
        return Ok(());
    };
    let first_text = reference[first_index]
        .rehearsal
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_string();
    let sequence = RehearsalSequence::detect(&first_text, first_number).ok_or_else(|| {
        Error::InvalidCommand(format!(
            "rehearsal mark '{first_text}' does not start a letter or number sequence"
        ))
    })?;
    for (offset, (index, number)) in marks.into_iter().enumerate() {
        let text = sequence.nth(offset as u64, number);
        for_each_measure_at(score, index, |measure| {
            measure.rehearsal = Some(text.clone());
        });
    }
    Ok(())
}

pub(super) fn apply_system_break_interval(
    cmd: &SetSystemBreakIntervalCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let (start, end) = score_measure_range(score, cmd.start_measure, cmd.end_measure)?;
    let last_measure = score.parts[0].staves[0].measures.len() - 1;
    let interval = usize::try_from(cmd.interval).unwrap_or(usize::MAX);
    for index in start..end {
        let value = interval > 0 && index < last_measure && (index - start + 1) % interval == 0;
        for_each_measure_at(score, index, |measure| measure.system_break = value);
    }
    Ok(())
}

/// A trailing measure is empty when it only carries plain rests and no measure-level content.
/// Only the right barline may differ, so a final barline does not keep an empty measure alive.
pub(super) fn is_empty_trailing_measure(measure: &Measure) -> bool {
    let strip = |value: serde_json::Value| -> serde_json::Value {
        let mut value = value;
        if let Some(object) = value.as_object_mut() {
            for field in ["number", "voices", "source_voice_numbers", "barline_right"] {
                object.remove(field);
            }
        }
        value
    };
    let (Ok(actual), Ok(blank)) = (
        serde_json::to_value(measure),
        serde_json::to_value(Measure::empty(4, 4)),
    ) else {
        return false;
    };
    if strip(actual) != strip(blank) {
        return false;
    }
    measure.voices.iter().flatten().all(|note| {
        if !note.is_rest {
            return false;
        }
        let mut plain = Note::rest(note.duration.clone());
        plain.dot_count = note.dot_count;
        plain.tuplet = note.tuplet.clone();
        plain.id = note.id.clone();
        matches!(
            (serde_json::to_value(note), serde_json::to_value(&plain)),
            (Ok(actual), Ok(plain)) if actual == plain
        )
    })
}

pub(super) fn apply_remove_trailing_empty_measures(score: &mut Score) -> Result<(), Error> {
    let count = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map_or(0, |staff| staff.measures.len());
    let mut keep = count;
    while keep > 1
        && score.parts.iter().all(|part| {
            part.staves.iter().all(|staff| {
                staff
                    .measures
                    .get(keep - 1)
                    .is_some_and(is_empty_trailing_measure)
            })
        })
    {
        keep -= 1;
    }
    if keep == count {
        return Ok(());
    }
    let final_barline = score.parts.iter().any(|part| {
        part.staves.iter().any(|staff| {
            staff
                .measures
                .last()
                .is_some_and(|measure| matches!(measure.barline_right, Barline::Final))
        })
    });
    for index in (keep..count).rev() {
        apply_delete_measure(
            &DeleteMeasureCmd {
                measure_index: index,
            },
            score,
        )?;
    }
    if final_barline {
        for_each_measure_at(score, keep - 1, |measure| {
            if matches!(measure.barline_right, Barline::Normal) {
                measure.barline_right = Barline::Final;
            }
        });
    }
    Ok(())
}

pub(super) fn apply_delete_measure(cmd: &DeleteMeasureCmd, score: &mut Score) -> Result<(), Error> {
    for part in &mut score.parts {
        for staff in &mut part.staves {
            if cmd.measure_index < staff.measures.len() {
                staff.measures.remove(cmd.measure_index);
                for (i, m) in staff.measures.iter_mut().enumerate() {
                    m.number = i as u32 + 1;
                }
            }
        }
    }
    remap_spanners(score, |address| {
        if address.measure == cmd.measure_index {
            None
        } else if address.measure > cmd.measure_index {
            let mut shifted = address.clone();
            shifted.measure -= 1;
            Some(shifted)
        } else {
            Some(address.clone())
        }
    });
    Ok(())
}

pub(super) fn apply_add_hairpin(cmd: &AddHairpinCmd, score: &mut Score) -> Result<(), Error> {
    let voice = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?
        .measures
        .get_mut(cmd.measure_index)
        .ok_or(Error::MeasureNotFound(cmd.measure_index))?
        .voices
        .get_mut(cmd.voice)
        .ok_or(Error::VoiceOutOfRange(cmd.voice))?;
    if cmd.start_note_idx >= voice.len() {
        return Err(Error::NoteNotFound(cmd.start_note_idx));
    }
    if cmd.end_note_idx >= voice.len() {
        return Err(Error::NoteNotFound(cmd.end_note_idx));
    }
    if cmd.start_note_idx >= cmd.end_note_idx {
        return Err(Error::InvalidCommand(
            "start_note_idx must be less than end_note_idx".into(),
        ));
    }
    for note in voice
        .iter_mut()
        .take(cmd.end_note_idx + 1)
        .skip(cmd.start_note_idx)
    {
        note.hairpin_start = None;
        note.hairpin_above = None;
        note.hairpin_end = false;
    }
    voice[cmd.start_note_idx].hairpin_start = Some(cmd.kind);
    voice[cmd.end_note_idx].hairpin_end = true;
    Ok(())
}

pub(super) fn apply_add_pedal(cmd: &AddPedalCmd, score: &mut Score) -> Result<(), Error> {
    let voice = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?
        .measures
        .get_mut(cmd.measure_index)
        .ok_or(Error::MeasureNotFound(cmd.measure_index))?
        .voices
        .get_mut(cmd.voice)
        .ok_or(Error::VoiceOutOfRange(cmd.voice))?;
    if cmd.start_note_idx >= voice.len() {
        return Err(Error::NoteNotFound(cmd.start_note_idx));
    }
    if cmd.end_note_idx >= voice.len() {
        return Err(Error::NoteNotFound(cmd.end_note_idx));
    }
    if cmd.start_note_idx >= cmd.end_note_idx {
        return Err(Error::InvalidCommand(
            "start_note_idx must be less than end_note_idx".into(),
        ));
    }
    for note in voice
        .iter_mut()
        .take(cmd.end_note_idx + 1)
        .skip(cmd.start_note_idx)
    {
        note.pedal_start = false;
        note.pedal_end = false;
    }
    voice[cmd.start_note_idx].pedal_start = true;
    voice[cmd.end_note_idx].pedal_end = true;
    Ok(())
}

pub(super) fn apply_toggle_tie(cmd: &ToggleTieCmd, score: &mut Score) -> Result<(), Error> {
    let current_tie_start = {
        let v = score
            .parts
            .get(cmd.part_index)
            .ok_or(Error::PartNotFound(cmd.part_index))?
            .staves
            .get(cmd.staff_index)
            .ok_or(Error::StaffNotFound(cmd.staff_index))?
            .measures
            .get(cmd.measure_index)
            .ok_or(Error::MeasureNotFound(cmd.measure_index))?
            .voices
            .get(cmd.voice)
            .ok_or(Error::VoiceOutOfRange(cmd.voice))?;
        v.get(cmd.note_index)
            .ok_or(Error::NoteNotFound(cmd.note_index))?
            .tie_start
    };
    let voice_len = score.parts[cmd.part_index].staves[cmd.staff_index].measures[cmd.measure_index]
        .voices[cmd.voice]
        .len();
    let total_measures = score.parts[cmd.part_index].staves[cmd.staff_index]
        .measures
        .len();

    let new_tie = !current_tie_start;
    score.parts[cmd.part_index].staves[cmd.staff_index].measures[cmd.measure_index].voices
        [cmd.voice][cmd.note_index]
        .tie_start = new_tie;

    if cmd.note_index + 1 < voice_len {
        score.parts[cmd.part_index].staves[cmd.staff_index].measures[cmd.measure_index].voices
            [cmd.voice][cmd.note_index + 1]
            .tie_end = new_tie;
    } else {
        let next_mi = cmd.measure_index + 1;
        if next_mi < total_measures {
            let next_voice = &mut score.parts[cmd.part_index].staves[cmd.staff_index].measures
                [next_mi]
                .voices[cmd.voice];
            if let Some(n) = next_voice.get_mut(0) {
                n.tie_end = new_tie;
            }
        }
    }
    Ok(())
}

pub(super) fn apply_set_dynamic(cmd: &SetDynamicCmd, score: &mut Score) -> Result<(), Error> {
    get_note_mut(
        score,
        cmd.part_index,
        cmd.staff_index,
        cmd.measure_index,
        cmd.voice,
        cmd.note_index,
    )?
    .dynamic = cmd.dynamic;
    Ok(())
}

pub(super) fn apply_toggle_articulation(
    cmd: &ToggleArticulationCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let note = get_note_mut(
        score,
        cmd.part_index,
        cmd.staff_index,
        cmd.measure_index,
        cmd.voice,
        cmd.note_index,
    )?;
    if let Some(pos) = note
        .articulations
        .iter()
        .position(|a| a == &cmd.articulation)
    {
        note.articulations.remove(pos);
        note.hidden_articulations.retain_mut(|index| {
            if *index == pos {
                return false;
            }
            if *index > pos {
                *index -= 1;
            }
            true
        });
    } else {
        note.articulations.push(cmd.articulation.clone());
    }
    Ok(())
}

pub(super) fn apply_set_time_signature(
    cmd: &SetTimeSignatureCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if cmd.numerator == 0 || cmd.denominator == 0 {
        return Err(Error::InvalidCommand(
            "time signature numerator and denominator must be > 0".into(),
        ));
    }
    if ![1u8, 2, 4, 8, 16, 32].contains(&cmd.denominator) {
        return Err(Error::InvalidCommand(format!(
            "invalid time signature denominator: {}",
            cmd.denominator
        )));
    }
    score.settings.time_signature = TimeSignature {
        numerator: cmd.numerator,
        denominator: cmd.denominator,
    };
    let max_beats = score.settings.time_signature.total_beats();
    for part in &mut score.parts {
        for staff in &mut part.staves {
            for measure in &mut staff.measures {
                // A pickup or irregular bar keeps its authored length.
                let beats = measure
                    .actual_length
                    .and_then(|length| length.beats())
                    .unwrap_or(max_beats);
                for voice in &mut measure.voices {
                    trim_voice_to_measure(voice, beats);
                    pad_voice_to_measure(voice, beats);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn apply_set_barline(cmd: &SetBarlineCmd, score: &mut Score) -> Result<(), Error> {
    for part in &mut score.parts {
        for staff in &mut part.staves {
            let measure = staff
                .measures
                .get_mut(cmd.measure_index)
                .ok_or(Error::MeasureNotFound(cmd.measure_index))?;
            match cmd.side.as_str() {
                "left" => measure.barline_left = cmd.barline.clone(),
                "right" => measure.barline_right = cmd.barline.clone(),
                _ => {
                    return Err(Error::InvalidCommand(format!(
                        "invalid barline side: '{}'",
                        cmd.side
                    )));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn apply_add_part(cmd: &AddPartCmd, score: &mut Score) -> Result<(), Error> {
    if cmd.clefs.is_empty() {
        return Err(Error::InvalidCommand(
            "AddPart requires at least one clef".into(),
        ));
    }
    let measure_count = score.measure_count();
    let ts = score.settings.time_signature.clone();
    let mut part = Part::new(&cmd.name, &cmd.short_name);
    part.midi_channel = cmd.midi_channel.min(15);
    part.midi_program = cmd.midi_program;
    for clef_str in &cmd.clefs {
        let clef = Clef::from_name(clef_str).unwrap_or(Clef::Treble);
        let mut staff = Staff::new(clef);
        for i in 0..measure_count {
            let mut m = Measure::empty(ts.numerator, ts.denominator);
            m.number = i as u32 + 1;
            staff.measures.push(m);
        }
        part.staves.push(staff);
    }
    score.parts.push(part);
    Ok(())
}

pub(super) fn apply_set_clef(cmd: &SetClefCmd, score: &mut Score) -> Result<(), Error> {
    score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?
        .clef = cmd.clef.clone();
    Ok(())
}

pub(super) fn apply_set_part_name(cmd: &SetPartNameCmd, score: &mut Score) -> Result<(), Error> {
    let part = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?;
    part.name = cmd.name.clone();
    part.short_name = cmd.short_name.clone();
    Ok(())
}

pub(super) fn apply_delete_part(cmd: &DeletePartCmd, score: &mut Score) -> Result<(), Error> {
    if cmd.part_index >= score.parts.len() {
        return Err(Error::PartNotFound(cmd.part_index));
    }
    score.parts.remove(cmd.part_index);
    remap_spanners(score, |address| {
        if address.part == cmd.part_index {
            None
        } else if address.part > cmd.part_index {
            let mut shifted = address.clone();
            shifted.part -= 1;
            Some(shifted)
        } else {
            Some(address.clone())
        }
    });
    Ok(())
}

pub(super) fn apply_reorder_parts(cmd: &ReorderPartsCmd, score: &mut Score) -> Result<(), Error> {
    let count = score.parts.len();
    if cmd.order.len() != count {
        return Err(Error::InvalidCommand(format!(
            "part order must contain exactly {count} entries"
        )));
    }
    let mut old_to_new = vec![usize::MAX; count];
    for (new_index, &old_index) in cmd.order.iter().enumerate() {
        if old_index >= count {
            return Err(Error::PartNotFound(old_index));
        }
        if std::mem::replace(&mut old_to_new[old_index], new_index) != usize::MAX {
            return Err(Error::InvalidCommand(format!(
                "part order contains duplicate index {old_index}"
            )));
        }
    }
    for view in &score.views {
        for &part in &view.parts {
            if part >= count {
                return Err(Error::PartNotFound(part));
            }
        }
        for override_ in &view.staff_kind_overrides {
            if override_.staff.part >= count {
                return Err(Error::PartNotFound(override_.staff.part));
            }
        }
    }
    for spanner in &score.spanners {
        for address in [&spanner.start, &spanner.end] {
            if address.part >= count {
                return Err(Error::PartNotFound(address.part));
            }
        }
    }
    for group in &score.part_groups {
        if group.first_part > group.last_part || group.last_part >= count {
            return Err(Error::InvalidCommand(
                "part group references an invalid part range".into(),
            ));
        }
        let mut remapped: Vec<_> = (group.first_part..=group.last_part)
            .map(|part| old_to_new[part])
            .collect();
        remapped.sort_unstable();
        if remapped
            .windows(2)
            .any(|pair| pair[1] != pair[0].saturating_add(1))
        {
            return Err(Error::InvalidCommand(
                "part order would split an existing part group".into(),
            ));
        }
    }

    let existing = std::mem::take(&mut score.parts);
    score.parts = cmd
        .order
        .iter()
        .map(|&old_index| existing[old_index].clone())
        .collect();
    for view in &mut score.views {
        for part in &mut view.parts {
            *part = old_to_new[*part];
        }
        for override_ in &mut view.staff_kind_overrides {
            override_.staff.part = old_to_new[override_.staff.part];
        }
    }
    for group in &mut score.part_groups {
        group.first_part = old_to_new[group.first_part];
        group.last_part = old_to_new[group.last_part];
        if group.first_part > group.last_part {
            std::mem::swap(&mut group.first_part, &mut group.last_part);
        }
    }
    remap_spanners(score, |address| {
        let mut remapped = address.clone();
        remapped.part = old_to_new[address.part];
        Some(remapped)
    });
    Ok(())
}
