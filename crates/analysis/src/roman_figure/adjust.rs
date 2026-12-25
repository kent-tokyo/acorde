//! Turning a read figure into pitches.

use super::*;

/// Raise the sixth and seventh degrees of a minor key when the rule asks for it.
pub(super) fn apply_minor67(
    working: &mut String,
    scale: &SpelledKey,
    scale_degree: i32,
    quality: Quality,
    minor67: (Minor67Default, Minor67Default),
    front_transpose: &mut i32,
    front_alter: &mut i32,
) -> Result<(), RomanFigureError> {
    // Minor-key sixth and seventh degrees (music21 `Minor67Default`).
    let normally_raised = matches!(
        quality,
        Quality::Minor | Quality::Diminished | Quality::HalfDiminished
    );
    let rule = if scale_degree == 6 {
        minor67.0
    } else {
        minor67.1
    };
    let sharpen = match rule {
        Minor67Default::Flat => false,
        Minor67Default::Sharp => true,
        Minor67Default::Quality => normally_raised,
        Minor67Default::Cautionary if *front_alter == 0 => normally_raised,
        Minor67Default::Cautionary => *front_alter <= -1,
    };
    if scale.minor && matches!(scale_degree, 6 | 7) && sharpen {
        if *front_transpose != 0 {
            if *front_transpose >= 4 {
                return Err(RomanFigureError::UnsupportedModifier);
            }
            *front_transpose += 1;
            *front_alter += 1;
            if *front_alter == 0 {
                *front_transpose = 0;
            }
        } else {
            *front_transpose = 1;
            *front_alter = 1;
        }
        *working = if working.contains("##") {
            working.replace("##8", "#8")
        } else if working.contains("#2") {
            working.replace("#2", "2")
        } else if working.contains("#4") {
            working.replace("#4", "4")
        } else if working.contains("#6") {
            working.replace("#6", "6")
        } else {
            working.replace("#8", "")
        };
    }
    Ok(())
}

/// Spell the chord from the bass up.
pub(super) fn pitches_from_bass(
    scale: &SpelledKey,
    scale_degree: i32,
    numbers: &[i32],
    modifiers: &[Option<i32>],
    implies_root: bool,
) -> Result<Vec<Pitch>, RomanFigureError> {
    // Pitches from the bass up.
    let bass_degree = if implies_root {
        let mut white = vec![Pitch::new(acorde_core::Step::C, 3)];
        for &n in numbers {
            let number = 21 + n - 1;
            white.push(Pitch::new(
                STEPS[number.rem_euclid(7) as usize].clone(),
                number.div_euclid(7) as i8,
            ));
        }
        let chord = SpelledChord::new(white);
        let root = chord.root().map_or(22, diatonic_number);
        let degree = (scale_degree - (root - 22)).rem_euclid(7);
        if degree == 0 { 7 } else { degree }
    } else {
        scale_degree
    };
    let bass = scale_pitch(scale, bass_degree);
    let mut pitches = vec![bass.clone()];
    let mut last = bass;
    for i in (0..numbers.len()).rev() {
        let mut pitch = scale_pitch(scale, bass_degree + numbers[i] - 1);
        match modifiers[i] {
            Some(0) => pitch.alter = 0,
            Some(a) => add_alter(&mut pitch, a)?,
            None => {}
        }
        if semitone(&pitch) < semitone(&last) {
            pitch.octave += 1;
        }
        pitches.push(pitch.clone());
        last = pitch;
    }
    Ok(pitches)
}

/// Move every pitch but the chord's upper extensions by the front alteration.
pub(super) fn transpose_front(
    pitches: &mut [Pitch],
    front_transpose: i32,
) -> Result<(), RomanFigureError> {
    if front_transpose != 0 {
        let root = root_of(pitches, None).ok_or(RomanFigureError::NoPitches)?;
        let mut first_of_step: [Option<Pitch>; 8] = Default::default();
        for p in pitches.iter() {
            let step = ((diatonic_number(p) - diatonic_number(&root)).rem_euclid(7) + 1) as usize;
            if first_of_step[step].is_none() {
                first_of_step[step] = Some(p.clone());
            }
        }
        let keep: Vec<Pitch> = [7, 2, 4, 6]
            .iter()
            .filter_map(|&s| first_of_step[s].clone())
            .collect();
        for p in pitches.iter_mut() {
            if !keep.iter().any(|k| same_pitch(k, p)) {
                transpose_unison(p, front_transpose);
            }
        }
    }
    Ok(())
}

