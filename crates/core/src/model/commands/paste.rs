use super::*;

pub(super) fn apply_paste_score_fragment(
    cmd: &PasteScoreFragmentCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if !(MIN_SUPPORTED_SCORE_FRAGMENT_CONTRACT_VERSION..=SCORE_FRAGMENT_CONTRACT_VERSION)
        .contains(&cmd.fragment.contract_version)
    {
        return Err(Error::InvalidCommand(format!(
            "unsupported score fragment contract version {}",
            cmd.fragment.contract_version
        )));
    }
    if cmd.fragment.voices.is_empty() {
        return Err(Error::InvalidCommand(
            "cannot paste an empty score fragment".into(),
        ));
    }

    // Resolve every target before mutating the score. CommandStack then also
    // validates the complete candidate before adding history, preserving
    // score/history atomicity for invalid destinations.
    let mut lanes = BTreeSet::new();
    let mut replaced = BTreeSet::new();
    for lane in &cmd.fragment.voices {
        let part_index = cmd
            .target
            .part
            .checked_add(lane.relative_part)
            .ok_or_else(|| Error::InvalidCommand("fragment part target overflows".into()))?;
        let staff_index = cmd
            .target
            .staff
            .checked_add(lane.relative_staff)
            .ok_or_else(|| Error::InvalidCommand("fragment staff target overflows".into()))?;
        let voice_index = cmd
            .target
            .voice
            .checked_add(lane.relative_voice)
            .ok_or_else(|| Error::InvalidCommand("fragment voice target overflows".into()))?;
        if voice_index >= 4 {
            return Err(Error::VoiceOutOfRange(voice_index));
        }
        let staff = score
            .parts
            .get(part_index)
            .ok_or(Error::PartNotFound(part_index))?
            .staves
            .get(staff_index)
            .ok_or(Error::StaffNotFound(staff_index))?;
        if !lanes.insert((part_index, staff_index, voice_index)) {
            return Err(Error::InvalidCommand(
                "fragment contains duplicate destination voice lanes".into(),
            ));
        }
        for measure in &lane.measures {
            let measure_index = cmd
                .target
                .measure
                .checked_add(measure.relative_measure)
                .ok_or_else(|| Error::InvalidCommand("fragment measure target overflows".into()))?;
            if measure_index >= staff.measures.len() {
                return Err(Error::MeasureNotFound(measure_index));
            }
            if !measure.cross_staff_targets.is_empty()
                && measure.cross_staff_targets.len() != measure.notes.len()
            {
                return Err(Error::InvalidCommand(
                    "fragment cross-staff targets do not match note count".into(),
                ));
            }
            if cmd.policy == ScoreFragmentPastePolicy::Merge
                && !measure.notes.is_empty()
                && staff.measures[measure_index].voices[voice_index]
                    .iter()
                    .any(|note| !note.is_rest)
            {
                return Err(Error::InvalidCommand(
                    "fragment merge would overwrite a sounding destination lane".into(),
                ));
            }
            if cmd.policy == ScoreFragmentPastePolicy::Merge
                && measure.attributes.present
                && measure.attributes
                    != super::super::fragment::ScoreFragmentMeasureAttributes::from_measure(
                        &staff.measures[measure_index],
                    )
            {
                return Err(Error::InvalidCommand(
                    "fragment merge would overwrite destination measure attributes".into(),
                ));
            }
            for cross_staff in measure.cross_staff_targets.iter().flatten() {
                let target_staff = staff_index as i64 + cross_staff.staff_offset;
                if target_staff < 0
                    || score.parts[part_index]
                        .staves
                        .get(target_staff as usize)
                        .is_none()
                {
                    return Err(Error::InvalidCommand(
                        "fragment cross-staff target is outside destination part".into(),
                    ));
                }
                if cross_staff.target_voice.is_some_and(|voice| voice >= 4) {
                    return Err(Error::InvalidCommand(
                        "fragment cross-staff target voice is outside editable range".into(),
                    ));
                }
            }
            replaced.insert((part_index, staff_index, measure_index, voice_index));
        }
    }

    // Replacing a lane invalidates its former typed-span endpoints. Remove
    // those spans explicitly rather than allowing legacy endpoint flags to
    // leave dangling canonical addresses.
    score.spanners.retain(|spanner| {
        !replaced.contains(&(
            spanner.start.part,
            spanner.start.staff,
            spanner.start.measure,
            spanner.start.voice,
        )) && !replaced.contains(&(
            spanner.end.part,
            spanner.end.staff,
            spanner.end.measure,
            spanner.end.voice,
        ))
    });
    for lane in &cmd.fragment.voices {
        let part_index = cmd.target.part + lane.relative_part;
        let staff_index = cmd.target.staff + lane.relative_staff;
        let voice_index = cmd.target.voice + lane.relative_voice;
        let staff = &mut score.parts[part_index].staves[staff_index];
        for measure in &lane.measures {
            let measure_index = cmd.target.measure + measure.relative_measure;
            let target = &mut staff.measures[measure_index];
            if cmd.policy == ScoreFragmentPastePolicy::Merge && measure.notes.is_empty() {
                continue;
            }
            let mut notes = measure.notes.clone();
            for note in &mut notes {
                note.id = Uuid::new_v4().to_string();
            }
            if !measure.cross_staff_targets.is_empty() {
                for (note, cross_staff) in notes.iter_mut().zip(&measure.cross_staff_targets) {
                    note.cross_staff = cross_staff.as_ref().map(|cross_staff| CrossStaff {
                        target_staff: (staff_index as i64 + cross_staff.staff_offset) as usize,
                        target_voice: cross_staff.target_voice,
                    });
                }
            }
            target.voices[voice_index] = notes;
            target.source_voice_numbers[voice_index] = measure.source_voice_number;
            if cmd.policy == ScoreFragmentPastePolicy::Replace {
                measure.attributes.apply_to_measure(target);
            }
        }
    }

    let mut used_spanner_ids = score
        .spanners
        .iter()
        .map(|spanner| spanner.id.clone())
        .collect::<BTreeSet<_>>();
    for source in &cmd.fragment.spanners {
        let mut copied = source.clone();
        copied.start = fragment_destination_address(&cmd.target, &source.start)?;
        copied.end = fragment_destination_address(&cmd.target, &source.end)?;
        if note_at(score, &copied.start).is_none() {
            return Err(Error::NoteNotFound(copied.start.note));
        }
        if note_at(score, &copied.end).is_none() {
            return Err(Error::NoteNotFound(copied.end.note));
        }
        copied.id = unique_fragment_spanner_id(&used_spanner_ids, &source.id);
        used_spanner_ids.insert(copied.id.clone());
        score.spanners.push(copied);
    }
    Ok(())
}

