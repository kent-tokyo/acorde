use super::*;

pub(super) fn apply_set_metadata(cmd: &SetMetadataCmd, score: &mut Score) -> Result<(), Error> {
    if let Some(v) = &cmd.title {
        score.metadata.title = v.clone();
    }
    if let Some(v) = &cmd.composer {
        score.metadata.composer = v.clone();
    }
    if let Some(v) = &cmd.lyricist {
        score.metadata.lyricist = v.clone();
    }
    if let Some(v) = &cmd.copyright {
        score.metadata.copyright = v.clone();
    }
    if let Some(v) = &cmd.work_number {
        score.metadata.work_number = v.clone();
    }
    if let Some(v) = &cmd.movement_title {
        score.metadata.movement_title = v.clone();
    }
    if let Some(v) = &cmd.print_title {
        score.metadata.print_title = v.clone();
    }
    if let Some(v) = &cmd.print_subtitle {
        score.metadata.print_subtitle = v.clone();
    }
    Ok(())
}

pub(super) fn apply_set_midi_instrument(
    cmd: &SetMidiInstrumentCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let part = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?;
    part.midi_channel = cmd.midi_channel.min(15);
    part.midi_program = cmd.midi_program;
    Ok(())
}

pub(super) fn apply_set_percussion_kit(
    cmd: &SetPercussionKitCmd,
    score: &mut Score,
) -> Result<(), Error> {
    validate_percussion_kit(&cmd.instruments)?;
    let part = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?;
    part.percussion_instruments = cmd.instruments.clone();
    Ok(())
}

pub(super) fn apply_set_instrument_definition(
    cmd: &SetInstrumentDefinitionCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if let Some(definition) = &cmd.definition {
        validate_instrument_definition(definition)?;
    }
    let part = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?;
    part.instrument = cmd.definition.clone();
    Ok(())
}

pub(super) fn apply_set_measure_instrument_change(
    cmd: &SetMeasureInstrumentChangeCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if let Some(definition) = &cmd.definition {
        validate_instrument_definition(definition)?;
    }
    score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?
        .measures
        .get_mut(cmd.measure_index)
        .ok_or(Error::MeasureNotFound(cmd.measure_index))?
        .instrument_change = cmd.definition.clone();
    Ok(())
}

pub(super) fn apply_set_measure_tablature_change(
    cmd: &SetMeasureTablatureChangeCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let staff = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?;
    let base = staff.tablature.as_ref().ok_or_else(|| {
        Error::InvalidCommand("tablature change requires a staff tablature configuration".into())
    })?;
    if let Some(config) = &cmd.config {
        validate_tablature_config(config)?;
        if config.lines != base.lines {
            return Err(Error::InvalidCommand(format!(
                "tablature change line count {} must match staff line count {}",
                config.lines, base.lines
            )));
        }
    }
    staff
        .measures
        .get_mut(cmd.measure_index)
        .ok_or(Error::MeasureNotFound(cmd.measure_index))?
        .tablature_change = cmd.config.clone();
    Ok(())
}

pub(super) fn apply_set_mid_measure_clefs(
    cmd: &SetMidMeasureClefsCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let time_signature = score
        .parts
        .get(cmd.part_index)
        .and_then(|part| part.staves.get(cmd.staff_index))
        .map_or_else(
            || score.settings.time_signature.clone(),
            |staff| {
                staff
                    .meter_at(cmd.measure_index, &score.settings.time_signature)
                    .clone()
            },
        );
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
    let length = measure.duration_beats(&time_signature);
    let mut previous = 0.0;
    for change in &cmd.clefs {
        match change.offset.beats() {
            Some(offset) if offset > previous + 1e-9 && offset < length - 1e-9 => {
                previous = offset;
            }
            _ => {
                return Err(Error::InvalidCommand(
                    "mid-measure clefs must lie strictly inside the measure in increasing order"
                        .into(),
                ));
            }
        }
    }
    measure.mid_clefs = cmd.clefs.clone();
    Ok(())
}