/// Fit the chord to its quality and apply the bracketed, omitted and added steps,
/// returning the pitches and a root other than the computed one, if any.
#[allow(clippy::too_many_arguments)]
pub(super) fn adjust_steps(
    pitches: Vec<Pitch>,
    scale: &SpelledKey,
    scale_degree: i32,
    quality: Quality,
    numbers: &[i32],
    modifiers: &[Option<i32>],
    implies_root: bool,
    bracketed: &[(i32, i32)],
    omitted: &[i32],
    added: &[(i32, i32)],
) -> Result<(Vec<Pitch>, Option<Pitch>), RomanFigureError> {
    let skip = |step: i32| {
        numbers
            .iter()
            .zip(modifiers)
            .any(|(&n, m)| n == step && m.is_some_and(|a| a != 0))
    };
    // From here music21 keeps pitch objects: the root it fixes is the bass
    // object itself, so later alterations of that pitch move the root too.
    let mut arena = pitches;
    let mut order: Vec<usize> = (0..arena.len()).collect();
    let current = |arena: &[Pitch], order: &[usize]| -> Vec<Pitch> {
        order.iter().map(|&i| arena[i].clone()).collect()
    };
    let computed_root = |arena: &[Pitch], order: &[usize]| -> Option<usize> {
        let chord = SpelledChord::new(current(arena, order));
        let root = chord.root()?;
        let index = chord.pitches().iter().position(|p| std::ptr::eq(p, root))?;
        Some(order[index])
    };
    let bass_id = {
        let chord = SpelledChord::new(current(&arena, &order));
        chord
            .bass()
            .and_then(|b| chord.pitches().iter().position(|p| std::ptr::eq(p, b)))
            .map(|i| order[i])
    };
    let mut root_override: Option<usize> = if implies_root { None } else { bass_id };
    let root_id = |arena: &[Pitch], order: &[usize], over: Option<usize>| -> Option<usize> {
        over.or_else(|| computed_root(arena, order))
    };
    let step_id = |arena: &[Pitch], order: &[usize], root: usize, step: i32| -> Option<usize> {
        chord_step_index(&current(arena, order), &arena[root], step).map(|i| order[i])
    };

    // Whether a pitch carries an explicit natural (music21 compares
    // accidental objects, so a natural differs from no accidental).
    let mut natural = vec![false; arena.len()];
    // Match the third, fifth and seventh to the implied quality.
    let correct = |pitch: &mut Pitch, natural: &mut bool, semitones: i32| {
        let had_accidental = pitch.alter != 0 || *natural;
        let alter = normalize_semitones(normalize_semitones(semitones) + i32::from(pitch.alter));
        pitch.alter = alter as i8;
        *natural = had_accidental && alter == 0;
    };
    for (&step, &target) in [3, 5, 7].iter().zip(quality.semitones()) {
        if skip(step) {
            continue;
        }
        let root = root_id(&arena, &order, root_override).ok_or(RomanFigureError::NoPitches)?;
        let pitches = current(&arena, &order);
        let Some(semis) = semitones_from_chord_step(&pitches, &arena[root], step)? else {
            continue;
        };
        if semis != target {
            let id = step_id(&arena, &order, root, step).expect("step was found");
            correct(&mut arena[id], &mut natural[id], target - semis);
        }
    }
    if quality == Quality::Minor && numbers.len() >= 3 {
        let root = root_id(&arena, &order, root_override).ok_or(RomanFigureError::NoPitches)?;
        let pitches = current(&arena, &order);
        if semitones_from_chord_step(&pitches, &arena[root], 7)? == Some(11) && !skip(7) {
            let id = step_id(&arena, &order, root, 7).expect("step was found");
            correct(&mut arena[id], &mut natural[id], -1);
        }
    }

    for &(alteration, step) in bracketed {
        let Some(root) = root_id(&arena, &order, root_override) else {
            continue;
        };
        if let Some(id) = step_id(&arena, &order, root, step) {
            let had_accidental = arena[id].alter != 0 || natural[id];
            add_alter(&mut arena[id], alteration)?;
            natural[id] = had_accidental && arena[id].alter == 0;
        }
    }

    let bass_value = arena[0].clone();
    if !omitted.is_empty() || !added.is_empty() {
        root_override = root_id(&arena, &order, root_override);
    }
    if !omitted.is_empty() {
        let root = root_override.ok_or(RomanFigureError::NoPitches)?;
        let names: Vec<String> = omitted
            .iter()
            .filter_map(|&s| step_id(&arena, &order, root, s))
            .map(|id| pitch_name(&arena[id]))
            .collect();
        order.retain(|&id| !names.contains(&pitch_name(&arena[id])));
    }
    for &(alteration, step) in added {
        let mut pitch = scale_pitch(scale, scale_degree + step - 1);
        add_alter(&mut pitch, alteration)?;
        while semitone(&pitch) < semitone(&bass_value) {
            pitch.octave += 1;
        }
        if semitone(&pitch) == semitone(&bass_value)
            && diatonic_number(&pitch) < diatonic_number(&bass_value)
        {
            pitch.octave += 1;
        }
        // The added pitch always carries an accidental object.
        let present = order
            .iter()
            .any(|&id| same_pitch(&arena[id], &pitch) && (arena[id].alter != 0 || natural[id]));
        if !present {
            arena.push(pitch);
            // It carries an accidental, so a later equal [addN] is not added again.
            natural.push(true);
            order.push(arena.len() - 1);
            order.sort_by_key(|&id| (diatonic_number(&arena[id]), semitone(&arena[id])));
        }
    }
    if order.is_empty() {
        return Err(RomanFigureError::NoPitches);
    }
    let pitches = current(&arena, &order);
    for p in &pitches {
        check_alter(p)?;
    }
    let root_override = root_override.map(|id| arena[id].clone());
    Ok((pitches, root_override))
}
