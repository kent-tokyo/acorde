use super::*;
use acorde_core::{Duration, MeasureLength, Note, Pitch, Score, Step, TupletInfo};

#[test]
fn labels_chord_with_note_addresses_and_roman_numeral() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [Step::C, Step::E, Step::G] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
    }
    let result = analyze_chords(&score);
    assert_eq!(result.schema_version, ANALYSIS_SCHEMA_VERSION);
    assert_eq!(result.chords.len(), 1);
    assert_eq!(result.intervals.len(), 2);
    assert!(!result.key_estimates.is_empty());
    assert_eq!(result.chords[0].address.note, 0);
    assert_eq!(result.chords[0].evidence.len(), 3);
    assert_eq!(result.chords[0].roman_numeral.as_deref(), Some("I"));
    assert_eq!(chord_name(&result.chords[0].chord), "C");
    assert_eq!(result.chords[0].name, "C");
}

#[test]
fn vertical_sonorities_do_not_turn_a_sequential_melody_into_a_chord() {
    let mut score = Score::new("melody", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = [Step::C, Step::E, Step::G]
        .into_iter()
        .map(|step| Note::new(Pitch::new(step, 4), Duration::Quarter))
        .collect();

    assert!(analyze_vertical_sonorities(&score).is_empty());
    // The legacy pass still has its original behavior for existing callers.
    assert_eq!(analyze_chords(&score).chords.len(), 1);
}

#[test]
fn opt_in_arpeggiated_bar_labels_its_downbeat_with_later_note_evidence() {
    let mut score = Score::new("arpeggio", 120, 4, 4, 0, 1);
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    *voice = [(Step::C, 4), (Step::E, 4), (Step::G, 4), (Step::C, 5)]
        .into_iter()
        .map(|(step, octave)| Note::new(Pitch::new(step, octave), Duration::Eighth))
        .collect();
    voice.push(Note::rest(Duration::Half));

    assert!(analyze_vertical_sonorities(&score).is_empty());
    let report = analyze_arpeggiated_bars_report(&score);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities.len(), 1);
    let inferred = &report.sonorities[0];
    assert_eq!((inferred.measure, inferred.beat), (0, 0.0));
    assert_eq!(inferred.label.roman_numeral.as_deref(), Some("I"));
    assert_eq!(inferred.label.rule_id, "bar-arpeggio-template");
    assert_eq!(inferred.label.evidence.len(), 4);

    // The exact-template rule does not silently turn a changed pitch into
    // a C-major harmony merely because three of the notes still fit.
    score.parts[0].staves[0].measures[0].voices[0][3].pitches[0] = Pitch::new(Step::F, 4);
    assert!(
        analyze_arpeggiated_bars_report(&score)
            .sonorities
            .is_empty()
    );
}

#[test]
fn opt_in_forward_completion_requires_an_exact_tertian_window() {
    let mut score = Score::new("staggered chord", 120, 4, 4, 0, 1);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::rest(Duration::Half),
        Note::rest(Duration::Quarter),
    ];
    let mut upper = Note::new(Pitch::new(Step::E, 4), Duration::Eighth);
    upper.pitches.push(Pitch::new(Step::G, 4));
    measure.voices[1] = vec![
        Note::rest(Duration::Eighth),
        upper,
        Note::rest(Duration::Half),
        Note::rest(Duration::Quarter),
    ];

    let baseline = analyze_vertical_sonorities(&score);
    assert_eq!(baseline.len(), 1);
    assert_eq!(baseline[0].beat, 0.5);
    let inferred = analyze_arpeggiated_bars_report(&score);
    assert_eq!(inferred.sonorities.len(), 2);
    assert_eq!(inferred.sonorities[0].beat, 0.0);
    assert_eq!(
        inferred.sonorities[0].label.roman_numeral.as_deref(),
        Some("I")
    );
    assert_eq!(
        inferred.sonorities[0].label.rule_id,
        "forward-completed-sonority"
    );
    assert_eq!(inferred.sonorities[0].label.evidence.len(), 2);

    let mut shifted = score.clone();
    let upper = shifted.parts[0].staves[0].measures[0].voices[1][1].clone();
    shifted.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::rest(Duration::Eighth),
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::rest(Duration::Half),
        Note::rest(Duration::Eighth),
    ];
    shifted.parts[0].staves[0].measures[0].voices[1] = vec![
        Note::rest(Duration::Quarter),
        upper,
        Note::rest(Duration::Half),
        Note::rest(Duration::Eighth),
    ];
    let offbeat = analyze_arpeggiated_bars_report(&shifted);
    assert_eq!(offbeat.sonorities[0].beat, 0.5);
    assert_eq!(
        offbeat.sonorities[0].label.rule_id,
        "forward-completed-sonority"
    );

    // F-sharp approaches an otherwise complete C-major chord at beat 0.5.
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::with_alter(Step::F, 4, 1), Duration::Eighth),
        Note::new(Pitch::new(Step::C, 4), Duration::Eighth),
        Note::rest(Duration::Half),
        Note::rest(Duration::Quarter),
    ];
    let changed = analyze_arpeggiated_bars_report(&score);
    assert!(
        changed
            .sonorities
            .iter()
            .all(|item| item.label.rule_id != "forward-completed-sonority")
    );
}

#[test]
fn opt_in_vertical_cadence_uses_bass_and_outer_voice_resolution() {
    let mut score = Score::new("dominant tonic", 120, 4, 4, 0, 2);
    for (measure_index, bass_step, bass_octave, upper_pitches) in [
        (
            0,
            Step::G,
            3,
            vec![
                Pitch::new(Step::B, 4),
                Pitch::new(Step::D, 5),
                Pitch::new(Step::G, 5),
            ],
        ),
        (
            1,
            Step::C,
            3,
            vec![
                Pitch::new(Step::E, 4),
                Pitch::new(Step::G, 4),
                Pitch::new(Step::C, 5),
            ],
        ),
    ] {
        let measure = &mut score.parts[0].staves[0].measures[measure_index];
        measure.voices[0] = vec![Note::new(
            Pitch::new(bass_step, bass_octave),
            Duration::Whole,
        )];
        let mut upper = Note::new(upper_pitches[0].clone(), Duration::Whole);
        upper.pitches.extend(upper_pitches.into_iter().skip(1));
        measure.voices[1] = vec![upper];
    }

    let report = analyze_vertical_cadences_report(&score);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.cadence_candidates.len(), 1);
    let candidate = &report.cadence_candidates[0];
    assert_eq!(candidate.kind, CadenceKind::Authentic);
    assert_eq!(candidate.from.measure, 0);
    assert_eq!(candidate.to.measure, 1);
    assert_eq!(candidate.rule_id, "vertical-dominant-tonic-outer-voices");

    let upper = &mut score.parts[0].staves[0].measures[1].voices[1][0];
    upper.pitches.retain(|pitch| pitch.step != Step::C);
    assert!(
        analyze_vertical_cadences_report(&score)
            .cadence_candidates
            .is_empty()
    );
}

#[test]
fn local_key_windows_keep_physical_measure_addresses() {
    assert!(estimate_local_keys_with_aarden_essen_profile(&Score::default(), 4).is_empty());
    let mut score = Score::new("local keys", 120, 4, 4, 0, 3);
    for measure in &mut score.parts[0].staves[0].measures {
        let mut chord = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
        chord.pitches.push(Pitch::new(Step::E, 4));
        chord.pitches.push(Pitch::new(Step::G, 4));
        measure.voices[0] = vec![chord];
    }
    let keys = estimate_local_keys_with_aarden_essen_profile(&score, 1);
    assert_eq!(keys.len(), 3);
    assert_eq!(keys[0].measure, 0);
    assert_eq!((keys[0].window_start, keys[0].window_end_exclusive), (0, 2));
    assert_eq!((keys[1].window_start, keys[1].window_end_exclusive), (0, 3));
    assert_eq!((keys[2].window_start, keys[2].window_end_exclusive), (1, 3));
    assert!(keys.iter().all(|key| key.profile_correlation.is_finite()));
}