pub(super) fn validate_tablature_config(config: &TablatureConfig) -> Result<(), Error> {
    if !(1..=64).contains(&config.lines) {
        return Err(Error::InvalidCommand(format!(
            "tablature line count {} is outside 1..=64",
            config.lines
        )));
    }
    if config.tuning_midi.len() > usize::from(config.lines) {
        return Err(Error::InvalidCommand(format!(
            "tablature has {} tunings for {} lines",
            config.tuning_midi.len(),
            config.lines
        )));
    }
    if let Some(midi) = config
        .tuning_midi
        .iter()
        .copied()
        .find(|midi| !(0..=127).contains(midi))
    {
        return Err(Error::InvalidCommand(format!(
            "tablature tuning MIDI {midi} is outside 0..=127"
        )));
    }
    Ok(())
}

pub(super) fn validate_percussion_kit(instruments: &[PercussionInstrument]) -> Result<(), Error> {
    let mut ids = std::collections::HashSet::new();
    for instrument in instruments {
        if instrument.id.trim().is_empty() {
            return Err(Error::InvalidCommand(
                "percussion instrument id must not be empty".into(),
            ));
        }
        if !ids.insert(instrument.id.as_str()) {
            return Err(Error::InvalidCommand(format!(
                "percussion instrument id '{}' is duplicated",
                instrument.id
            )));
        }
        if let Some(position) = instrument.staff_position
            && !(-32..=32).contains(&position)
        {
            return Err(Error::InvalidCommand(format!(
                "percussion staff position {position} is outside -32..=32"
            )));
        }
        if let Some(voice) = instrument.preferred_voice
            && !(1..=4).contains(&voice)
        {
            return Err(Error::InvalidCommand(format!(
                "percussion preferred voice {voice} is outside 1..=4"
            )));
        }
        if instrument
            .techniques
            .iter()
            .any(|technique| technique.trim().is_empty() || technique.len() > 128)
        {
            return Err(Error::InvalidCommand(
                "percussion techniques must be non-empty and at most 128 bytes".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_instrument_definition(
    definition: &InstrumentDefinition,
) -> Result<(), Error> {
    if definition.id.trim().is_empty() {
        return Err(Error::InvalidCommand(
            "instrument definition id must not be empty".into(),
        ));
    }
    if !(1..=64).contains(&definition.staff_count) {
        return Err(Error::InvalidCommand(format!(
            "instrument staff count {} is outside 1..=64",
            definition.staff_count
        )));
    }
    if definition.midi_channel > 15 {
        return Err(Error::InvalidCommand(format!(
            "instrument MIDI channel {} is outside 0..=15",
            definition.midi_channel
        )));
    }
    for (name, range) in [
        ("written", definition.written_range),
        ("sounding", definition.sounding_range),
    ] {
        if let Some(InstrumentRange { lowest, highest }) = range
            && lowest > highest
        {
            return Err(Error::InvalidCommand(format!(
                "instrument {name} range has lowest MIDI note {lowest} above highest {highest}"
            )));
        }
    }
    Ok(())
}

pub(super) fn apply_upsert_score_view(
    cmd: &UpsertScoreViewCmd,
    score: &mut Score,
) -> Result<(), Error> {
    validate_score_view(&cmd.view, score)?;
    if let Some(index) = score.views.iter().position(|view| view.id == cmd.view.id) {
        score.views[index] = cmd.view.clone();
    } else {
        score.views.push(cmd.view.clone());
    }
    Ok(())
}

pub(super) fn apply_remove_score_view(
    cmd: &RemoveScoreViewCmd,
    score: &mut Score,
) -> Result<(), Error> {
    let index = score
        .views
        .iter()
        .position(|view| view.id == cmd.id)
        .ok_or_else(|| Error::InvalidCommand(format!("score view '{}' does not exist", cmd.id)))?;
    score.views.remove(index);
    Ok(())
}

pub(super) fn validate_score_view(view: &ScoreView, score: &Score) -> Result<(), Error> {
    if view.id.trim().is_empty() || view.name.trim().is_empty() {
        return Err(Error::InvalidCommand(
            "score view id and name must not be empty".into(),
        ));
    }
    if view.parts.is_empty() {
        return Err(Error::InvalidCommand(
            "score view must select at least one part".into(),
        ));
    }
    let mut selected = vec![false; score.parts.len()];
    for &part in &view.parts {
        if part >= score.parts.len() {
            return Err(Error::PartNotFound(part));
        }
        if std::mem::replace(&mut selected[part], true) {
            return Err(Error::InvalidCommand(format!(
                "score view '{}' selects part {part} more than once",
                view.id
            )));
        }
    }
    if view.layout.measures_per_row.is_some_and(|value| value == 0) {
        return Err(Error::InvalidCommand(
            "score view measures per row must be greater than zero".into(),
        ));
    }
    if view
        .layout
        .typed_style_overrides
        .iter()
        .any(|override_| !override_.value.is_finite() || !(0.05..=64.0).contains(&override_.value))
    {
        return Err(Error::InvalidCommand(
            "score view typed style override values must be finite and within 0.05..=64".into(),
        ));
    }
    for reference in &view.layout.hidden_staves {
        let Some(part) = score.parts.get(reference.part) else {
            return Err(Error::PartNotFound(reference.part));
        };
        if reference.staff >= part.staves.len() {
            return Err(Error::StaffNotFound(reference.staff));
        }
        if !selected[reference.part] {
            return Err(Error::InvalidCommand(
                "score view cannot hide a staff outside its selected parts".into(),
            ));
        }
    }
    let mut overridden = std::collections::HashSet::new();
    for override_ in &view.staff_kind_overrides {
        let reference = override_.staff;
        let Some(part) = score.parts.get(reference.part) else {
            return Err(Error::PartNotFound(reference.part));
        };
        if reference.staff >= part.staves.len() {
            return Err(Error::StaffNotFound(reference.staff));
        }
        if !selected[reference.part] {
            return Err(Error::InvalidCommand(
                "score view cannot override a staff outside its selected parts".into(),
            ));
        }
        if !overridden.insert((reference.part, reference.staff)) {
            return Err(Error::InvalidCommand(
                "score view may override each staff kind at most once".into(),
            ));
        }
        if override_.kind == StaffKind::Tablature
            && part.staves[reference.staff].tablature.is_none()
        {
            return Err(Error::InvalidCommand(
                "tablature score view requires a tablature configuration".into(),
            ));
        }
    }
    let measure_count = score.measure_count();
    for &break_index in view
        .layout
        .system_breaks
        .iter()
        .chain(view.layout.page_breaks.iter())
    {
        if break_index >= measure_count {
            return Err(Error::InvalidCommand(format!(
                "score view break measure {break_index} is out of range"
            )));
        }
    }
    for (key, value) in &view.layout.style_overrides {
        if key.trim().is_empty() || value.len() > 4096 {
            return Err(Error::InvalidCommand(
                "score view style overrides need a non-empty key and a value of at most 4096 bytes"
                    .into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn apply_set_transpose(cmd: &SetTransposeCmd, score: &mut Score) -> Result<(), Error> {
    score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?
        .transpose_semitones = cmd.semitones;
    Ok(())
}

pub(super) fn apply_transpose_staff_region(
    cmd: &TransposeStaffRegionCmd,
    score: &mut Score,
) -> Result<(), Error> {
    *score = transpose_staff_region_checked(
        score,
        cmd.part_index,
        cmd.staff_index,
        cmd.start_measure,
        cmd.end_measure,
        cmd.semitones,
        cmd.target,
    )?;
    Ok(())
}