pub(super) fn fragment_destination_address(
    target: &NoteAddr,
    relative: &NoteAddr,
) -> Result<NoteAddr, Error> {
    Ok(NoteAddr {
        part: target
            .part
            .checked_add(relative.part)
            .ok_or_else(|| Error::InvalidCommand("fragment part target overflows".into()))?,
        staff: target
            .staff
            .checked_add(relative.staff)
            .ok_or_else(|| Error::InvalidCommand("fragment staff target overflows".into()))?,
        measure: target
            .measure
            .checked_add(relative.measure)
            .ok_or_else(|| Error::InvalidCommand("fragment measure target overflows".into()))?,
        voice: target
            .voice
            .checked_add(relative.voice)
            .ok_or_else(|| Error::InvalidCommand("fragment voice target overflows".into()))?,
        note: relative.note,
    })
}

pub(super) fn unique_fragment_spanner_id(used: &BTreeSet<String>, source_id: &str) -> String {
    let base = format!("{source_id}-copy");
    if !used.contains(&base) {
        return base;
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base}-{suffix}");
        if !used.contains(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

pub(super) fn apply_toggle_slur(cmd: &ToggleSlurCmd, score: &mut Score) -> Result<(), Error> {
    let new_start = !{
        score
            .parts
            .get(cmd.start.part)
            .ok_or(Error::PartNotFound(cmd.start.part))?
            .staves
            .get(cmd.start.staff)
            .ok_or(Error::StaffNotFound(cmd.start.staff))?
            .measures
            .get(cmd.start.measure)
            .ok_or(Error::MeasureNotFound(cmd.start.measure))?
            .voices
            .get(cmd.start.voice)
            .ok_or(Error::VoiceOutOfRange(cmd.start.voice))?
            .get(cmd.start.note)
            .ok_or(Error::NoteNotFound(cmd.start.note))?
            .slur_start
    };
    let new_end = !{
        score
            .parts
            .get(cmd.end.part)
            .ok_or(Error::PartNotFound(cmd.end.part))?
            .staves
            .get(cmd.end.staff)
            .ok_or(Error::StaffNotFound(cmd.end.staff))?
            .measures
            .get(cmd.end.measure)
            .ok_or(Error::MeasureNotFound(cmd.end.measure))?
            .voices
            .get(cmd.end.voice)
            .ok_or(Error::VoiceOutOfRange(cmd.end.voice))?
            .get(cmd.end.note)
            .ok_or(Error::NoteNotFound(cmd.end.note))?
            .slur_end
    };
    score.parts[cmd.start.part].staves[cmd.start.staff].measures[cmd.start.measure].voices
        [cmd.start.voice][cmd.start.note]
        .slur_start = new_start;
    score.parts[cmd.end.part].staves[cmd.end.staff].measures[cmd.end.measure].voices
        [cmd.end.voice][cmd.end.note]
        .slur_end = new_end;
    Ok(())
}

pub(super) fn apply_toggle_trill_line(
    cmd: &ToggleTrillLineCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let new_start = !{
        score
            .parts
            .get(cmd.start.part)
            .ok_or(Error::PartNotFound(cmd.start.part))?
            .staves
            .get(cmd.start.staff)
            .ok_or(Error::StaffNotFound(cmd.start.staff))?
            .measures
            .get(cmd.start.measure)
            .ok_or(Error::MeasureNotFound(cmd.start.measure))?
            .voices
            .get(cmd.start.voice)
            .ok_or(Error::VoiceOutOfRange(cmd.start.voice))?
            .get(cmd.start.note)
            .ok_or(Error::NoteNotFound(cmd.start.note))?
            .trill_line_start
    };
    let new_end = !{
        score
            .parts
            .get(cmd.end.part)
            .ok_or(Error::PartNotFound(cmd.end.part))?
            .staves
            .get(cmd.end.staff)
            .ok_or(Error::StaffNotFound(cmd.end.staff))?
            .measures
            .get(cmd.end.measure)
            .ok_or(Error::MeasureNotFound(cmd.end.measure))?
            .voices
            .get(cmd.end.voice)
            .ok_or(Error::VoiceOutOfRange(cmd.end.voice))?
            .get(cmd.end.note)
            .ok_or(Error::NoteNotFound(cmd.end.note))?
            .trill_line_end
    };
    score.parts[cmd.start.part].staves[cmd.start.staff].measures[cmd.start.measure].voices
        [cmd.start.voice][cmd.start.note]
        .trill_line_start = new_start;
    score.parts[cmd.end.part].staves[cmd.end.staff].measures[cmd.end.measure].voices
        [cmd.end.voice][cmd.end.note]
        .trill_line_end = new_end;
    Ok(())
}

pub(super) fn apply_add_staff(cmd: &AddStaffCmd, score: &mut Score) -> Result<(), Error> {
    let ts = score.settings.time_signature.clone();
    let measure_count = score
        .parts
        .get(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .first()
        .map_or(0, |s| s.measures.len());
    let mut staff = Staff::new(cmd.clef.clone());
    for i in 0..measure_count {
        let mut m = Measure::empty(ts.numerator, ts.denominator);
        m.number = i as u32 + 1;
        staff.measures.push(m);
    }
    score.parts[cmd.part_index].staves.push(staff);
    Ok(())
}

pub(super) fn apply_delete_staff(cmd: &DeleteStaffCmd, score: &mut Score) -> Result<(), Error> {
    let part = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?;
    if part.staves.len() <= 1 {
        return Err(Error::CannotDeleteLastStaff);
    }
    if cmd.staff_index >= part.staves.len() {
        return Err(Error::StaffNotFound(cmd.staff_index));
    }
    part.staves.remove(cmd.staff_index);
    remap_spanners(score, |address| {
        if address.part != cmd.part_index {
            Some(address.clone())
        } else if address.staff == cmd.staff_index {
            None
        } else if address.staff > cmd.staff_index {
            let mut shifted = address.clone();
            shifted.staff -= 1;
            Some(shifted)
        } else {
            Some(address.clone())
        }
    });
    Ok(())
}

/// Returns true when an address refers to the given canonical voice.
pub(super) fn same_voice(
    address: &NoteAddr,
    part: usize,
    staff: usize,
    measure: usize,
    voice: usize,
) -> bool {
    address.part == part
        && address.staff == staff
        && address.measure == measure
        && address.voice == voice
}

pub(super) fn trim_voice_to_measure(voice: &mut Vec<Note>, max_beats: f64) {
    // A lone plain whole rest is a measure rest and already fills any measure.
    if matches!(voice.as_slice(), [only] if only.is_plain_whole_rest()) {
        return;
    }
    let mut total = 0.0f64;
    let mut cutoff = voice.len();
    for (i, n) in voice.iter().enumerate() {
        total += n.beats();
        if total > max_beats + 1e-9 {
            cutoff = i;
            break;
        }
    }
    voice.truncate(cutoff);
    pad_voice_to_measure(voice, max_beats);
}

pub(super) fn pad_voice_to_measure(voice: &mut Vec<Note>, max_beats: f64) {
    let mut used = crate::voice_duration_beats(voice, max_beats);
    while max_beats - used > 1e-9 {
        let remaining = max_beats - used;
        let rest = Note::rest(Duration::whole_filling_beats(remaining));
        used += rest.beats();
        voice.push(rest);
    }
}