#[test]
fn local_key_path_changes_key_once_and_fills_silent_measures() {
    assert!(estimate_local_key_path_with_aarden_essen_profile(&Score::default()).is_empty());
    let mut score = Score::new("key path", 120, 4, 4, 0, 16);
    let chord = |steps: &[(Step, i8)]| {
        let pitch = |(step, alter): &(Step, i8)| {
            let mut pitch = Pitch::new(step.clone(), 4);
            pitch.alter = *alter;
            pitch
        };
        let mut note = Note::new(pitch(&steps[0]), Duration::Whole);
        note.pitches = steps.iter().map(pitch).collect();
        vec![note]
    };
    let c_major = [
        chord(&[(Step::C, 0), (Step::E, 0), (Step::G, 0)]),
        chord(&[(Step::G, 0), (Step::B, 0), (Step::D, 0), (Step::F, 0)]),
    ];
    let g_major = [
        chord(&[(Step::G, 0), (Step::B, 0), (Step::D, 0)]),
        chord(&[(Step::D, 0), (Step::F, 1), (Step::A, 0)]),
    ];
    let measures = &mut score.parts[0].staves[0].measures;
    for (index, measure) in measures.iter_mut().enumerate() {
        measure.voices[0] = match index {
            8 => Vec::new(),
            0..=7 => c_major[index % 2].clone(),
            _ => g_major[index % 2].clone(),
        };
    }
    // A single stray G-major measure is not worth two key changes.
    measures[3].voices[0] = g_major[1].clone();
    let keys = estimate_local_key_path_with_aarden_essen_profile(&score);
    assert_eq!(keys.len(), 16);
    let fifths: Vec<i8> = keys.iter().map(|key| key.key.fifths).collect();
    let modes: Vec<&str> = keys.iter().map(|key| key.key.mode.as_str()).collect();
    assert!(
        modes.iter().all(|mode| *mode == "major"),
        "{fifths:?} {modes:?}"
    );
    let changes = fifths.windows(2).filter(|pair| pair[0] != pair[1]).count();
    assert_eq!(changes, 1, "{fifths:?}");
    assert_eq!((fifths[0], fifths[15]), (0, 1));
    assert_eq!(fifths[3], 0);
    assert!(
        keys.iter()
            .all(|key| key.rule_id == "aarden-essen-local-key-path")
    );
    assert_eq!((keys[0].window_start, keys[0].window_end_exclusive), (0, 2));

    assert!(estimate_local_key_regions(&Score::default()).is_empty());
    let regions = estimate_local_key_regions(&score);
    assert_eq!(regions.len(), 16);
    let region_fifths: Vec<i8> = regions.iter().map(|key| key.key.fifths).collect();
    assert_eq!((region_fifths[0], region_fifths[15]), (0, 1));
    let region_changes = region_fifths
        .windows(2)
        .filter(|pair| pair[0] != pair[1])
        .count();
    assert_eq!(region_changes, 1, "{region_fifths:?}");
    assert!(
        regions
            .iter()
            .all(|key| key.rule_id == "bellman-budge-local-key-regions"
                && (key.window_start, key.window_end_exclusive) == (key.measure, key.measure + 1))
    );
}

#[test]
fn vertical_sonorities_include_held_notes_across_parts() {
    let mut score = Score::new("vertical", 120, 4, 4, 0, 1);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 3), Duration::Whole)];
    score.parts[1].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::E, 4), Duration::Half),
        Note::new(Pitch::new(Step::F, 4), Duration::Half),
    ];
    score.parts[2].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::G, 4), Duration::Whole)];

    let sonorities = analyze_vertical_sonorities(&score);
    assert_eq!(sonorities.len(), 2);
    assert_eq!((sonorities[0].measure, sonorities[0].beat), (0, 0.0));
    assert_eq!((sonorities[1].measure, sonorities[1].beat), (0, 2.0));
    assert_eq!(sonorities[0].label.chord.root, "C");
    assert_eq!(sonorities[0].label.chord.kind, "major");
    assert_eq!(sonorities[1].label.chord.kind, "suspended-fourth");
    assert!(sonorities.iter().all(|item| item.label.evidence.len() == 3));
}

#[test]
fn vertical_sonorities_preserve_authored_chord_at_its_beat() {
    let mut score = Score::new("authored", 120, 4, 4, 0, 1);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    let mut bass = Note::new(Pitch::new(Step::C, 3), Duration::Quarter);
    bass.chord_symbol = Some({
        let mut value = ChordSymbol::default();
        value.root = "D".to_string();
        value.kind = "minor".to_string();
        value
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![bass];
    score.parts[1].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::E, 4), Duration::Quarter)];
    score.parts[2].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::G, 4), Duration::Quarter)];

    let sonorities = analyze_vertical_sonorities(&score);
    assert_eq!(sonorities.len(), 1);
    assert_eq!(sonorities[0].label.rule_id, "authored-chord-symbol");
    assert_eq!(sonorities[0].label.chord.root, "D");
    assert_eq!(sonorities[0].label.confidence, 100);

    score.parts[0].staves[0].transpose_semitones = -2;
    let key = KeySignature {
        fifths: 0,
        mode: "major".to_string(),
    };
    let transposing = analyze_vertical_sonorities_in_key(&score, &key);
    assert_eq!(transposing[0].label.chord.root, "D");
    assert_eq!(transposing[0].label.roman_numeral, None);
}

#[test]
fn vertical_sonorities_can_use_an_independently_estimated_minor_key() {
    let mut score = Score::new("minor", 120, 4, 4, -3, 1);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    for (part_index, (step, alter)) in [(Step::C, 0), (Step::E, -1), (Step::G, 0)]
        .into_iter()
        .enumerate()
    {
        score.parts[part_index].staves[0].measures[0].voices[0] = vec![Note::new(
            Pitch::with_alter(step, 4, alter),
            Duration::Quarter,
        )];
    }
    let c_minor = KeySignature {
        fifths: -3,
        mode: "minor".to_string(),
    };
    assert_eq!(
        analyze_vertical_sonorities(&score)[0]
            .label
            .roman_numeral
            .as_deref(),
        Some("vi")
    );
    assert_eq!(
        analyze_vertical_sonorities_in_key(&score, &c_minor)[0]
            .label
            .roman_numeral
            .as_deref(),
        Some("i")
    );
}

#[test]
fn vertical_sonorities_report_unequal_part_bar_lengths() {
    let mut score = Score::new("unequal", 120, 4, 4, 0, 2);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    for (part_index, step) in [Step::C, Step::E, Step::G].into_iter().enumerate() {
        score.parts[part_index].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(step, 4), Duration::Quarter)];
    }
    score.parts[2].staves[0].measures[0].actual_length = Some(MeasureLength {
        numerator: 3,
        denominator: 4,
    });
    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.sonorities.iter().all(|item| item.measure != 0));
    assert_eq!(report.timeline_issues[0].part, 2);
    assert_eq!(
        report.timeline_issues[0].kind,
        VerticalTimelineIssueKind::DifferentLength
    );
    assert!(report.timeline_issues.iter().any(|issue| {
        issue.measure == 1 && issue.kind == VerticalTimelineIssueKind::DifferentStart
    }));
    assert_eq!(analyze_vertical_sonorities(&score), report.sonorities);
}

#[test]
fn vertical_harmony_aligns_two_short_bars_with_one_long_bar() {
    let mut score = Score::new("mixed bar partitions", 120, 4, 4, 0, 2);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);

    let mut first_c = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    first_c.tie_start = true;
    let mut second_c = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    second_c.tie_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![first_c];
    score.parts[0].staves[0].measures[1].voices[0] = vec![second_c];

    score.parts[1].staves[0].measures.truncate(1);
    score.parts[1].staves[0].measures[0].actual_length = Some(MeasureLength {
        numerator: 2,
        denominator: 1,
    });
    score.parts[1].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::E, 4), Duration::Breve)];

    for measure in &mut score.parts[2].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::G, 4), Duration::Whole)];
    }

    let key = KeySignature {
        fifths: 0,
        mode: "major".to_string(),
    };
    let report = analyze_vertical_sonorities_in_key_report(&score, &key);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities.len(), 2);
    assert_eq!(
        (report.sonorities[1].measure, report.sonorities[1].beat),
        (1, 0.0)
    );
    assert_eq!(report.sonorities[1].label.chord.root, "C");
    assert_eq!(
        report.sonorities[1].label.roman_numeral.as_deref(),
        Some("I")
    );
    assert!(
        report.sonorities[1]
            .label
            .evidence
            .iter()
            .any(|address| address.part == 1 && address.measure == 0)
    );

    let without_key = analyze_vertical_sonorities_report(&score);
    assert_eq!(without_key.sonorities.len(), 2);
    assert_eq!(
        without_key.sonorities[1].label.roman_numeral.as_deref(),
        Some("I")
    );

    let mut transposing = score.clone();
    transposing.parts[2].staves[0].transpose_semitones = -2;
    for measure in &mut transposing.parts[2].staves[0].measures {
        measure.key_sig = Some(KeySignature {
            fifths: 2,
            mode: "major".to_string(),
        });
        measure.voices[0][0].pitches[0] = Pitch::new(Step::A, 4);
    }
    let converted = analyze_vertical_sonorities_report(&transposing);
    assert_eq!(converted.sonorities.len(), 2);
    assert_eq!(
        converted.sonorities[1].label.roman_numeral.as_deref(),
        Some("I")
    );

    score.parts[2].staves[0].measures[1].key_sig = Some(KeySignature {
        fifths: 1,
        mode: "major".to_string(),
    });
    let conflicting = analyze_vertical_sonorities_report(&score);
    assert_eq!(conflicting.sonorities.len(), 2);
    assert_eq!(
        conflicting.sonorities[0].label.roman_numeral.as_deref(),
        Some("I")
    );
    assert_eq!(conflicting.sonorities[1].label.roman_numeral, None);
}

