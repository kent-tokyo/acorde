use super::*;

/// Return a new `Score` with all pitches shifted by `semitones`.
/// Key signatures (global and per-measure) are updated accordingly.
/// If `semitones == 0` the score is cloned unchanged.
pub fn transpose(score: &Score, semitones: i8) -> Score {
    if semitones == 0 {
        return score.clone();
    }
    let mut out = score.clone();
    out.settings.key_signature.fifths = transpose_fifths(
        score.settings.key_signature.fifths,
        &score.settings.key_signature.mode,
        semitones,
    );
    for part in &mut out.parts {
        for staff in &mut part.staves {
            if part.midi_channel == 9 || staff.clef == Clef::Percussion {
                continue;
            }
            let mut source_key = score.settings.key_signature.fifths;
            let mut target_key = out.settings.key_signature.fifths;
            for measure in &mut staff.measures {
                if let Some(ref mut ks) = measure.key_sig {
                    source_key = ks.fifths;
                    ks.fifths = transpose_fifths(ks.fifths, &ks.mode, semitones);
                    target_key = ks.fifths;
                }
                for note in measure.voices.iter_mut().flatten() {
                    if !note.is_rest && !note.is_unpitched {
                        for pitch in &mut note.pitches {
                            *pitch =
                                transpose_spelled_pitch(pitch, semitones, source_key, target_key);
                        }
                    }
                    for chord in note
                        .chord_symbol
                        .iter_mut()
                        .chain(&mut note.additional_chord_symbols)
                    {
                        if let Some(root) =
                            transpose_chord_name(&chord.root, semitones, source_key, target_key)
                        {
                            chord.root = root;
                        }
                        if let Some(bass) = &mut chord.bass
                            && let Some(name) =
                                transpose_chord_name(bass, semitones, source_key, target_key)
                        {
                            *bass = name;
                        }
                    }
                }
            }
        }
    }
    out
}

/// Transpose a score through the validated transformation boundary.
pub fn transpose_checked(score: &Score, semitones: i8) -> Result<Score, Error> {
    if !super::super::validate::validate(score).is_valid() {
        return Err(Error::InvalidScore);
    }
    // Reject a lossy boundary before the legacy saturating pitch helper can run.
    // Tablature/fret and harp-pedal rewriting need an instrument-aware operation.
    if semitones != 0 {
        for part in &score.parts {
            for staff in &part.staves {
                if part.midi_channel == 9 || staff.clef == Clef::Percussion {
                    continue;
                }
                if staff.tablature.is_some()
                    || staff
                        .measures
                        .iter()
                        .any(|m| m.tablature_change.is_some() || !m.harp_pedal_diagrams.is_empty())
                {
                    return Err(Error::InvalidCommand(
                        "transposition requires tablature/pedal remapping".into(),
                    ));
                }
                for note in staff.measures.iter().flat_map(|m| &m.voices).flatten() {
                    if !note.is_rest
                        && !note.is_unpitched
                        && note
                            .pitches
                            .iter()
                            .any(|p| !(0..=127).contains(&(p.to_midi() + i16::from(semitones))))
                    {
                        return Err(Error::InvalidCommand(
                            "transposed pitch exceeds MIDI range".into(),
                        ));
                    }
                    if note.tab_position.is_some() || !note.tab_positions.is_empty() {
                        return Err(Error::InvalidCommand(
                            "transposition requires fret remapping".into(),
                        ));
                    }
                    let unsupported = note
                        .chord_symbol
                        .iter()
                        .chain(&note.additional_chord_symbols)
                        .any(|chord| {
                            (!chord.root.is_empty()
                                && chord.kind != "none"
                                && chord_name_pitch(&chord.root).is_none())
                                || chord
                                    .bass
                                    .as_ref()
                                    .is_some_and(|bass| chord_name_pitch(bass).is_none())
                        });
                    if unsupported {
                        return Err(Error::InvalidCommand(
                            "unsupported chord root or slash bass spelling".into(),
                        ));
                    }
                }
            }
        }
    }
    let transposed = transpose(score, semitones);
    if !super::super::validate::validate(&transposed).is_valid() {
        return Err(Error::InvalidScore);
    }
    Ok(transposed)
}

/// Choose whether a regional transposition rewrites notation or concert sounding pitch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RegionalTranspositionTarget {
    /// Rewrite written pitches and local key signatures in the selected measures.
    Written,
    /// Keep written notation unchanged and adjust the staff's concert-pitch offset.
    Concert,
}

