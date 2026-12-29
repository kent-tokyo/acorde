use super::*;

pub(super) fn apply_exchange_voices(
    cmd: &ExchangeVoicesCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if cmd.first_voice >= 4 {
        return Err(Error::VoiceOutOfRange(cmd.first_voice));
    }
    if cmd.second_voice >= 4 {
        return Err(Error::VoiceOutOfRange(cmd.second_voice));
    }
    if cmd.first_voice == cmd.second_voice {
        return Err(Error::InvalidCommand(
            "exchange voices requires two distinct voices".into(),
        ));
    }
    let start = cmd.start_measure.min(cmd.end_measure);
    let end = cmd.start_measure.max(cmd.end_measure);
    let staff = score
        .parts
        .get_mut(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get_mut(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?;
    if end >= staff.measures.len() {
        return Err(Error::MeasureNotFound(end));
    }
    for measure in &mut staff.measures[start..=end] {
        measure.voices.swap(cmd.first_voice, cmd.second_voice);
        measure
            .source_voice_numbers
            .swap(cmd.first_voice, cmd.second_voice);
    }
    remap_spanners(score, |address| {
        if address.part != cmd.part_index
            || address.staff != cmd.staff_index
            || address.measure < start
            || address.measure > end
        {
            return Some(address.clone());
        }
        let mut remapped = address.clone();
        if address.voice == cmd.first_voice {
            remapped.voice = cmd.second_voice;
        } else if address.voice == cmd.second_voice {
            remapped.voice = cmd.first_voice;
        }
        Some(remapped)
    });
    Ok(())
}

pub(super) fn apply_move_or_copy_voice_range(
    cmd: &MoveOrCopyVoiceRangeCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if cmd.source_start.part != cmd.source_end.part
        || cmd.source_start.staff != cmd.source_end.staff
        || cmd.source_start.voice != cmd.source_end.voice
    {
        return Err(Error::InvalidCommand(
            "move or copy source endpoints must share part, staff, and voice".into(),
        ));
    }
    if cmd.source_start.voice >= 4 {
        return Err(Error::VoiceOutOfRange(cmd.source_start.voice));
    }
    let source_from = cmd.source_start.measure.min(cmd.source_end.measure);
    let source_to = cmd.source_start.measure.max(cmd.source_end.measure);
    let source_count = source_to - source_from + 1;
    let target_end = cmd
        .target
        .measure
        .checked_add(source_count - 1)
        .ok_or_else(|| Error::InvalidCommand("voice range target overflows".into()))?;
    if cmd.move_source
        && cmd.target.part == cmd.source_start.part
        && cmd.target.staff == cmd.source_start.staff
        && cmd.target.voice == cmd.source_start.voice
        && cmd.target.measure <= source_to
        && target_end >= source_from
    {
        return Err(Error::InvalidCommand(
            "moving a voice range onto itself is not supported".into(),
        ));
    }

    let fragment = extract_score_fragment(
        score,
        &[ScoreFragmentSelection {
            start: cmd.source_start.clone(),
            end: cmd.source_end.clone(),
        }],
    )?;
    apply_paste_score_fragment(
        &PasteScoreFragmentCmd {
            fragment,
            target: cmd.target.clone(),
            policy: ScoreFragmentPastePolicy::Replace,
        },
        score,
    )?;
    if !cmd.move_source {
        return Ok(());
    }

    let settings_time_signature = score.settings.time_signature.clone();
    let staff = score
        .parts
        .get_mut(cmd.source_start.part)
        .ok_or(Error::PartNotFound(cmd.source_start.part))?
        .staves
        .get_mut(cmd.source_start.staff)
        .ok_or(Error::StaffNotFound(cmd.source_start.staff))?;
    if source_to >= staff.measures.len() {
        return Err(Error::MeasureNotFound(source_to));
    }
    for measure in &mut staff.measures[source_from..=source_to] {
        let signature = measure
            .time_sig
            .as_ref()
            .unwrap_or(&settings_time_signature);
        let mut replacement = Vec::new();
        pad_voice_to_measure(&mut replacement, signature.total_beats());
        measure.voices[cmd.source_start.voice] = replacement;
        measure.source_voice_numbers[cmd.source_start.voice] = None;
    }
    prune_orphaned_spanners(score);
    Ok(())
}

pub(super) fn effective_staff_measure_beats(
    staff: &Staff,
    default_time_signature: &TimeSignature,
    measure_index: usize,
) -> Result<f64, Error> {
    let mut time_signature = default_time_signature.clone();
    for measure in staff.measures.iter().take(measure_index.saturating_add(1)) {
        if let Some(signature) = &measure.time_sig {
            time_signature = signature.clone();
        }
    }
    if staff.measures.get(measure_index).is_none() {
        return Err(Error::MeasureNotFound(measure_index));
    }
    Ok(time_signature.total_beats())
}

pub(super) fn normalized_structural_measure_range(start: usize, end: usize) -> (usize, usize) {
    (start.min(end), start.max(end))
}

pub(super) fn apply_implode_staves(cmd: &ImplodeStavesCmd, score: &mut Score) -> Result<(), Error> {
    if !(2..=4).contains(&cmd.source_staves.len()) {
        return Err(Error::InvalidCommand(
            "implode requires two to four source staves".into(),
        ));
    }
    let mut unique_staves = BTreeSet::new();
    for &staff_index in &cmd.source_staves {
        if !unique_staves.insert(staff_index) {
            return Err(Error::InvalidCommand(
                "implode source staves must be distinct".into(),
            ));
        }
    }
    if !unique_staves.contains(&cmd.target_staff) {
        return Err(Error::InvalidCommand(
            "implode target staff must be included in source staves".into(),
        ));
    }
    let (start, end) = normalized_structural_measure_range(cmd.start_measure, cmd.end_measure);
    let part = score
        .parts
        .get(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?;
    for &staff_index in &cmd.source_staves {
        if part.staves.get(staff_index).is_none() {
            return Err(Error::StaffNotFound(staff_index));
        }
    }

    // Validate all ranges before mutation.  This is intentionally stricter than
    // layout validation: a source secondary voice or a cross-staff placement
    // would otherwise need a policy that risks silently changing semantics.
    for measure_index in start..=end {
        let mut expected_beats: Option<f64> = None;
        for &staff_index in &cmd.source_staves {
            let staff = &part.staves[staff_index];
            let measure = staff
                .measures
                .get(measure_index)
                .ok_or(Error::MeasureNotFound(measure_index))?;
            let beats = effective_staff_measure_beats(
                staff,
                &score.settings.time_signature,
                measure_index,
            )?;
            if let Some(expected) = expected_beats
                && (expected - beats).abs() > 1e-9
            {
                return Err(Error::InvalidCommand(
                    "implode source staves must have matching measure durations".into(),
                ));
            }
            expected_beats = Some(beats);
            if measure.voices[1..].iter().any(|voice| !voice.is_empty()) {
                return Err(Error::InvalidCommand(
                    "implode requires empty secondary source voices".into(),
                ));
            }
            if measure.voices[0]
                .iter()
                .any(|note| note.cross_staff.is_some())
            {
                return Err(Error::InvalidCommand(
                    "implode does not support cross-staff source notes".into(),
                ));
            }
            let total: f64 = measure.voices[0].iter().map(Note::beats).sum();
            if total > beats + 1e-9 {
                return Err(Error::InvalidCommand(
                    "implode source voice exceeds its measure duration".into(),
                ));
            }
        }
    }

    for measure_index in start..=end {
        let transferred: Vec<(Vec<Note>, Option<u32>)> = cmd
            .source_staves
            .iter()
            .map(|&staff_index| {
                let measure =
                    &score.parts[cmd.part_index].staves[staff_index].measures[measure_index];
                (measure.voices[0].clone(), measure.source_voice_numbers[0])
            })
            .collect();
        {
            let target =
                &mut score.parts[cmd.part_index].staves[cmd.target_staff].measures[measure_index];
            target.voices = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
            target.source_voice_numbers = [None; 4];
            for (voice_index, (notes, source_voice_number)) in transferred.into_iter().enumerate() {
                target.voices[voice_index] = notes;
                target.source_voice_numbers[voice_index] = source_voice_number;
            }
        }
        for &staff_index in &cmd.source_staves {
            if staff_index == cmd.target_staff {
                continue;
            }
            let beats = effective_staff_measure_beats(
                &score.parts[cmd.part_index].staves[staff_index],
                &score.settings.time_signature,
                measure_index,
            )?;
            let mut rest_voice = Vec::new();
            pad_voice_to_measure(&mut rest_voice, beats);
            let measure =
                &mut score.parts[cmd.part_index].staves[staff_index].measures[measure_index];
            measure.voices = [rest_voice, Vec::new(), Vec::new(), Vec::new()];
            measure.source_voice_numbers = [None; 4];
        }
    }
    remap_spanners(score, |address| {
        if address.part != cmd.part_index || address.measure < start || address.measure > end {
            return Some(address.clone());
        }
        let voice = cmd
            .source_staves
            .iter()
            .position(|&staff| staff == address.staff);
        if address.voice != 0 {
            return Some(address.clone());
        }
        voice
            .map(|voice| NoteAddr {
                staff: cmd.target_staff,
                voice,
                ..address.clone()
            })
            .or_else(|| Some(address.clone()))
    });
    Ok(())
}

pub(super) fn apply_explode_voices(cmd: &ExplodeVoicesCmd, score: &mut Score) -> Result<(), Error> {
    if !(2..=4).contains(&cmd.target_staves.len()) {
        return Err(Error::InvalidCommand(
            "explode requires two to four target staves".into(),
        ));
    }
    if cmd.target_staves.first() != Some(&cmd.source_staff) {
        return Err(Error::InvalidCommand(
            "explode target staves must begin with the source staff".into(),
        ));
    }
    let mut unique_staves = BTreeSet::new();
    for &staff_index in &cmd.target_staves {
        if !unique_staves.insert(staff_index) {
            return Err(Error::InvalidCommand(
                "explode target staves must be distinct".into(),
            ));
        }
    }
    let (start, end) = normalized_structural_measure_range(cmd.start_measure, cmd.end_measure);
    let part = score
        .parts
        .get(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?;
    let source = part
        .staves
        .get(cmd.source_staff)
        .ok_or(Error::StaffNotFound(cmd.source_staff))?;
    for &staff_index in &cmd.target_staves {
        if part.staves.get(staff_index).is_none() {
            return Err(Error::StaffNotFound(staff_index));
        }
    }

    for measure_index in start..=end {
        let expected =
            effective_staff_measure_beats(source, &score.settings.time_signature, measure_index)?;
        let source_measure = source
            .measures
            .get(measure_index)
            .ok_or(Error::MeasureNotFound(measure_index))?;
        for voice in source_measure.voices.iter().skip(cmd.target_staves.len()) {
            if !voice.is_empty() {
                return Err(Error::InvalidCommand(
                    "explode would discard a source voice without a target staff".into(),
                ));
            }
        }
        for voice in source_measure.voices.iter().take(cmd.target_staves.len()) {
            if voice.iter().any(|note| note.cross_staff.is_some()) {
                return Err(Error::InvalidCommand(
                    "explode does not support cross-staff source notes".into(),
                ));
            }
            let total: f64 = voice.iter().map(Note::beats).sum();
            if total > expected + 1e-9 {
                return Err(Error::InvalidCommand(
                    "explode source voice exceeds its measure duration".into(),
                ));
            }
        }
        for &staff_index in cmd.target_staves.iter().skip(1) {
            let target = &part.staves[staff_index];
            let target_beats = effective_staff_measure_beats(
                target,
                &score.settings.time_signature,
                measure_index,
            )?;
            if (target_beats - expected).abs() > 1e-9 {
                return Err(Error::InvalidCommand(
                    "explode target staves must have matching measure durations".into(),
                ));
            }
            let measure = target
                .measures
                .get(measure_index)
                .ok_or(Error::MeasureNotFound(measure_index))?;
            if measure.voices[0].iter().any(|note| !note.is_rest)
                || measure.voices[1..].iter().any(|voice| !voice.is_empty())
                || measure.source_voice_numbers.iter().any(Option::is_some)
            {
                return Err(Error::InvalidCommand(
                    "explode destination staff must contain only an unnumbered rest voice".into(),
                ));
            }
        }
    }

    for measure_index in start..=end {
        let transferred: Vec<(Vec<Note>, Option<u32>)> = (0..cmd.target_staves.len())
            .map(|voice_index| {
                let measure =
                    &score.parts[cmd.part_index].staves[cmd.source_staff].measures[measure_index];
                (
                    measure.voices[voice_index].clone(),
                    measure.source_voice_numbers[voice_index],
                )
            })
            .collect();
        for (voice_index, &staff_index) in cmd.target_staves.iter().enumerate() {
            let (notes, source_voice_number) = &transferred[voice_index];
            let target =
                &mut score.parts[cmd.part_index].staves[staff_index].measures[measure_index];
            target.voices = [notes.clone(), Vec::new(), Vec::new(), Vec::new()];
            target.source_voice_numbers = [*source_voice_number, None, None, None];
        }
    }
    remap_spanners(score, |address| {
        if address.part != cmd.part_index
            || address.staff != cmd.source_staff
            || address.measure < start
            || address.measure > end
            || address.voice >= cmd.target_staves.len()
        {
            return Some(address.clone());
        }
        Some(NoteAddr {
            staff: cmd.target_staves[address.voice],
            voice: 0,
            ..address.clone()
        })
    });
    Ok(())
}

pub(super) fn clear_derived_chord_note_notation(note: &mut Note) {
    note.articulations.clear();
    note.hidden_articulations.clear();
    note.dynamic = None;
    note.dynamic_above = None;
    note.stem_up = None;
    note.hairpin_start = None;
    note.hairpin_above = None;
    note.hairpin_end = false;
    note.chord_symbol = None;
    note.additional_chord_symbols.clear();
    note.ottava_start = None;
    note.ottava_end = false;
    note.lyric = None;
    note.additional_lyrics.clear();
    note.pedal_start = false;
    note.pedal_end = false;
    note.slur_start = false;
    note.slur_end = false;
    note.arpeggiate = None;
    note.arpeggio_number = None;
    note.arpeggio_undirected = false;
    note.pitch_arpeggios.clear();
    note.technique_text = None;
    note.glissando_start = false;
    note.glissando_end = false;
    note.cross_staff = None;
    note.fingering = None;
    note.fingerings.clear();
    note.string_number = None;
    note.trill_line_start = false;
    note.trill_line_end = false;
    note.guitar_technique = None;
    note.guitar_bend_alter_cents = None;
    note.guitar_bend_curve.clear();
}

pub(super) fn exploded_chord_note(source: &Note, pitch_index: usize) -> Note {
    if pitch_index == 0 {
        let mut retained = source.clone();
        if !retained.is_rest {
            retained.pitches = vec![source.pitches[0].clone()];
            retained.tab_positions = source.tab_positions.first().cloned().into_iter().collect();
            retained.tab_position = retained.tab_positions.first().cloned();
        }
        return retained;
    }
    let mut derived = source.clone();
    derived.id = Uuid::new_v4().to_string();
    clear_derived_chord_note_notation(&mut derived);
    if derived.is_rest || pitch_index >= source.pitches.len() {
        derived.is_rest = true;
        derived.is_unpitched = false;
        derived.pitches.clear();
        derived.tab_position = None;
        derived.tab_positions.clear();
    } else {
        derived.pitches = vec![source.pitches[pitch_index].clone()];
        derived.tab_positions = source
            .tab_positions
            .get(pitch_index)
            .cloned()
            .into_iter()
            .collect();
        derived.tab_position = derived.tab_positions.first().cloned();
    }
    derived
}

pub(super) fn apply_explode_chord_pitches(
    cmd: &ExplodeChordPitchesCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if !(2..=4).contains(&cmd.target_staves.len()) {
        return Err(Error::InvalidCommand(
            "chord explode requires two to four target staves".into(),
        ));
    }
    if cmd.target_staves.first() != Some(&cmd.source_staff) {
        return Err(Error::InvalidCommand(
            "chord explode target staves must begin with the source staff".into(),
        ));
    }
    let mut unique_staves = BTreeSet::new();
    for &staff_index in &cmd.target_staves {
        if !unique_staves.insert(staff_index) {
            return Err(Error::InvalidCommand(
                "chord explode target staves must be distinct".into(),
            ));
        }
    }
    let (start, end) = normalized_structural_measure_range(cmd.start_measure, cmd.end_measure);
    let part = score
        .parts
        .get(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?;
    let source = part
        .staves
        .get(cmd.source_staff)
        .ok_or(Error::StaffNotFound(cmd.source_staff))?;
    for &staff_index in &cmd.target_staves {
        if part.staves.get(staff_index).is_none() {
            return Err(Error::StaffNotFound(staff_index));
        }
    }
    for measure_index in start..=end {
        let expected =
            effective_staff_measure_beats(source, &score.settings.time_signature, measure_index)?;
        let source_measure = source
            .measures
            .get(measure_index)
            .ok_or(Error::MeasureNotFound(measure_index))?;
        for note in &source_measure.voices[0] {
            if note.tuplet.is_some() {
                return Err(Error::InvalidCommand(
                    "chord explode does not support tuplets".into(),
                ));
            }
            if note.cross_staff.is_some() {
                return Err(Error::InvalidCommand(
                    "chord explode does not support cross-staff source notes".into(),
                ));
            }
            if note.is_unpitched || note.is_grace || note.is_cue {
                return Err(Error::InvalidCommand(
                    "chord explode does not support unpitched, grace, or cue notes".into(),
                ));
            }
            if !note.is_rest
                && (note.pitches.is_empty() || note.pitches.len() > cmd.target_staves.len())
            {
                return Err(Error::InvalidCommand(
                    "chord explode pitch count must fit target staves".into(),
                ));
            }
        }
        let total: f64 = source_measure.voices[0].iter().map(Note::beats).sum();
        if total > expected + 1e-9 {
            return Err(Error::InvalidCommand(
                "chord explode source voice exceeds its measure duration".into(),
            ));
        }
        for &staff_index in cmd.target_staves.iter().skip(1) {
            let target = &part.staves[staff_index];
            let target_beats = effective_staff_measure_beats(
                target,
                &score.settings.time_signature,
                measure_index,
            )?;
            if (target_beats - expected).abs() > 1e-9 {
                return Err(Error::InvalidCommand(
                    "chord explode target staves must have matching measure durations".into(),
                ));
            }
            let measure = target
                .measures
                .get(measure_index)
                .ok_or(Error::MeasureNotFound(measure_index))?;
            if measure.voices[0].iter().any(|note| !note.is_rest)
                || measure.voices[1..].iter().any(|voice| !voice.is_empty())
                || measure.source_voice_numbers.iter().any(Option::is_some)
            {
                return Err(Error::InvalidCommand(
                    "chord explode destination staff must contain only an unnumbered rest voice"
                        .into(),
                ));
            }
        }
    }
    for measure_index in start..=end {
        let source_measure =
            &score.parts[cmd.part_index].staves[cmd.source_staff].measures[measure_index];
        let source_voice_number = source_measure.source_voice_numbers[0];
        let mut exploded = vec![Vec::new(); cmd.target_staves.len()];
        for note in &source_measure.voices[0] {
            for (pitch_index, voice) in exploded.iter_mut().enumerate() {
                voice.push(exploded_chord_note(note, pitch_index));
            }
        }
        for (index, &staff_index) in cmd.target_staves.iter().enumerate() {
            let target =
                &mut score.parts[cmd.part_index].staves[staff_index].measures[measure_index];
            target.voices = [exploded[index].clone(), Vec::new(), Vec::new(), Vec::new()];
            target.source_voice_numbers = [source_voice_number, None, None, None];
        }
    }
    Ok(())
}

pub(super) fn scaled_duration(duration: &Duration, scale: DurationScale) -> Option<Duration> {
    const ORDER: [Duration; 10] = [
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
    ];
    let index = ORDER.iter().position(|value| value == duration)?;
    let scaled = match scale {
        DurationScale::Double => index.checked_sub(1)?,
        DurationScale::Half => index + 1,
    };
    ORDER.get(scaled).cloned()
}

pub(super) fn uniform_tuplet_ratio(voice: &[Note]) -> Result<Option<TupletInfo>, Error> {
    let mut ratio: Option<TupletInfo> = None;
    for note in voice {
        let Some(tuplet) = &note.tuplet else {
            continue;
        };
        if tuplet.actual_notes == 0 || tuplet.normal_notes == 0 {
            return Err(Error::InvalidCommand(
                "duration scaling requires a non-zero tuplet ratio".into(),
            ));
        }
        if let Some(existing) = &ratio {
            if existing != tuplet {
                return Err(Error::InvalidCommand(
                    "duration scaling requires one shared tuplet ratio per voice".into(),
                ));
            }
        } else {
            ratio = Some(tuplet.clone());
        }
    }
    Ok(ratio)
}

pub(super) fn pad_voice_to_measure_with_tuplet_ratio(
    voice: &mut Vec<Note>,
    max_beats: f64,
    ratio: &TupletInfo,
) -> Result<(), Error> {
    let mut used: f64 = voice.iter().map(Note::beats).sum();
    let ratio_scale = f64::from(ratio.normal_notes) / f64::from(ratio.actual_notes);
    while max_beats - used > 1e-9 {
        let remaining = max_beats - used;
        let duration = [
            Duration::Whole,
            Duration::Half,
            Duration::Quarter,
            Duration::Eighth,
            Duration::Sixteenth,
            Duration::ThirtySecond,
            Duration::SixtyFourth,
            Duration::HundredTwentyEighth,
        ]
        .into_iter()
        .find(|duration| duration.beats(0) * ratio_scale <= remaining + 1e-9)
        .ok_or_else(|| {
            Error::InvalidCommand(
                "duration scaling cannot represent the remaining tuplet duration".into(),
            )
        })?;
        let mut rest = Note::rest(duration);
        rest.tuplet = Some(ratio.clone());
        used += rest.beats();
        voice.push(rest);
    }
    Ok(())
}

pub(super) fn apply_scale_voice_range(
    cmd: &ScaleVoiceRangeCmd,
    score: &mut Score,
) -> Result<(), Error> {
    if cmd.voice >= 4 {
        return Err(Error::VoiceOutOfRange(cmd.voice));
    }
    let (start, end) = normalized_structural_measure_range(cmd.start_measure, cmd.end_measure);
    let staff = score
        .parts
        .get(cmd.part_index)
        .ok_or(Error::PartNotFound(cmd.part_index))?
        .staves
        .get(cmd.staff_index)
        .ok_or(Error::StaffNotFound(cmd.staff_index))?;
    for measure_index in start..=end {
        let measure = staff
            .measures
            .get(measure_index)
            .ok_or(Error::MeasureNotFound(measure_index))?;
        let expected =
            effective_staff_measure_beats(staff, &score.settings.time_signature, measure_index)?;
        let voice = &measure.voices[cmd.voice];
        match cmd.tuplet_policy {
            TupletScalePolicy::PreserveRatio => {
                uniform_tuplet_ratio(voice)?;
            }
        }
        let mut scaled_beats = 0.0;
        for note in voice {
            if scaled_duration(&note.duration, cmd.scale).is_none() {
                return Err(Error::InvalidCommand(
                    "duration scaling exceeds the portable duration range".into(),
                ));
            }
            if !note.is_grace && !note.is_cue {
                scaled_beats += match cmd.scale {
                    DurationScale::Half => note.beats() / 2.0,
                    DurationScale::Double => note.beats() * 2.0,
                };
            }
        }
        if scaled_beats > expected + 1e-9 {
            return Err(Error::InvalidCommand(format!(
                "duration scaling overflows measure {measure_index}: {scaled_beats} beats exceeds {expected}"
            )));
        }
    }

    for measure_index in start..=end {
        let expected = effective_staff_measure_beats(
            &score.parts[cmd.part_index].staves[cmd.staff_index],
            &score.settings.time_signature,
            measure_index,
        )?;
        let voice = &mut score.parts[cmd.part_index].staves[cmd.staff_index].measures
            [measure_index]
            .voices[cmd.voice];
        if voice.is_empty() {
            continue;
        }
        let tuplet_ratio = match cmd.tuplet_policy {
            TupletScalePolicy::PreserveRatio => uniform_tuplet_ratio(voice)?,
        };
        for note in voice.iter_mut() {
            note.secondary_beams.clear();
            note.duration = scaled_duration(&note.duration, cmd.scale).ok_or_else(|| {
                Error::InvalidCommand("duration scaling exceeds the portable duration range".into())
            })?;
        }
        if let Some(ratio) = tuplet_ratio {
            pad_voice_to_measure_with_tuplet_ratio(voice, expected, &ratio)?;
        } else {
            pad_voice_to_measure(voice, expected);
        }
    }
    Ok(())
}