#[test]
fn vertical_harmony_uses_long_reference_bar_coordinates() {
    let mut score = Score::new("long reference bar", 120, 4, 4, 0, 2);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    score.parts[0].staves[0].measures.truncate(1);
    score.parts[0].staves[0].measures[0].actual_length = Some(MeasureLength {
        numerator: 2,
        denominator: 1,
    });
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Breve)];
    for measure_index in 0..2 {
        score.parts[1].staves[0].measures[measure_index].voices[0] =
            vec![Note::new(Pitch::new(Step::E, 4), Duration::Whole)];
        score.parts[2].staves[0].measures[measure_index].voices[0] =
            vec![Note::new(Pitch::new(Step::G, 4), Duration::Whole)];
    }

    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities.len(), 2);
    assert_eq!(
        (report.sonorities[1].measure, report.sonorities[1].beat),
        (0, 4.0)
    );
    assert_eq!(report.sonorities[1].label.chord.root, "C");
    assert_eq!(report.sonorities[1].label.address.measure, 1);
}

#[test]
fn vertical_sonorities_do_not_relabel_a_fully_tied_barline() {
    let mut score = Score::new("ties", 120, 4, 4, 0, 2);
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    first
        .pitches
        .extend([Pitch::new(Step::E, 4), Pitch::new(Step::G, 4)]);
    first.set_pitch_ties(&[true, true, true], &[false, false, false]);
    let mut second = first.clone();
    second.set_pitch_ties(&[false, false, false], &[true, true, true]);
    score.parts[0].staves[0].measures[0].voices[0] = vec![first];
    score.parts[0].staves[0].measures[1].voices[0] = vec![second];
    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities.len(), 1);
    assert_eq!(report.sonorities[0].measure, 0);
    let opt_in = analyze_arpeggiated_bars_report(&score);
    assert_eq!(opt_in.sonorities.len(), 1);
    assert_eq!(opt_in.sonorities[0].measure, 0);
}

#[test]
fn vertical_harmony_recognizes_tie_across_voices() {
    let mut score = Score::new("voice crossing tie", 120, 4, 4, 0, 2);
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    first
        .pitches
        .extend([Pitch::new(Step::E, 4), Pitch::new(Step::G, 4)]);
    first.set_pitch_ties(&[true, true, true], &[false, false, false]);
    let mut second = first.clone();
    second.set_pitch_ties(&[false, false, false], &[true, true, true]);
    score.parts[0].staves[0].measures[0].voices[0] = vec![first];
    score.parts[0].staves[0].measures[1].voices[1] = vec![second];

    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities.len(), 1);
    assert_eq!(report.sonorities[0].measure, 0);
}

#[test]
fn cross_staff_tie_uses_explicit_source_location() {
    let mut score = Score::new("staff crossing tie", 120, 4, 4, 0, 2);
    let other_staff = score.parts[0].staves[0].clone();
    score.parts[0].staves.push(other_staff);
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    first
        .pitches
        .extend([Pitch::new(Step::E, 4), Pitch::new(Step::G, 4)]);
    first.set_pitch_ties(&[true, true, true], &[false, false, false]);
    let mut second = first.clone();
    second.set_pitch_ties(&[false, false, false], &[true, true, true]);
    let source = {
        let mut value = acorde_core::TieSourceLocation::default();
        value.measures = -1;
        value.staves = -1;
        value.fractions = Some("3/4".to_string());
        value
    };
    second.pitch_tie_sources = vec![Some(source); 3];
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::rest(Duration::Quarter),
        Note::rest(Duration::Quarter),
        Note::rest(Duration::Quarter),
        first,
    ];
    score.parts[0].staves[1].measures[1].voices[0] = vec![second];

    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities.len(), 1);
    assert_eq!(report.sonorities[0].beat, 3.0);

    for source in &mut score.parts[0].staves[1].measures[1].voices[0][0].pitch_tie_sources {
        source.as_mut().expect("source exists").staves = 0;
    }
    let invalid_source = analyze_vertical_sonorities_report(&score);
    assert_eq!(invalid_source.sonorities.len(), 2);
    assert_eq!(invalid_source.sonorities[1].measure, 1);
}

#[test]
fn partial_or_dangling_ties_keep_new_harmonic_attacks() {
    let mut score = Score::new("partial ties", 120, 4, 4, 0, 2);
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    first
        .pitches
        .extend([Pitch::new(Step::E, 4), Pitch::new(Step::G, 4)]);
    first.set_pitch_ties(&[true, false, false], &[false, false, false]);
    let mut second = first.clone();
    second.set_pitch_ties(&[false, false, false], &[true, false, false]);
    score.parts[0].staves[0].measures[0].voices[0] = vec![first];
    score.parts[0].staves[0].measures[1].voices[0] = vec![second.clone()];
    let report = analyze_vertical_sonorities_report(&score);
    assert_eq!(report.sonorities.len(), 2);
    assert_eq!(report.sonorities[1].measure, 1);

    score.parts[0].staves[0].measures[0].voices[0][0]
        .set_pitch_ties(&[false, false, false], &[false, false, false]);
    second.set_pitch_ties(&[false, false, false], &[true, true, true]);
    score.parts[0].staves[0].measures[1].voices[0] = vec![second];
    let report = analyze_vertical_sonorities_report(&score);
    assert_eq!(report.sonorities.len(), 2);
}

#[test]
fn tie_end_in_newly_used_voice_is_an_attack_without_a_predecessor() {
    let mut score = Score::new("new voice", 120, 4, 4, 0, 2);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    note.pitches
        .extend([Pitch::new(Step::E, 4), Pitch::new(Step::G, 4)]);
    note.set_pitch_ties(&[false, false, false], &[true, true, true]);
    score.parts[0].staves[0].measures[1].voices[1] = vec![note];

    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities.len(), 1);
    assert_eq!(report.sonorities[0].measure, 1);
    assert_eq!(report.sonorities[0].label.address.voice, 1);
}

#[test]
fn instrument_change_breaks_a_written_pitch_tie_for_harmony() {
    let mut score = Score::new("changed sounding pitch", 120, 4, 4, 0, 2);
    let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
    first
        .pitches
        .extend([Pitch::new(Step::E, 4), Pitch::new(Step::G, 4)]);
    first.set_pitch_ties(&[true, true, true], &[false, false, false]);
    let mut second = first.clone();
    second.set_pitch_ties(&[false, false, false], &[true, true, true]);
    score.parts[0].staves[0].measures[0].voices[0] = vec![first];
    score.parts[0].staves[0].measures[1].voices[0] = vec![second];
    let mut clarinet = acorde_core::InstrumentDefinition::new("clarinet", "Clarinet");
    clarinet.transpose_semitones = -2;
    score.parts[0].staves[0].measures[1].instrument_change = Some(clarinet);

    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities.len(), 2);
    assert_eq!(report.sonorities[0].label.chord.root, "C");
    assert_eq!(report.sonorities[1].label.chord.root, "Bb");
}

#[test]
fn new_attack_combines_with_tied_pitches_across_parts() {
    let mut score = Score::new("held harmony", 120, 4, 4, 0, 2);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    for (part_index, step) in [Step::C, Step::E, Step::G].into_iter().enumerate() {
        let mut first = Note::new(Pitch::new(step, 4), Duration::Whole);
        let mut second = first.clone();
        if part_index < 2 {
            first.tie_start = true;
            second.tie_end = true;
        }
        score.parts[part_index].staves[0].measures[0].voices[0] = vec![first];
        score.parts[part_index].staves[0].measures[1].voices[0] = vec![second];
    }
    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.timeline_issues.is_empty());
    let second = report
        .sonorities
        .iter()
        .find(|sonority| sonority.measure == 1)
        .expect("the new G attack triggers a sonority");
    assert_eq!(second.label.evidence.len(), 3);
    assert_eq!(second.label.address.part, 2);
}