/// Transpose one inclusive-start, exclusive-end staff measure range through the validated
/// transformation boundary. The source score is never mutated.
pub fn transpose_staff_region_checked(
    score: &Score,
    part_index: usize,
    staff_index: usize,
    start_measure: usize,
    end_measure: usize,
    semitones: i8,
    target: RegionalTranspositionTarget,
) -> Result<Score, Error> {
    if !super::super::validate::validate(score).is_valid() {
        return Err(Error::InvalidScore);
    }
    let source_staff = score
        .parts
        .get(part_index)
        .ok_or(Error::PartNotFound(part_index))?
        .staves
        .get(staff_index)
        .ok_or(Error::StaffNotFound(staff_index))?;
    if start_measure >= end_measure || end_measure > source_staff.measures.len() {
        return Err(Error::InvalidCommand(format!(
            "invalid measure range {start_measure}..{end_measure}"
        )));
    }
    if target == RegionalTranspositionTarget::Concert
        && (start_measure != 0 || end_measure != source_staff.measures.len())
    {
        return Err(Error::InvalidCommand(
            "concert-pitch staff transposition requires the full staff range".into(),
        ));
    }
    let mut transformed = score.clone();
    let staff = &mut transformed.parts[part_index].staves[staff_index];
    match target {
        RegionalTranspositionTarget::Written => {
            for measure in &mut staff.measures[start_measure..end_measure] {
                if let Some(key) = &mut measure.key_sig {
                    key.fifths = transpose_fifths(key.fifths, &key.mode, semitones);
                }
                for voice in &mut measure.voices {
                    for note in voice {
                        for pitch in &mut note.pitches {
                            *pitch = transpose_pitch(pitch, semitones);
                        }
                    }
                }
            }
        }
        RegionalTranspositionTarget::Concert => {
            staff.transpose_semitones = staff.transpose_semitones.saturating_add(semitones);
        }
    }
    if !super::super::validate::validate(&transformed).is_valid() {
        return Err(Error::InvalidScore);
    }
    Ok(transformed)
}

pub(super) const TRANSPOSE_STEPS: [Step; 7] = [
    Step::C,
    Step::D,
    Step::E,
    Step::F,
    Step::G,
    Step::A,
    Step::B,
];

pub(super) fn chord_name_pitch(name: &str) -> Option<Pitch> {
    let mut chars = name.chars();
    let step = Step::from_char(chars.next()?)?;
    let mut alter = 0i8;
    for c in chars {
        alter = alter.checked_add(match c {
            '#' | '♯' => 1,
            'b' | '♭' => -1,
            'x' | '𝄪' => 2,
            _ => return None,
        })?;
    }
    (-2..=2)
        .contains(&alter)
        .then(|| Pitch::with_alter(step, 4, alter))
}

/// Spell a chord written outside the score at `measure_index` of `staff` as [`transpose`]
/// spells chord symbols there: from the key in force at that measure to its transposed key.
/// Returns None for an unsupported root or slash-bass spelling.
#[cfg(feature = "unstable-arrangement")]
pub(crate) fn transpose_chord_symbol_at(
    score: &Score,
    staff: &Staff,
    measure_index: usize,
    chord: &ChordSymbol,
    semitones: i8,
) -> Option<ChordSymbol> {
    let key = &score.settings.key_signature;
    let (mut source_key, mut target_key) = (
        key.fifths,
        transpose_fifths(key.fifths, &key.mode, semitones),
    );
    for measure in staff.measures.iter().take(measure_index.saturating_add(1)) {
        if let Some(ks) = &measure.key_sig {
            source_key = ks.fifths;
            target_key = transpose_fifths(ks.fifths, &ks.mode, semitones);
        }
    }
    let mut out = chord.clone();
    out.root = transpose_chord_name(&chord.root, semitones, source_key, target_key)?;
    if let Some(bass) = &chord.bass {
        out.bass = Some(transpose_chord_name(
            bass, semitones, source_key, target_key,
        )?);
    }
    Some(out)
}

pub(super) fn transpose_chord_name(
    name: &str,
    semitones: i8,
    source_key: i8,
    target_key: i8,
) -> Option<String> {
    if semitones % 12 == 0 {
        return Some(name.to_string());
    }
    let pitch =
        transpose_spelled_pitch(&chord_name_pitch(name)?, semitones, source_key, target_key);
    let accidental = if pitch.alter < 0 { "b" } else { "#" };
    Some(format!(
        "{}{}",
        pitch.step.to_char(),
        accidental.repeat(pitch.alter.unsigned_abs() as usize)
    ))
}