#[test]
fn vertical_harmony_uses_concert_pitches_for_transposing_parts() {
    let mut score = Score::new("clarinet and piano", 120, 4, 4, 0, 1);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    score.parts[0].staves[0].transpose_semitones = -2;
    for (part_index, step) in [Step::D, Step::E, Step::G].into_iter().enumerate() {
        score.parts[part_index].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(step, 4), Duration::Quarter)];
    }
    let key = KeySignature {
        fifths: 0,
        mode: "major".to_string(),
    };
    let in_key = analyze_vertical_sonorities_in_key_report(&score, &key);
    assert!(in_key.timeline_issues.is_empty());
    assert_eq!(in_key.sonorities.len(), 1);
    assert_eq!(in_key.sonorities[0].label.chord.root, "C");
    assert_eq!(
        in_key.sonorities[0].label.roman_numeral.as_deref(),
        Some("I")
    );

    let without_concert_key = analyze_vertical_sonorities_report(&score);
    assert_eq!(without_concert_key.sonorities[0].label.chord.root, "C");
    assert_eq!(without_concert_key.sonorities[0].label.roman_numeral, None);

    score.parts[0].staves[0].measures[0].key_sig = Some(KeySignature {
        fifths: 2,
        mode: "major".to_string(),
    });
    let reconciled = analyze_vertical_sonorities_report(&score);
    assert_eq!(
        reconciled.sonorities[0].label.roman_numeral.as_deref(),
        Some("I")
    );

    let mut silent = score.parts[1].clone();
    silent.staves[0].measures[0].voices[0] = vec![Note::rest(Duration::Whole)];
    silent.staves[0].measures[0].key_sig = Some(KeySignature {
        fifths: 1,
        mode: "major".to_string(),
    });
    score.parts.push(silent);
    let silent_conflict = analyze_vertical_sonorities_report(&score);
    assert_eq!(
        silent_conflict.sonorities[0].label.roman_numeral.as_deref(),
        Some("I")
    );

    score.parts[1].staves[0].measures[0].key_sig = Some(KeySignature {
        fifths: 1,
        mode: "major".to_string(),
    });
    let conflicting = analyze_vertical_sonorities_report(&score);
    assert_eq!(conflicting.sonorities[0].label.roman_numeral, None);
}

#[test]
fn vertical_harmony_uses_measure_instrument_change() {
    let mut score = Score::new("changing instrument", 120, 4, 4, 0, 2);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    let mut clarinet = acorde_core::InstrumentDefinition::new("clarinet", "Clarinet");
    clarinet.transpose_semitones = -2;
    score.parts[0].instrument = Some(clarinet);
    score.parts[0].staves[0].measures[1].instrument_change =
        Some(acorde_core::InstrumentDefinition::new("piano", "Piano"));
    for (part_index, (part, step)) in score
        .parts
        .iter_mut()
        .zip([Step::D, Step::E, Step::G])
        .enumerate()
    {
        for (measure_index, measure) in part.staves[0].measures.iter_mut().enumerate() {
            let written = if measure_index == 1 && part_index == 0 {
                Step::C
            } else {
                step.clone()
            };
            measure.voices[0] = vec![Note::new(Pitch::new(written, 4), Duration::Quarter)];
        }
    }
    let key = KeySignature {
        fifths: 0,
        mode: "major".to_string(),
    };
    let report = analyze_vertical_sonorities_in_key_report(&score, &key);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities.len(), 2);
    assert!(
        report
            .sonorities
            .iter()
            .all(|item| item.label.chord.root == "C")
    );

    score.parts[0].staves[0].measures[0].key_sig = Some(KeySignature {
        fifths: 2,
        mode: "major".to_string(),
    });
    let ambiguous = analyze_vertical_sonorities_report(&score);
    assert_eq!(
        ambiguous.sonorities[0].label.roman_numeral.as_deref(),
        Some("I")
    );
    assert_eq!(ambiguous.sonorities[1].label.roman_numeral, None);

    score.parts[0].staves[0].measures[1].key_sig = Some(key);
    let reconciled = analyze_vertical_sonorities_report(&score);
    assert_eq!(
        reconciled.sonorities[1].label.roman_numeral.as_deref(),
        Some("I")
    );
}

#[test]
fn e_flat_instrument_keeps_concert_chord_spelling() {
    let mut score = Score::new("alto sax and piano", 120, 4, 4, 0, 1);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    score.parts[0].staves[0].transpose_semitones = -9;
    for (part_index, pitch) in [
        Pitch::new(Step::C, 5),
        Pitch::new(Step::G, 4),
        Pitch::with_alter(Step::B, 4, -1),
    ]
    .into_iter()
    .enumerate()
    {
        score.parts[part_index].staves[0].measures[0].voices[0] =
            vec![Note::new(pitch, Duration::Quarter)];
    }
    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.timeline_issues.is_empty());
    assert_eq!(report.sonorities[0].label.chord.root, "Eb");
}

#[test]
fn unrepresentable_concert_pitch_omits_the_measure() {
    let mut score = Score::new("out of range", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].transpose_semitones = 12;
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::B, 127), Duration::Quarter)];

    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.sonorities.is_empty());
    assert_eq!(
        report.timeline_issues[0].kind,
        VerticalTimelineIssueKind::UnrepresentableConcertPitch
    );
}

#[test]
fn vertical_sonorities_report_invalid_and_overfull_voice_timing() {
    let mut score = Score::default();
    score.parts[0].staves[0].measures[0].voices[0] = (0..5)
        .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
        .collect();
    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.sonorities.is_empty());
    assert_eq!(
        report.timeline_issues[0].kind,
        VerticalTimelineIssueKind::OverfullVoice
    );

    let mut malformed = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    malformed.tuplet = Some(TupletInfo {
        actual_notes: 0,
        normal_notes: 2,
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![malformed];
    let report = analyze_vertical_sonorities_report(&score);
    assert!(report.sonorities.is_empty());
    assert_eq!(
        report.timeline_issues[0].kind,
        VerticalTimelineIssueKind::InvalidNoteDuration
    );

    score.parts[0].staves[0].measures[0].voices[0].clear();
    score.parts[0].staves[0].measures[0].actual_length = Some(MeasureLength {
        numerator: 1,
        denominator: 0,
    });
    let report = analyze_vertical_sonorities_report(&score);
    assert_eq!(
        report.timeline_issues[0].kind,
        VerticalTimelineIssueKind::InvalidLength
    );
}

#[test]
fn authored_chord_symbol_wins_with_source_address_provenance() {
    use acorde_core::ChordSymbol;

    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.chord_symbol = Some({
        let mut value = ChordSymbol::default();
        value.root = "F".to_owned();
        value.kind = "dominant".to_owned();
        value.bass = Some("A".to_owned());
        value.harmonic_degree = Some("4".to_owned());
        value.harmony_function = Some("D".to_owned());
        value
    });
    voice.push(note);

    let result = analyze_score(&score);
    assert_eq!(result.chords.len(), 1);
    assert_eq!(result.chords[0].rule_id, "authored-chord-symbol");
    assert_eq!(result.chords[0].address.note, 0);
    assert_eq!(
        result.chords[0].evidence,
        vec![result.chords[0].address.clone()]
    );
    assert_eq!(chord_name(&result.chords[0].chord), "F7/A");
    assert_eq!(result.chords[0].name, "F7/A");
    let finding = analysis_provenance(&result, &result.chords[0].address)
        .into_iter()
        .find(|finding| finding.category == AnalysisCategory::Chords)
        .expect("authored chord provenance");
    assert_eq!(finding.label.as_deref(), Some("F7/A"));
}

#[test]
fn chord_name_preserves_authored_degree_extensions() {
    use acorde_core::{ChordDegree, ChordSymbol};

    let chord = {
        let mut value = ChordSymbol::default();
        value.root = "C".to_owned();
        value.kind = "dominant".to_owned();
        value.degrees = vec![
            ChordDegree {
                value: 9,
                alter: 1,
                kind: "add".to_owned(),
            },
            ChordDegree {
                value: 5,
                alter: -1,
                kind: "alter".to_owned(),
            },
            ChordDegree {
                value: 3,
                alter: 0,
                kind: "subtract".to_owned(),
            },
        ];
        value
    };

    assert_eq!(chord_name(&chord), "C7add#9b5no3");
}

#[test]
fn provenance_returns_stable_explanations_for_a_note() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
    voice.push(Note::new(Pitch::new(Step::E, 4), Duration::Quarter));
    voice.push(Note::new(Pitch::new(Step::G, 4), Duration::Quarter));
    let address = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    let findings = analysis_provenance(&analyze_score(&score), &address);
    let chord = findings
        .iter()
        .find(|finding| finding.category == AnalysisCategory::Chords)
        .expect("chord provenance");
    assert_eq!(chord.rule_id, "pitch-class-template");
    assert_eq!(chord.label.as_deref(), Some("C"));
    assert_eq!(chord.evidence[0], address);
    assert!(findings.windows(2).all(|pair| {
        (analysis_category_rank(pair[0].category), &pair[0].rule_id)
            <= (analysis_category_rank(pair[1].category), &pair[1].rule_id)
    }));
}

#[test]
fn change_explanation_combines_diff_and_before_after_provenance() {
    let mut previous_score = Score::default();
    let voice = &mut previous_score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [Step::C, Step::E, Step::G] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
    }
    let previous = analyze_score(&previous_score);
    let mut current_score = previous_score.clone();
    current_score.parts[0].staves[0].measures[0].voices[0][1] =
        Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
    let current = analyze_score(&current_score);
    let address = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 1,
    };

    let explanation = explain_analysis_change(&previous, &current, &address);
    assert!(!explanation.diff.is_empty());
    assert!(!explanation.previous.is_empty());
    assert!(!explanation.current.is_empty());
}

#[test]
fn analysis_has_stable_score_fingerprint() {
    let score = Score::default();
    let repeated = analyze_score(&score);
    assert_eq!(repeated.score_fingerprint, score_fingerprint(&score));
    assert_eq!(
        repeated.score_fingerprint,
        analyze_score(&score).score_fingerprint
    );

    let mut changed = score.clone();
    changed.metadata.title = "Changed".to_string();
    assert_ne!(repeated.score_fingerprint, score_fingerprint(&changed));
}

#[test]
fn fingerprint_uses_fnv1a_byte_order() {
    assert_eq!(fnv1a64(b"hello"), 0xa430d84680aabd0b);
}

#[test]
fn cache_key_includes_schema_and_score_identity() {
    let result = analyze_score(&Score::default());
    assert!(result.cache_key().starts_with("analysis-v14-fnv1a64-"));
    assert_eq!(result.cache_key(), analysis_cache_key(&Score::default()));
    let mut changed = result.clone();
    changed.schema_version = ANALYSIS_SCHEMA_VERSION + 1;
    assert_ne!(result.cache_key(), changed.cache_key());
}

#[test]
fn analysis_cache_reuses_identical_score_and_misses_after_edit() {
    let score = Score::default();
    let mut cache = AnalysisCache::with_capacity(2).unwrap();
    let first = cache.analyze(&score);
    assert_eq!(cache.len(), 1);
    assert!(cache.get(&score).is_some());
    let second = cache.analyze(&score);
    assert_eq!(first, second);

    let mut changed = score.clone();
    changed.metadata.title = "changed".to_owned();
    assert!(cache.get(&changed).is_none());
    let changed_result = cache.analyze(&changed);
    assert_ne!(first.score_fingerprint, changed_result.score_fingerprint);
    assert_eq!(cache.len(), 2);
}

#[test]
fn analysis_cache_eviction_is_bounded_and_deterministic() {
    let mut cache = AnalysisCache::with_capacity(1).unwrap();
    let first = Score::default();
    let mut second = first.clone();
    second.metadata.title = "second".to_owned();
    cache.analyze(&first);
    cache.analyze(&second);
    assert_eq!(cache.len(), 1);
    assert!(cache.get(&first).is_none());
    assert!(cache.get(&second).is_some());
}

#[test]
fn analysis_cache_batch_preserves_order_and_reuses_duplicate_scores() {
    let first = Score::default();
    let mut second = first.clone();
    second.metadata.title = "second".to_owned();
    let mut cache = AnalysisCache::with_capacity(2).unwrap();
    let results = cache.analyze_batch(&[second.clone(), first.clone(), second.clone()]);

    assert_eq!(results.len(), 3);
    assert_eq!(results[0].score_fingerprint, results[2].score_fingerprint);
    assert_ne!(results[0].score_fingerprint, results[1].score_fingerprint);
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.stats(), AnalysisCacheStats { hits: 1, misses: 2 });
    cache.reset_stats();
    assert_eq!(cache.stats(), AnalysisCacheStats::default());
    assert!(cache.get(&first).is_some());
}

#[test]
fn analysis_cache_invalidates_one_score_without_affecting_others() {
    let first = Score::default();
    let mut second = first.clone();
    second.metadata.title = "second".to_owned();
    let mut cache = AnalysisCache::with_capacity(2).unwrap();
    cache.analyze_batch(&[first.clone(), second.clone()]);

    assert!(cache.invalidate(&first));
    assert!(!cache.invalidate(&first));
    assert!(cache.get(&first).is_none());
    assert!(cache.get(&second).is_some());
    assert_eq!(cache.len(), 1);
}

#[test]
fn analysis_cache_analyze_after_edit_reclaims_previous_snapshot() {
    let previous = Score::default();
    let mut current = previous.clone();
    current.metadata.title = "edited".to_owned();
    let mut cache = AnalysisCache::with_capacity(2).unwrap();
    cache.analyze(&previous);

    let result = cache.analyze_after_edit(&previous, &current);
    assert!(result.matches_score(&current));
    assert!(cache.get(&previous).is_none());
    assert!(cache.get(&current).is_some());
    assert_eq!(cache.len(), 1);
}

#[test]
fn analysis_cache_analyze_after_noop_edit_reuses_existing_result() {
    let score = Score::default();
    let mut cache = AnalysisCache::with_capacity(1).unwrap();
    cache.analyze(&score);
    cache.reset_stats();

    let result = cache.analyze_after_edit(&score, &score);
    assert!(result.matches_score(&score));
    assert_eq!(cache.stats(), AnalysisCacheStats { hits: 1, misses: 0 });
    assert_eq!(cache.len(), 1);
}

#[test]
fn analysis_cache_edit_with_diff_returns_result_and_changed_categories() {
    let previous = Score::default();
    let mut current = previous.clone();
    let voice = &mut current.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [Step::C, Step::E, Step::G] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
    }
    let previous_result = analyze_score(&previous);
    let mut cache = AnalysisCache::with_capacity(2).unwrap();
    cache.analyze(&previous);

    let edited = cache.analyze_after_edit_with_diff(&previous, &previous_result, &current);
    assert!(edited.analysis.matches_score(&current));
    assert_eq!(edited.diff.changed_categories[0], AnalysisCategory::Chords);
    assert!(
        edited
            .diff
            .changed_categories
            .contains(&AnalysisCategory::Intervals)
    );
    assert!(cache.get(&previous).is_none());
    assert!(cache.get(&current).is_some());

    cache.reset_stats();
    let no_op = cache.analyze_after_edit_with_diff(&current, &edited.analysis, &current);
    assert!(no_op.diff.is_empty());
    assert_eq!(cache.stats(), AnalysisCacheStats { hits: 1, misses: 0 });
}

#[test]
fn selected_analysis_reuses_unchanged_categories_and_rebinds_identity() {
    let previous = Score::default();
    let previous_result = analyze_score(&previous);
    let mut current = previous.clone();
    current.metadata.title = "edited".to_owned();
    let mut cache = AnalysisCache::with_capacity(2).unwrap();
    let result = cache.analyze_selected_after_edit(&previous, &previous_result, &current, &[]);

    assert!(result.matches_score(&current));
    assert_eq!(result.chords, previous_result.chords);
    assert_ne!(result.score_fingerprint, previous_result.score_fingerprint);
    assert_eq!(cache.stats(), AnalysisCacheStats { hits: 0, misses: 1 });
}

#[test]
fn hinted_analysis_uses_clean_hint_without_recomputing_categories() {
    let previous = Score::default();
    let previous_result = analyze_score(&previous);
    let mut current = previous.clone();
    current.metadata.title = "edited".to_owned();
    let hint = ChangeHint {
        scope: acorde_core::ChangeScope::Global,
        layout_dirty: false,
        playback_dirty: false,
    };
    let mut cache = AnalysisCache::with_capacity(2).unwrap();
    let edited = cache.analyze_after_edit_with_hint(&previous, &previous_result, &current, &hint);

    assert!(edited.diff.is_empty());
    assert!(edited.analysis.matches_score(&current));
    assert_eq!(edited.analysis.chords, previous_result.chords);
}

#[test]
fn analysis_cache_rejects_zero_capacity() {
    assert!(matches!(
        AnalysisCache::with_capacity(0),
        Err(AnalysisCacheError::ZeroCapacity)
    ));
}

#[test]
fn analysis_result_rejects_a_different_score() {
    let score = Score::default();
    let result = analyze_score(&score);
    assert!(result.matches_score(&score));
    let mut changed = score.clone();
    changed.metadata.title = "Changed".to_string();
    assert!(!result.matches_score(&changed));
}

#[test]
fn analysis_diff_is_empty_for_identical_results() {
    let result = analyze_score(&Score::default());
    let diff = diff_analysis(&result, &result);
    assert!(diff.is_empty());
    assert_eq!(diff.previous_score_fingerprint, result.score_fingerprint);
    assert_eq!(diff.current_score_fingerprint, result.score_fingerprint);
}

#[test]
fn analysis_diff_keeps_score_identity_separate_from_category_changes() {
    let mut first_score = Score::default();
    first_score.metadata.title = "first".to_owned();
    let mut second_score = first_score.clone();
    second_score.metadata.title = "second".to_owned();
    let diff = diff_analysis(&analyze_score(&first_score), &analyze_score(&second_score));

    assert!(diff.is_empty());
    assert!(diff.changed_categories.is_empty());
    assert_ne!(
        diff.previous_score_fingerprint,
        diff.current_score_fingerprint
    );
}