// Preserve the diatonic interval between the source and destination key signatures.
// This writes E-flat in E-flat major, and retains E-sharp in F-sharp major.
pub(super) fn transpose_spelled_pitch(
    pitch: &Pitch,
    semitones: i8,
    source_key: i8,
    target_key: i8,
) -> Pitch {
    if semitones % 12 == 0 {
        let mut out = pitch.clone();
        out.octave = out.octave.saturating_add(semitones / 12);
        return out;
    }
    let tonic = |fifths: i8| {
        let index = (i16::from(fifths) * 4).rem_euclid(7);
        let natural = i16::from(TRANSPOSE_STEPS[index as usize].to_semitone());
        let pc = (i16::from(fifths) * 7).rem_euclid(12);
        let alter = (pc - natural + 6).rem_euclid(12) - 6;
        (index, natural + alter)
    };
    let (from_step, from_pc) = tonic(source_key);
    let (to_step, to_pc) = tonic(target_key);
    let shift = to_step - from_step + 7 * ((i16::from(semitones) - (to_pc - from_pc)) / 12);
    let step_index = match pitch.step {
        Step::C => 0,
        Step::D => 1,
        Step::E => 2,
        Step::F => 3,
        Step::G => 4,
        Step::A => 5,
        Step::B => 6,
    };
    let diatonic = i16::from(pitch.octave) * 7 + step_index + shift;
    let step = TRANSPOSE_STEPS[diatonic.rem_euclid(7) as usize].clone();
    let octave = diatonic.div_euclid(7) as i8;
    let midi = (pitch.to_midi() + i16::from(semitones)).clamp(0, 127);
    let alter = midi - (i16::from(octave) + 1) * 12 - i16::from(step.to_semitone());
    if (-2..=2).contains(&alter) {
        Pitch::with_microtone(step, octave, alter as i8, pitch.microtone_cents)
    } else {
        let mut out = Pitch::from_midi(midi as u8, target_key < 0);
        out.microtone_cents = pitch.microtone_cents;
        out
    }
}

pub(super) fn transpose_pitch(pitch: &Pitch, semitones: i8) -> Pitch {
    let new_midi = (pitch.to_midi() + semitones as i16).clamp(0, 127) as u8;
    let pc = new_midi % 12;
    let oct = (new_midi / 12) as i8 - 1;
    let (step, alter): (Step, i8) = if semitones >= 0 {
        match pc {
            0 => (Step::C, 0),
            1 => (Step::C, 1),
            2 => (Step::D, 0),
            3 => (Step::D, 1),
            4 => (Step::E, 0),
            5 => (Step::F, 0),
            6 => (Step::F, 1),
            7 => (Step::G, 0),
            8 => (Step::G, 1),
            9 => (Step::A, 0),
            10 => (Step::A, 1),
            11 => (Step::B, 0),
            _ => (Step::C, 0),
        }
    } else {
        match pc {
            0 => (Step::C, 0),
            1 => (Step::D, -1),
            2 => (Step::D, 0),
            3 => (Step::E, -1),
            4 => (Step::E, 0),
            5 => (Step::F, 0),
            6 => (Step::G, -1),
            7 => (Step::G, 0),
            8 => (Step::A, -1),
            9 => (Step::A, 0),
            10 => (Step::B, -1),
            11 => (Step::B, 0),
            _ => (Step::C, 0),
        }
    };
    Pitch::with_microtone(step, oct, alter, pitch.microtone_cents)
}

/// Shift a key signature's fifths value by `semitones`.
///
/// Uses the circle-of-fifths arithmetic:
/// - `tonic_pc = (fifths * 7) mod 12`  (for major; minor adds 9 to get relative major tonic)
/// - `new_fifths = (new_tonic_pc * 7) mod 12`, adjusted to `[-7, 7]`
pub fn transpose_fifths(fifths: i8, mode: &str, semitones: i8) -> i8 {
    if semitones % 12 == 0 {
        return fifths;
    }
    let tonic_major_pc = ((fifths as i32 * 7).rem_euclid(12)) as u8;
    let tonic_pc = if mode == "minor" {
        ((tonic_major_pc as i32 + 9).rem_euclid(12)) as u8
    } else {
        tonic_major_pc
    };
    let new_tonic = ((tonic_pc as i32 + semitones as i32).rem_euclid(12)) as u8;
    let major_tonic = if mode == "minor" {
        ((new_tonic as i32 + 3).rem_euclid(12)) as u8
    } else {
        new_tonic
    };
    let raw = ((major_tonic as i32 * 7).rem_euclid(12)) as i8;
    if raw > 6 { raw - 12 } else { raw }
}