#[test]
fn analysis_diff_reports_changed_categories_in_stable_order() {
    let previous = analyze_score(&Score::default());
    let mut changed_score = Score::default();
    let voice = &mut changed_score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [Step::C, Step::E, Step::G] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
    }
    let current = analyze_score(&changed_score);
    let diff = diff_analysis(&previous, &current);

    assert!(!diff.is_empty());
    assert_eq!(diff.changed_categories[0], AnalysisCategory::Chords);
    assert!(
        diff.changed_categories
            .contains(&AnalysisCategory::Intervals)
    );
}

#[test]
fn affected_categories_are_conservative_and_stable() {
    let clean = ChangeHint {
        scope: acorde_core::ChangeScope::Global,
        layout_dirty: false,
        playback_dirty: false,
    };
    assert!(affected_categories_for_change_hint(&clean).is_empty());

    let dirty = ChangeHint {
        scope: acorde_core::ChangeScope::Measures {
            part: 0,
            staff: 0,
            start: 1,
            end: 2,
        },
        layout_dirty: false,
        playback_dirty: true,
    };
    assert_eq!(
        affected_categories_for_change_hint(&dirty),
        vec![
            AnalysisCategory::Chords,
            AnalysisCategory::Intervals,
            AnalysisCategory::KeyEstimates,
            AnalysisCategory::CadenceCandidates,
            AnalysisCategory::VoiceLeading,
            AnalysisCategory::SatbDiagnostics,
            AnalysisCategory::Motifs,
            AnalysisCategory::PhraseBoundaries,
        ]
    );
}

#[test]
fn refresh_plan_separates_local_and_global_dependencies() {
    let hint = ChangeHint {
        scope: acorde_core::ChangeScope::Measures {
            part: 1,
            staff: 2,
            start: 3,
            end: 4,
        },
        layout_dirty: true,
        playback_dirty: true,
    };
    let plan = analysis_refresh_plan(&hint);
    assert_eq!(
        plan.region,
        Some(AnalysisRegion {
            part: 1,
            staff: 2,
            start_measure: 3,
            end_measure: 4,
        })
    );
    assert!(plan.local_categories.contains(&AnalysisCategory::Chords));
    assert!(
        plan.local_categories
            .contains(&AnalysisCategory::CadenceCandidates)
    );
    assert_eq!(
        plan.global_categories,
        vec![AnalysisCategory::KeyEstimates, AnalysisCategory::Motifs]
    );
    assert_eq!(plan.context_before, 1);
    assert_eq!(plan.context_after, 1);
}

#[test]
fn chord_region_keeps_outside_results_and_refreshes_inside() {
    let mut score = Score::default();
    for measure in score.parts[0].staves[0].measures.iter_mut().take(2) {
        let voice = &mut measure.voices[0];
        voice.clear();
        for step in [Step::C, Step::E, Step::G] {
            voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
        }
    }
    let region = AnalysisRegion {
        part: 0,
        staff: 0,
        start_measure: 0,
        end_measure: 1,
    };
    let chords = analyze_chords_in_region(&score, Some(&region));
    assert_eq!(chords.len(), 1);
    assert_eq!(chords[0].address.measure, 0);
}

#[test]
fn local_analysis_refresh_matches_full_pass_after_a_middle_measure_edit() {
    let mut score = Score::default();
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = [Step::C, Step::E, Step::G]
            .into_iter()
            .map(|step| Note::new(Pitch::new(step, 4), Duration::Quarter))
            .collect();
        measure.voices[1] = [Step::G, Step::A, Step::B]
            .into_iter()
            .map(|step| Note::new(Pitch::new(step, 3), Duration::Quarter))
            .collect();
    }
    let before = analyze_score(&score);
    score.parts[0].staves[0].measures[1].voices[0][1] =
        Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
    score.parts[0].staves[0].measures[1].voices[1][1] =
        Note::new(Pitch::new(Step::F, 3), Duration::Quarter);
    let region = AnalysisRegion {
        part: 0,
        staff: 0,
        start_measure: 1,
        end_measure: 2,
    };
    let refreshed = analyze_selected_categories_in_region(
        &score,
        &before,
        &[
            AnalysisCategory::Chords,
            AnalysisCategory::Intervals,
            AnalysisCategory::VoiceLeading,
        ],
        Some(&region),
    );
    let full = analyze_score(&score);
    assert_eq!(refreshed.chords, full.chords);
    assert_eq!(refreshed.intervals, full.intervals);
    assert_eq!(refreshed.voice_leading, full.voice_leading);
    assert_eq!(refreshed.key_estimates, before.key_estimates);
}

#[test]
fn interval_region_includes_boundary_observations() {
    let mut score = Score::default();
    for measure in score.parts[0].staves[0].measures.iter_mut().take(2) {
        let voice = &mut measure.voices[0];
        voice.clear();
        voice.push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
        voice.push(Note::new(Pitch::new(Step::D, 4), Duration::Quarter));
    }
    let region = AnalysisRegion {
        part: 0,
        staff: 0,
        start_measure: 0,
        end_measure: 1,
    };
    let intervals = analyze_intervals_in_region(&score, Some(&region));
    assert_eq!(intervals.len(), 1);
    assert_eq!(intervals[0].from.measure, 0);
}

#[test]
fn voice_leading_region_limits_measure_traversal() {
    let mut score = Score::default();
    for measure in score.parts[0].staves[0].measures.iter_mut().take(2) {
        measure.voices[0].clear();
        measure.voices[1].clear();
        measure.voices[0].push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
        measure.voices[1].push(Note::new(Pitch::new(Step::G, 3), Duration::Quarter));
        measure.voices[0].push(Note::new(Pitch::new(Step::D, 4), Duration::Quarter));
        measure.voices[1].push(Note::new(Pitch::new(Step::A, 3), Duration::Quarter));
    }
    let region = AnalysisRegion {
        part: 0,
        staff: 0,
        start_measure: 1,
        end_measure: 2,
    };
    let observations = analyze_voice_leading_in_region(&score, Some(&region));
    assert_eq!(observations.len(), 1);
    assert_eq!(observations[0].upper.measure, 1);
}

#[test]
fn interval_observation_preserves_direction_and_evidence() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
    voice.push(Note::new(Pitch::new(Step::G, 4), Duration::Quarter));
    let intervals = analyze_intervals(&score);
    assert_eq!(intervals.len(), 1);
    assert_eq!(intervals[0].semitones, 7);
    assert_eq!(intervals[0].diatonic_steps, 4);
    assert_eq!(intervals[0].evidence.len(), 2);
}

#[test]
fn interval_analysis_treats_rests_as_melodic_boundaries() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
    voice.push(Note::rest(Duration::Quarter));
    voice.push(Note::new(Pitch::new(Step::G, 4), Duration::Quarter));

    assert!(analyze_intervals(&score).is_empty());
}

#[test]
fn interval_observation_preserves_exact_microtonal_distance() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(Note::new(
        Pitch::try_with_microtone(Step::C, 4, 0, 25).expect("valid microtone"),
        Duration::Quarter,
    ));
    voice.push(Note::new(Pitch::new(Step::D, 4), Duration::Quarter));

    let intervals = analyze_intervals(&score);
    assert_eq!(intervals.len(), 1);
    assert_eq!(intervals[0].semitones, 2);
    assert_eq!(intervals[0].cents, 175);
}

#[test]
fn key_estimates_report_duration_weighted_coverage() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(Note::new(Pitch::new(Step::C, 4), Duration::Whole));
    voice.push(Note::new(Pitch::new(Step::D, 4), Duration::Eighth));

    let estimates = estimate_keys(&score);
    assert!(!estimates.is_empty());
    assert!(estimates.iter().all(|estimate| {
        (estimate.total_duration_beats - 4.5).abs() < f64::EPSILON
            && estimate.weighted_covered_beats <= estimate.total_duration_beats
            && estimate.rule_id == "duration-weighted-diatonic-pitch-coverage"
    }));
}

#[test]
fn does_not_invent_label_for_unknown_pitch_set() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [Step::C, Step::C] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
    }
    assert!(analyze_chords(&score).chords.is_empty());
}

#[test]
fn preserves_relative_major_minor_key_ambiguity() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [
        Step::C,
        Step::D,
        Step::E,
        Step::F,
        Step::G,
        Step::A,
        Step::B,
    ] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
    }
    let estimates = estimate_keys(&score);
    assert!(
        estimates
            .iter()
            .any(|estimate| estimate.key.display_name() == "C major")
    );
    assert!(
        estimates
            .iter()
            .any(|estimate| estimate.key.display_name() == "A minor")
    );
    assert!(estimates.iter().all(|estimate| estimate.confidence == 100));
}

#[test]
fn tonal_profile_ranks_minor_center_without_discarding_legacy_candidates() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for (step, duration) in [
        (Step::A, Duration::Whole),
        (Step::C, Duration::Quarter),
        (Step::E, Duration::Quarter),
        (Step::A, Duration::Whole),
    ] {
        voice.push(Note::new(Pitch::new(step, 4), duration));
    }

    let estimates = estimate_keys(&score);
    let original_keys: Vec<_> = estimates
        .iter()
        .map(|estimate| estimate.key.display_name())
        .collect();
    assert!(original_keys.contains(&"C major".to_string()));
    assert!(original_keys.contains(&"A minor".to_string()));
    let ranked = estimate_keys_with_tonal_profile(&score);
    assert_eq!(ranked[0].key.display_name(), "A minor");
    assert_eq!(ranked.len(), original_keys.len());
    assert!(
        ranked
            .iter()
            .all(|estimate| estimate.rule_id.ends_with("krumhansl-profile-ranking"))
    );
}

#[test]
fn tonal_profile_does_not_round_microtones_into_key_evidence() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(Note::new(Pitch::new(Step::A, 4), Duration::Quarter));
    voice.push(Note::new(
        Pitch::with_microtone(Step::C, 5, 0, 25),
        Duration::Quarter,
    ));
    let original = estimate_keys(&score);
    assert_eq!(estimate_keys_with_tonal_profile(&score), original);
}

#[test]
fn aarden_essen_profile_keeps_candidates_discarded_by_coverage() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [
        Step::A,
        Step::B,
        Step::C,
        Step::D,
        Step::E,
        Step::F,
        Step::G,
    ] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
    }
    let coverage = estimate_keys(&score);
    let full = estimate_keys_with_aarden_essen_profile(&score);
    assert!(coverage.len() < full.len());
    assert_eq!(full.len(), 30);
    assert!(
        full.iter()
            .any(|estimate| estimate.key.display_name() == "A major")
    );
    assert!(
        full.iter().all(|estimate| {
            estimate.rule_id == "duration-weighted-aarden-essen-profile-ranking"
        })
    );
}

#[test]
fn aarden_essen_profile_falls_back_on_microtones() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(Note::new(Pitch::new(Step::A, 4), Duration::Quarter));
    voice.push(Note::new(
        Pitch::with_microtone(Step::C, 5, 0, 25),
        Duration::Quarter,
    ));
    assert_eq!(
        estimate_keys_with_aarden_essen_profile(&score),
        estimate_keys(&score)
    );
}

#[test]
fn returns_no_key_for_empty_score() {
    assert!(estimate_keys(&Score::default()).is_empty());
}

#[test]
fn batch_and_stream_preserve_score_order() {
    let scores = vec![Score::default(), Score::default()];
    let batch = analyze_batch(&scores);
    let streamed: Vec<_> = analyze_stream(scores.clone()).collect();
    assert_eq!(batch, streamed);
    assert_eq!(batch.len(), scores.len());
}

#[test]
fn detects_authentic_cadence_from_adjacent_measures() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for (step, octave) in [(Step::G, 3), (Step::B, 3), (Step::D, 4)] {
        voice.push(Note::new(Pitch::new(step, octave), Duration::Quarter));
    }
    let voice = &mut score.parts[0].staves[0].measures[1].voices[0];
    voice.clear();
    for step in [Step::C, Step::E, Step::G] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
    }
    let result = analyze_score(&score);
    assert_eq!(result.cadence_candidates.len(), 1);
    assert_eq!(result.cadence_candidates[0].kind, CadenceKind::Authentic);
    assert_eq!(result.cadence_candidates[0].evidence.len(), 2);
}

#[test]
fn flags_parallel_octaves_between_aligned_voices() {
    let mut score = Score::default();
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0].clear();
    measure.voices[1].clear();
    for (upper, lower) in [(Step::C, Step::C), (Step::D, Step::D)] {
        measure.voices[0].push(Note::new(Pitch::new(upper, 4), Duration::Quarter));
        measure.voices[1].push(Note::new(Pitch::new(lower, 3), Duration::Quarter));
    }
    let observations = analyze_voice_leading(&score);
    assert_eq!(observations.len(), 1);
    assert!(observations[0].parallel_perfect);
    assert_eq!(observations[0].upper_motion_cents, 200);
    assert_eq!(observations[0].lower_motion_cents, 200);
    assert_eq!(observations[0].evidence.len(), 2);
    let diagnostics = analyze_satb(&score);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].kind, SatbDiagnosticKind::ParallelPerfect);
    assert_eq!(diagnostics[0].severity, SatbSeverity::Warning);
}

#[test]
fn located_quartets_include_cross_bar_nonadjacent_voices() {
    let mut score = Score::default();
    for (measure_index, pitches) in [
        [(Step::G, 4), (Step::E, 4), (Step::C, 4)],
        [(Step::A, 4), (Step::F, 4), (Step::D, 4)],
    ]
    .into_iter()
    .enumerate()
    {
        let measure = &mut score.parts[0].staves[0].measures[measure_index];
        for (voice_index, (step, octave)) in pitches.into_iter().enumerate() {
            measure.voices[voice_index] =
                vec![Note::new(Pitch::new(step, octave), Duration::Whole)];
        }
    }
    let quartets = analyze_voice_leading_quartets(&score);
    assert_eq!(quartets.len(), 3);
    let outer = quartets
        .iter()
        .find(|quartet| quartet.second_before.address.voice == 2)
        .unwrap();
    assert_eq!(outer.first_before.address.measure, 0);
    assert_eq!(outer.first_after.address.measure, 1);
    assert_eq!(outer.first_after.onset_beats, 4.0);
    assert_eq!(outer.second_before.duration_beats, 4.0);
    assert!(outer.similar_motion);
    assert!(outer.parallel_fifth);
    assert_eq!(outer.evidence.len(), 4);
}

#[test]
fn located_quartets_separate_perfect_spelling_and_motion() {
    let mut score = Score::default();
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![
        Note::new(Pitch::new(Step::G, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::A, 4), Duration::Quarter),
    ];
    measure.voices[1] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 3), Duration::Quarter),
    ];
    let quartet = &analyze_voice_leading_quartets(&score)[0];
    assert!(quartet.contrary_motion);
    assert!(!quartet.similar_motion);
    assert!(quartet.parallel_fifth);
    assert!(!quartet.parallel_octave);

    score.parts[0].staves[0].measures[0].voices[1][0].pitches[0] = Pitch::with_alter(Step::C, 4, 1);
    assert!(!analyze_voice_leading_quartets(&score)[0].parallel_fifth);
}

#[test]
fn located_quartets_align_distinct_parts_and_reject_overfull_bars() {
    let mut score = Score::default();
    score.parts.push(score.parts[0].clone());
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 5), Duration::Half),
        Note::new(Pitch::new(Step::D, 5), Duration::Half),
    ];
    score.parts[1].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Half),
        Note::new(Pitch::new(Step::D, 4), Duration::Half),
    ];
    let quartets = analyze_voice_leading_quartets(&score);
    assert_eq!(quartets.len(), 1);
    assert_eq!(quartets[0].first_before.address.part, 0);
    assert_eq!(quartets[0].second_before.address.part, 1);
    assert!(quartets[0].parallel_octave);

    score.parts[1].staves[0].measures[0].voices[0]
        .push(Note::new(Pitch::new(Step::E, 4), Duration::Quarter));
    assert!(analyze_voice_leading_quartets(&score).is_empty());
}

#[test]
fn located_quartets_do_not_bridge_rests_or_call_unisons_octaves() {
    let mut score = Score::default();
    {
        let measure = &mut score.parts[0].staves[0].measures[0];
        for voice in measure.voices.iter_mut().take(2) {
            *voice = vec![
                Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
                Note::rest(Duration::Quarter),
                Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
            ];
        }
    }
    assert!(analyze_voice_leading_quartets(&score).is_empty());
    for voice in score.parts[0].staves[0].measures[0]
        .voices
        .iter_mut()
        .take(2)
    {
        voice.remove(1);
    }
    let quartet = &analyze_voice_leading_quartets(&score)[0];
    assert!(quartet.similar_motion);
    assert!(!quartet.parallel_octave);
}

#[test]
fn keyless_quartet_resolution_checks_each_dissonance_family() {
    let pitch = |step, octave| Pitch::new(step, octave);
    let flat = |step, octave| Pitch::with_alter(step, octave, -1);
    let resolves = |a: Pitch, b: Pitch, c: Pitch, d: Pitch| {
        let first_motion = b.to_midi_cents() - a.to_midi_cents();
        let second_motion = d.to_midi_cents() - c.to_midi_cents();
        keyless_quartet_resolution(&a, &b, &c, &d, first_motion, second_motion)
    };
    // Perfect fourth: the first voice may stay or descend.
    assert!(!resolves(
        pitch(Step::F, 5),
        pitch(Step::G, 5),
        pitch(Step::C, 4),
        pitch(Step::C, 4)
    ));
    assert!(resolves(
        pitch(Step::F, 5),
        pitch(Step::E, 5),
        pitch(Step::C, 4),
        pitch(Step::C, 4)
    ));
    // Augmented fourth opens to a sixth; diminished fifth closes to a third.
    assert!(resolves(
        pitch(Step::E, 5),
        pitch(Step::F, 5),
        flat(Step::B, 4),
        pitch(Step::A, 4)
    ));
    assert!(resolves(
        flat(Step::B, 4),
        pitch(Step::A, 4),
        pitch(Step::E, 4),
        pitch(Step::F, 4)
    ));
    // Minor seventh must arrive at a generic third.
    assert!(resolves(
        flat(Step::B, 4),
        pitch(Step::A, 4),
        pitch(Step::C, 4),
        pitch(Step::F, 4)
    ));
    assert!(!resolves(
        flat(Step::B, 4),
        pitch(Step::A, 4),
        pitch(Step::C, 4),
        pitch(Step::G, 4)
    ));
}

#[test]
fn voice_leading_does_not_bridge_rests() {
    let mut score = Score::default();
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0].clear();
    measure.voices[1].clear();
    let (upper_voices, lower_voices) = measure.voices.split_at_mut(1);
    for voice in [&mut upper_voices[0], &mut lower_voices[0]] {
        voice.push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
        voice.push(Note::rest(Duration::Quarter));
        voice.push(Note::new(Pitch::new(Step::D, 4), Duration::Quarter));
    }
    assert!(analyze_voice_leading(&score).is_empty());
}

#[test]
fn voice_leading_uses_written_onsets_instead_of_matching_note_indices() {
    let mut score = Score::default();
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    measure.voices[1] = vec![
        Note::new(Pitch::new(Step::C, 3), Duration::Half),
        Note::new(Pitch::new(Step::D, 3), Duration::Quarter),
    ];
    let observations = analyze_voice_leading(&score);
    assert_eq!(observations.len(), 1);
    assert_eq!(observations[0].upper_motion_cents, 200);
    assert_eq!(observations[0].lower_motion_cents, 0);
    assert!(!observations[0].parallel_perfect);
    assert_eq!(observations[0].lower.note, 0);
}

#[test]
fn satb_does_not_compare_notes_at_different_written_beats() {
    let mut score = Score::default();
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    measure.voices[1] = vec![
        Note::new(Pitch::new(Step::C, 3), Duration::Half),
        Note::new(Pitch::new(Step::D, 5), Duration::Quarter),
    ];
    assert!(analyze_satb(&score).is_empty());
}

#[test]
fn written_timeline_uses_actual_length_for_a_lone_whole_rest() {
    let mut score = Score::new("pickup", 120, 3, 4, 0, 1);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0] = vec![Note::rest(Duration::Whole)];
    let events = written_measure_events(&score, 0);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].start, 0.0);
    assert_eq!(events[0].end, 3.0);
}

#[test]
fn reports_voice_crossing_as_error() {
    let mut score = Score::default();
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.voices[0].clear();
    measure.voices[1].clear();
    measure.voices[0].push(Note::new(Pitch::new(Step::C, 3), Duration::Quarter));
    measure.voices[1].push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
    let diagnostics = analyze_satb(&score);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].kind, SatbDiagnosticKind::VoiceCrossing);
    assert_eq!(diagnostics[0].severity, SatbSeverity::Error);
}

#[test]
fn satb_region_replaces_local_findings_and_preserves_outside_findings() {
    let mut previous_score = Score::default();
    for measure in &mut previous_score.parts[0].staves[0].measures {
        measure.voices[0].clear();
        measure.voices[1].clear();
        measure.voices[0].push(Note::new(Pitch::new(Step::C, 3), Duration::Quarter));
        measure.voices[1].push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
    }
    let previous = analyze_score(&previous_score);

    let mut edited_score = previous_score.clone();
    let measure = &mut edited_score.parts[0].staves[0].measures[0];
    measure.voices[0][0] = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    let region = AnalysisRegion {
        part: 0,
        staff: 0,
        start_measure: 0,
        end_measure: 1,
    };
    let refreshed = analyze_selected_categories_in_region(
        &edited_score,
        &previous,
        &[AnalysisCategory::SatbDiagnostics],
        Some(&region),
    );

    assert_eq!(refreshed.satb_diagnostics.len(), 3);
    assert!(
        refreshed
            .satb_diagnostics
            .iter()
            .all(|diagnostic| diagnostic.upper.measure >= 1)
    );
}

#[test]
fn finds_repeated_melodic_motif_with_source_spans() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    for step in [Step::C, Step::D, Step::E, Step::G, Step::A, Step::B] {
        voice.push(Note::new(Pitch::new(step, 4), Duration::Quarter));
    }
    let motifs = analyze_motifs(&score);
    assert_eq!(motifs.len(), 1);
    assert_eq!(motifs[0].signature, vec![2, 2]);
    assert_eq!(motifs[0].occurrences.len(), 2);
    assert_eq!(motifs[0].occurrences[0].evidence.len(), 3);
}

#[test]
fn reports_measure_ending_rest_as_phrase_boundary() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
    voice.push(Note::rest(Duration::Quarter));
    let boundaries = analyze_phrase_boundaries(&score);
    assert!(boundaries.iter().any(|boundary| {
        boundary.reason == PhraseBoundaryReason::RestTermination
            && boundary.address.measure == 0
            && boundary.address.note == 1
    }));
}

#[test]
fn benchmark_reports_perfect_scores_for_hand_verified_empty_fixture() {
    let score = Score::default();
    let cases = [BenchmarkCase {
        name: "empty-score",
        score: &score,
        expected: BenchmarkExpectation {
            phrase_boundaries: 4,
            ..BenchmarkExpectation::default()
        },
    }];
    let reports = run_benchmark(&cases);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].precision_percent, 100);
    assert_eq!(reports[0].recall_percent, 100);
    assert_eq!(reports[0].explanation_completeness_percent, 100);
    assert!(reports[0].failures.is_empty());
}

#[test]
fn benchmark_reports_category_level_failure_details() {
    let score = Score::default();
    let cases = [BenchmarkCase {
        name: "under-annotated-score",
        score: &score,
        expected: BenchmarkExpectation {
            phrase_boundaries: 5,
            ..BenchmarkExpectation::default()
        },
    }];
    let reports = run_benchmark(&cases);
    assert_eq!(
        reports[0].failures,
        vec![BenchmarkFailure {
            category: BenchmarkCategory::PhraseBoundaries,
            expected: 5,
            predicted: 4,
            missing: 1,
            excess: 0,
        }]
    );
}

#[test]
fn benchmark_suite_aggregates_case_status_and_metrics() {
    let score = Score::default();
    let cases = [
        BenchmarkCase {
            name: "passing",
            score: &score,
            expected: BenchmarkExpectation {
                phrase_boundaries: 4,
                ..BenchmarkExpectation::default()
            },
        },
        BenchmarkCase {
            name: "failing",
            score: &score,
            expected: BenchmarkExpectation {
                phrase_boundaries: 5,
                ..BenchmarkExpectation::default()
            },
        },
    ];
    let suite = run_benchmark_suite(&cases);
    assert_eq!(suite.case_count, 2);
    assert_eq!(suite.passed_case_count, 1);
    assert_eq!(suite.failed_case_count, 1);
    assert_eq!(suite.cases.len(), 2);
    assert_eq!(suite.precision_percent, 100);
    assert_eq!(suite.recall_percent, 90);
    assert_eq!(suite.explanation_completeness_percent, 100);
}

struct TestPass(&'static str);

impl AnalysisPass for TestPass {
    fn id(&self) -> &str {
        self.0
    }

    fn run(&self, _score: &Score) -> serde_json::Value {
        serde_json::json!({ "pass": self.0 })
    }
}

#[test]
fn extension_passes_run_in_stable_id_order() {
    let score = Score::default();
    let beta = TestPass("beta");
    let alpha = TestPass("alpha");
    let results = run_analysis_passes(&score, &[&beta, &alpha]).unwrap();
    assert_eq!(
        results
            .iter()
            .map(|result| result.pass_id.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "beta"]
    );
    assert_eq!(results[0].output["pass"], "alpha");
}

#[test]
fn extension_passes_reject_empty_and_duplicate_ids() {
    let score = Score::default();
    let empty = TestPass("");
    assert_eq!(
        run_analysis_passes(&score, &[&empty]),
        Err(AnalysisPassError::EmptyId)
    );
    let first = TestPass("same");
    let second = TestPass("same");
    assert_eq!(
        run_analysis_passes(&score, &[&first, &second]),
        Err(AnalysisPassError::DuplicateId("same".to_string()))
    );
}
