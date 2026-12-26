#[test]
fn empty_measure_with_zero_denominator_terminates() {
    let measure = super::Measure::empty(4, 0);
    assert!(measure.voices.iter().all(Vec::is_empty));
}

#[test]
fn ottava_interval_covers_other_voices_only_at_matching_times() {
    use super::*;
    use crate::model::{duration::Duration, pitch::Step};
    let mut score = Score::new("Ottava", 120, 4, 4, 0, 2);
    let note = || Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    let staff = &mut score.parts[0].staves[0];
    let mut start = note();
    start.ottava_start = Some(OttavaKind::Va8);
    staff.measures[0].voices[0] = vec![Note::rest(Duration::Half), start, note()];
    let mut end = note();
    end.ottava_end = true;
    staff.measures[1].voices[0] = vec![end, note()];
    staff.measures[0].voices[1] = vec![note(), note(), note(), note()];
    staff.measures[1].voices[1] = vec![note(), note()];
    let shifts = staff_ottava_octave_shifts(staff, &score.settings.time_signature);
    assert_eq!(shifts.get(&(0, 1, 1)), None);
    assert_eq!(shifts.get(&(0, 1, 2)), Some(&1));
    assert_eq!(shifts.get(&(0, 1, 3)), Some(&1));
    assert_eq!(shifts.get(&(1, 1, 0)), Some(&1));
    assert_eq!(shifts.get(&(1, 1, 1)), None);
}

use super::*;
use crate::model::{
    notation::{FingeringSelectionPolicy, TextStyle},
    pitch::Step,
};

#[test]
fn fingering_selection_policy_is_deterministic_and_non_mutating() {
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.fingerings = vec![3, 1, 4];
    note.fingering = Some(3);
    assert_eq!(
        note.select_fingering(FingeringSelectionPolicy::SourceOrder),
        Some(3)
    );
    assert_eq!(
        note.select_fingering(FingeringSelectionPolicy::LowestNumber),
        Some(1)
    );
    assert_eq!(
        note.select_fingering(FingeringSelectionPolicy::HighestNumber),
        Some(4)
    );
    assert_eq!(note.fingerings, vec![3, 1, 4]);
    assert_eq!(note.fingering, Some(3));
}

#[test]
fn default_score_has_one_part_four_measures() {
    let score = Score::default();
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.parts[0].staves.len(), 1);
    assert_eq!(score.parts[0].staves[0].measures.len(), 4);
}

#[test]
fn assign_tablature_positions_is_capo_aware_and_preserves_explicit_positions() {
    let mut score = Score::new("Guitar", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![64, 59, 55, 50, 45, 40],
        capo: 2,
    });
    score.parts[0].staves[0].measures[0].voices[0].push(Note::new(
        Pitch::with_alter(Step::F, 4, 1),
        Duration::Quarter,
    ));
    score.parts[0].staves[0].measures[0].voices[0]
        .push(Note::new(Pitch::new(Step::G, 3), Duration::Quarter));
    score.parts[0].staves[0].measures[0].voices[0][2].tab_position =
        Some(TabPosition { string: 6, fret: 7 });

    assert_eq!(assign_tablature_positions(&mut score), 1);
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(
        notes[1].tab_position,
        Some(TabPosition { string: 1, fret: 0 })
    );
    assert_eq!(notes[1].string_number, Some(1));
    assert_eq!(
        notes[2].tab_position,
        Some(TabPosition { string: 6, fret: 7 })
    );
}

#[test]
fn assign_tablature_positions_uses_measure_local_capo_change() {
    let mut score = Score::new("Guitar", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].tablature = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    });
    score.parts[0].staves[0].measures[1].tablature_change = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 2,
    });
    score.parts[0].staves[0].measures[1].voices[0]
        .push(Note::new(Pitch::new(Step::E, 4), Duration::Quarter));

    assert_eq!(assign_tablature_positions(&mut score), 1);
    assert_eq!(
        score.parts[0].staves[0].measures[1].voices[0][1].tab_position,
        Some(TabPosition { string: 5, fret: 3 })
    );
}

#[test]
fn assign_tablature_positions_optimizes_chord_strings_and_fret_span() {
    let mut score = Score::new("Guitar", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![64, 59, 55, 50, 45, 40],
        capo: 0,
    });
    let mut chord = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
    chord.pitches.push(Pitch::new(Step::G, 4));
    score.parts[0].staves[0].measures[0].voices[0].push(chord);

    assert_eq!(assign_tablature_positions(&mut score), 1);
    let positions = &score.parts[0].staves[0].measures[0].voices[0][1].tab_positions;
    assert_eq!(
        positions,
        &vec![
            TabPosition { string: 2, fret: 5 },
            TabPosition { string: 1, fret: 3 },
        ]
    );
}

#[test]
fn optimized_tablature_respects_an_authored_anchor_across_measures() {
    let mut score = Score::new("Two-string bass", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].tablature = Some(TablatureConfig {
        lines: 2,
        tuning_midi: vec![40, 45],
        capo: 0,
    });
    let a2 = Pitch::new(Step::A, 2);
    let mut anchor = Note::new(a2.clone(), Duration::Quarter);
    anchor.tab_position = Some(TabPosition { string: 1, fret: 5 });
    score.parts[0].staves[0].measures[0].voices[0] = vec![anchor];
    score.parts[0].staves[0].measures[1].voices[0] = vec![
        Note::rest(Duration::Quarter),
        Note::new(a2, Duration::Quarter),
    ];

    assert_eq!(optimize_tablature_positions(&mut score), 1);
    let anchor = &score.parts[0].staves[0].measures[0].voices[0][0];
    let assigned = &score.parts[0].staves[0].measures[1].voices[0][1];
    assert_eq!(
        anchor.tab_position,
        Some(TabPosition { string: 1, fret: 5 })
    );
    // The open second string has a lower fret but would require a larger hand move.
    assert_eq!(
        assigned.tab_position,
        Some(TabPosition { string: 1, fret: 5 })
    );
    assert_eq!(assigned.string_number, Some(1));
    assert_eq!(
        assigned.tab_positions,
        vec![TabPosition { string: 1, fret: 5 }]
    );
    assert_eq!(optimize_tablature_positions(&mut score), 0);
}

#[test]
fn optimized_tablature_assigns_distinct_strings_to_a_chord() {
    let mut score = Score::new("Guitar chord", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![64, 59, 55, 50, 45, 40],
        capo: 0,
    });
    let mut chord = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
    chord.pitches.push(Pitch::new(Step::G, 4));
    score.parts[0].staves[0].measures[0].voices[0] = vec![chord];

    assert_eq!(optimize_tablature_positions(&mut score), 1);
    let assigned = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(assigned.tab_positions.len(), 2);
    assert_ne!(
        assigned.tab_positions[0].string,
        assigned.tab_positions[1].string
    );
    for (pitch, position) in assigned.pitches.iter().zip(&assigned.tab_positions) {
        let open = score.parts[0].staves[0]
            .tablature
            .as_ref()
            .unwrap()
            .tuning_midi[usize::from(position.string - 1)];
        assert_eq!(pitch.to_midi(), open + i16::from(position.fret));
    }
}

#[test]
fn new_score_measure_count() {
    let score = Score::new("Test", 120, 4, 4, 0, 8);
    assert_eq!(score.measure_count(), 8);
}

#[test]
fn note_beats_quarter() {
    let note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    assert!((note.beats() - 1.0).abs() < 1e-9);
}

#[test]
fn note_beats_dotted_quarter() {
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.dot_count = 1;
    assert!((note.beats() - 1.5).abs() < 1e-9);
}

#[test]
fn grace_note_beats_zero() {
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Eighth);
    note.is_grace = true;
    assert_eq!(note.beats(), 0.0);
}

#[test]
fn measure_empty_4_4_fills_four_beats() {
    let m = Measure::empty(4, 4);
    let total: f64 = m.voices[0].iter().map(|n| n.beats()).sum();
    assert!((total - 4.0).abs() < 1e-9);
}

#[test]
fn measure_empty_3_4_fills_three_beats() {
    let m = Measure::empty(3, 4);
    let total: f64 = m.voices[0].iter().map(|n| n.beats()).sum();
    assert!((total - 3.0).abs() < 1e-9);
}

#[test]
fn whole_filling_beats() {
    assert_eq!(Duration::whole_filling_beats(16.0), Duration::Longa);
    assert_eq!(Duration::whole_filling_beats(8.0), Duration::Breve);
    assert_eq!(Duration::whole_filling_beats(4.0), Duration::Whole);
    assert_eq!(Duration::whole_filling_beats(2.0), Duration::Half);
    assert_eq!(Duration::whole_filling_beats(1.0), Duration::Quarter);
}

// ── ScoreStats ────────────────────────────────────────────────────────────

#[test]
fn statistics_default_score_all_rests() {
    let score = Score::default();
    let s = score.statistics();
    assert_eq!(s.part_count, 1);
    assert_eq!(s.measure_count, 4);
    assert_eq!(s.note_count, 0);
    assert!(s.rest_count > 0);
}

#[test]
fn statistics_duration_estimate() {
    // 4/4, 120 BPM, 1 measure → 4 beats → 2.0 s
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let s = score.statistics();
    assert!((s.estimated_duration_secs - 2.0).abs() < 0.01);
}

#[test]
fn score_duration_secs_matches_statistics() {
    use super::score_duration_secs;
    let score = Score::new("T", 120, 4, 4, 0, 4);
    let secs = score_duration_secs(&score);
    // 4/4, 120 BPM, 4 measures → 16 beats → 8.0 s
    assert!((secs - 8.0).abs() < 0.01, "expected ~8.0 s, got {secs}");
}

#[test]
fn score_duration_secs_integrates_measure_tempo_ramp() {
    use super::score_duration_secs;
    let mut score = Score::new("Ramp", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].tempo_ramp_to = Some(60);
    let expected = 4.0 * 60.0 / (60.0 - 120.0) * (60.0f64 / 120.0).ln();
    assert!((score_duration_secs(&score) - expected).abs() < 1e-9);
}

#[test]
fn score_duration_secs_zero_bpm_returns_zero() {
    use super::score_duration_secs;
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.settings.tempo_bpm = 0;
    assert_eq!(score_duration_secs(&score), 0.0);
}

#[test]
fn score_duration_secs_per_measure_tempo() {
    use super::score_duration_secs;
    // 2 measures: measure 0 at 120 BPM (2.0 s), measure 1 at 60 BPM (4.0 s)
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[1].tempo = Some(60);
    let secs = score_duration_secs(&score);
    assert!((secs - 6.0).abs() < 0.01, "expected ~6.0 s, got {secs}");
}

// ── extract_part ──────────────────────────────────────────────────────────

#[test]
fn extract_part_returns_single_part_score() {
    let mut score = Score::default();
    let mut p2 = Part::new("Violin", "Vln.");
    p2.staves.push(Staff::new(Clef::Treble));
    score.parts.push(p2);
    let ex = score.extract_part(0).unwrap();
    assert_eq!(ex.parts.len(), 1);
    assert_ne!(ex.id, score.id);
    assert_eq!(ex.metadata.title, score.metadata.title);
}

#[test]
fn extract_part_out_of_range_is_none() {
    let score = Score::default();
    assert!(score.extract_part(99).is_none());
}

#[test]
fn extract_and_merge_remap_typed_spanner_part_addresses() {
    let mut left = Score::template(ScoreTemplate::StringQuartet);
    let address = NoteAddr {
        part: 1,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    left.spanners.push(NotationSpanner {
        id: "left-span".to_string(),
        kind: NotationSpannerKind::Slur,
        start: address.clone(),
        end: address,
        number: Some(1),
        line_type: None,
        text: None,
        placement: None,
        ottava_size: None,
        ottava_type: None,
        end_offset: None,
        start_offset: None,
        start_type: None,
        end_type: None,
    });
    let extracted = left.extract_part_checked(1).expect("valid extracted part");
    assert_eq!(extracted.spanners[0].start.part, 0);
    assert_eq!(extracted.spanners[0].end.part, 0);

    let mut right = Score::new("R", 120, 4, 4, 0, 1);
    let right_address = NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note: 0,
    };
    right.spanners.push(NotationSpanner {
        id: "right-span".to_string(),
        kind: NotationSpannerKind::Pedal,
        start: right_address.clone(),
        end: right_address,
        number: Some(1),
        line_type: None,
        text: None,
        placement: None,
        ottava_size: None,
        ottava_type: None,
        end_offset: None,
        start_offset: None,
        start_type: None,
        end_type: None,
    });
    let merged = left.merge_checked(&right).expect("valid merged score");
    let right_span = merged
        .spanners
        .iter()
        .find(|spanner| spanner.id == "right-span")
        .expect("merged right span");
    assert_eq!(right_span.start.part, left.parts.len());
    assert_eq!(right_span.end.part, left.parts.len());
}

// ── transpose ─────────────────────────────────────────────────────────────

#[test]
fn transpose_zero_is_clone() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let t = transpose(&score, 0);
    assert_eq!(t.settings.key_signature.fifths, 0);
}

#[test]
fn transpose_staff_region_rewrites_only_selected_written_measures() {
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    }
    let transformed =
        transpose_staff_region_checked(&score, 0, 0, 1, 2, 2, RegionalTranspositionTarget::Written)
            .expect("region should transpose");
    assert_eq!(
        transformed.parts[0].staves[0].measures[0].voices[0][0].pitches[0],
        Pitch::new(Step::C, 4)
    );
    assert_eq!(
        transformed.parts[0].staves[0].measures[1].voices[0][0].pitches[0],
        Pitch::new(Step::D, 4)
    );
    assert_eq!(
        score.parts[0].staves[0].measures[1].voices[0][0].pitches[0],
        Pitch::new(Step::C, 4)
    );
}

#[test]
fn regional_concert_transposition_requires_full_staff() {
    let score = Score::new("T", 120, 4, 4, 0, 2);
    assert!(
        transpose_staff_region_checked(
            &score,
            0,
            0,
            1,
            2,
            -2,
            RegionalTranspositionTarget::Concert,
        )
        .is_err()
    );
}

#[test]
fn transpose_c_major_up_2_to_d_major() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    assert_eq!(transpose(&score, 2).settings.key_signature.fifths, 2);
}

#[test]
fn transpose_d_major_up_5_to_g_major() {
    let score = Score::new("T", 120, 4, 4, 2, 1);
    assert_eq!(transpose(&score, 5).settings.key_signature.fifths, 1);
}

#[test]
fn transpose_c4_up_1_to_csharp4() {
    let p = transpose_pitch(&Pitch::new(Step::C, 4), 1);
    assert_eq!(p.to_midi(), 61);
    assert_eq!(p.step, Step::C);
    assert_eq!(p.alter, 1);
}

#[test]
fn transpose_c4_down_1_to_b3() {
    let p = transpose_pitch(&Pitch::new(Step::C, 4), -1);
    assert_eq!(p.to_midi(), 59);
    assert_eq!(p.step, Step::B);
    assert_eq!(p.alter, 0);
}

#[test]
fn transpose_up_octave_keeps_step() {
    let p = transpose_pitch(&Pitch::new(Step::A, 4), 12);
    assert_eq!(p.to_midi(), 81);
    assert_eq!(p.step, Step::A);
    assert_eq!(p.octave, 5);
}

#[test]
fn statistics_with_repeat_doubles_duration() {
    // 4/4, 120 BPM, 2 measures with RepeatStart+RepeatEnd → plays twice → 4 measures worth
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].barline_left =
        crate::model::notation::Barline::RepeatStart;
    score.parts[0].staves[0].measures[1].barline_right = crate::model::notation::Barline::RepeatEnd;
    let s = score.statistics();
    // 4 beats × 4 measures (2 physical × 2 passes) ÷ 120 BPM × 60 = 8.0 s
    assert!((s.estimated_duration_secs - 8.0).abs() < 0.01);
}

#[test]
fn transpose_octave_boundary_b4_to_c5() {
    // B4 (midi=71) + 1 semitone = C5 (midi=72)
    let p = transpose_pitch(&Pitch::new(Step::B, 4), 1);
    assert_eq!(p.to_midi(), 72);
    assert_eq!(p.step, Step::C);
    assert_eq!(p.octave, 5);
}

#[test]
fn transpose_clamp_at_midi_127() {
    // G9 (midi=127) + 3 semitones → clamped to 127
    let p = transpose_pitch(&Pitch::new(Step::G, 9), 3);
    assert_eq!(p.to_midi(), 127);
}

// ── merge ─────────────────────────────────────────────────────────────────

#[test]
fn merge_combines_parts() {
    let mut a = Score::new("A", 120, 4, 4, 0, 2);
    let b = Score::new("B", 120, 4, 4, 0, 2);
    // Add a second part to score a
    let mut p2 = Part::new("Violin", "Vln.");
    p2.staves.push(Staff::new(Clef::Treble));
    for i in 0..2usize {
        let mut m = Measure::empty(4, 4);
        m.number = i as u32 + 1;
        p2.staves[0].measures.push(m);
    }
    a.parts.push(p2);
    let merged = a.merge(&b);
    // a has 2 parts, b has 1 part → merged has 3 parts
    assert_eq!(merged.parts.len(), 3);
}

#[test]
fn merge_pads_shorter_score() {
    let a = Score::new("A", 120, 4, 4, 0, 4);
    let b = Score::new("B", 120, 4, 4, 0, 2);
    let merged = a.merge(&b);
    // Both parts should have 4 measures
    assert_eq!(merged.parts[0].staves[0].measures.len(), 4);
    assert_eq!(merged.parts[1].staves[0].measures.len(), 4);
}

#[test]
fn merge_uses_self_metadata() {
    let mut a = Score::new("Title A", 120, 4, 4, 0, 2);
    a.metadata.composer = "Composer A".to_string();
    let b = Score::new("Title B", 120, 4, 4, 0, 2);
    let merged = a.merge(&b);
    assert_eq!(merged.metadata.title, "Title A");
    assert_eq!(merged.metadata.composer, "Composer A");
}

#[test]
fn merge_new_id_differs_from_both() {
    let a = Score::new("A", 120, 4, 4, 0, 2);
    let b = Score::new("B", 120, 4, 4, 0, 2);
    let merged = a.merge(&b);
    assert_ne!(merged.id, a.id);
    assert_ne!(merged.id, b.id);
}

// ── Staff.transpose_semitones ─────────────────────────────────────────────

#[test]
fn staff_default_transpose_is_zero() {
    let s = Staff::new(Clef::Treble);
    assert_eq!(s.transpose_semitones, 0);
}

#[test]
fn staff_presentation_defaults_and_tracks_percussion_clef() {
    let standard = Staff::new(Clef::Treble);
    assert_eq!(standard.presentation, StaffPresentation::default());

    let percussion = Staff::new(Clef::Percussion);
    assert_eq!(percussion.presentation.kind, StaffKind::Percussion);
    assert_eq!(percussion.presentation.lines, 5);
    assert!(percussion.presentation.visible);
}

// ── schema_version ────────────────────────────────────────────────────────

#[test]
fn score_default_has_schema_version_1() {
    let score = Score::default();
    assert_eq!(score.schema_version, 1);
}

#[test]
fn score_new_has_schema_version_1() {
    let score = Score::new("T", 120, 4, 4, 0, 4);
    assert_eq!(score.schema_version, 1);
}

#[test]
fn chromatic_transposition_covers_every_pitch_class_and_keeps_microtones() {
    for midi in 1..=126 {
        let mut original = Pitch::from_midi(midi, false);
        original.microtone_cents = 25;
        for shift in [-1_i8, 1] {
            let shifted = transpose_pitch(&original, shift);
            assert_eq!(shifted.to_midi(), i16::from(midi) + i16::from(shift));
            assert_eq!(shifted.microtone_cents, 25);
            assert!(if shift > 0 {
                shifted.alter >= 0
            } else {
                shifted.alter <= 0
            });
        }
    }
}

#[test]
fn score_without_schema_version_deserializes_to_zero() {
    let json = r#"{"id":"abc","metadata":{"title":"T","composer":"","lyricist":"","copyright":"","work_number":"","movement_title":""},"settings":{"tempo_bpm":120,"time_signature":{"numerator":4,"denominator":4},"key_signature":{"fifths":0,"mode":"major"}},"parts":[]}"#;
    let score: Score = serde_json::from_str(json).unwrap();
    assert_eq!(score.schema_version, 0);
}

#[test]
fn legacy_score_json_defaults_typed_spanners() {
    let score = Score::new("Legacy", 120, 4, 4, 0, 1);
    let mut value = serde_json::to_value(score).expect("score serializes");
    value
        .as_object_mut()
        .expect("score is an object")
        .remove("spanners");
    let restored: Score = serde_json::from_value(value).expect("legacy score deserializes");
    assert!(restored.spanners.is_empty());
}

#[test]
fn legacy_staff_json_defaults_presentation() {
    let score = Score::new("Legacy", 120, 4, 4, 0, 1);
    let mut value = serde_json::to_value(score).expect("score serializes");
    value["parts"][0]["staves"][0]
        .as_object_mut()
        .expect("staff is an object")
        .remove("presentation");

    let restored: Score = serde_json::from_value(value).expect("legacy score deserializes");
    assert_eq!(
        restored.parts[0].staves[0].presentation,
        StaffPresentation::default()
    );
}

#[test]
fn legacy_part_json_defaults_instrument_definition() {
    let score = Score::new("Legacy", 120, 4, 4, 0, 1);
    let mut value = serde_json::to_value(score).expect("score serializes");
    value["parts"][0]
        .as_object_mut()
        .expect("part is an object")
        .remove("instrument");

    let restored: Score = serde_json::from_value(value).expect("legacy score deserializes");
    assert!(restored.parts[0].instrument.is_none());
}

#[test]
fn resolve_view_projects_linked_part_without_mutating_source_score() {
    let mut score = Score::template(ScoreTemplate::StringQuartet);
    let mut view = ScoreView::linked_part("violin-2", "Violin II", 1);
    view.layout.measures_per_row = Some(2);
    score.views.push(view);

    let projected = score.resolve_view("violin-2").expect("view resolves");
    assert_eq!(projected.parts.len(), 1);
    assert_eq!(projected.parts[0].name, "Violin II");
    assert_eq!(projected.views.len(), 1);
    assert_eq!(projected.views[0].parts, vec![0]);
    assert_eq!(score.parts.len(), 4);
    assert_eq!(score.views[0].parts, vec![1]);
}

#[test]
fn linked_view_checks_staff_references_and_projects_part_groups() {
    let mut score = Score::template(ScoreTemplate::StringQuartet);
    score.part_groups.push(PartGroup {
        first_part: 1,
        last_part: 2,
        symbol: PartGroupSymbol::Bracket,
        barlines_connect: true,
    });
    let mut view = ScoreView::linked_standard_staff("middle", "Middle voices", 1, 0);
    view.parts.push(2);
    view.layout
        .hidden_staves
        .push(ViewStaffRef { part: 2, staff: 0 });
    score.views.push(view);
    let before = serde_json::to_value(&score).unwrap();
    let projected = score.resolve_view("middle").unwrap();
    assert_eq!(projected.parts.len(), 2);
    assert_eq!(
        (
            projected.part_groups[0].first_part,
            projected.part_groups[0].last_part
        ),
        (0, 1)
    );
    assert_eq!(projected.views[0].layout.hidden_staves[0].part, 1);
    assert_eq!(serde_json::to_value(&score).unwrap(), before);

    let mut invalid = score.clone();
    invalid.views[0].parts.push(1);
    assert!(invalid.resolve_view("middle").is_err());
    invalid.views[0].parts.pop();
    invalid.views[0].layout.hidden_staves[0].part = 3;
    assert!(invalid.resolve_view("middle").is_err());
    invalid.views[0].layout.hidden_staves[0].part = 2;
    invalid.views[0].staff_kind_overrides[0].staff.staff = 9;
    assert!(invalid.resolve_view("middle").is_err());
    assert!(score.resolve_view("missing").is_err());
}

#[test]
fn resolve_view_applies_linked_standard_and_tablature_presentations_non_destructively() {
    let mut score = Score::new("Guitar", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    });
    score.parts[0].staves[0].presentation.kind = StaffKind::Standard;
    score.views.push(ScoreView::linked_tablature_staff(
        "guitar-tab",
        "Guitar Tab",
        0,
        0,
    ));

    let projected = score.resolve_view("guitar-tab").expect("view resolves");
    assert_eq!(
        projected.parts[0].staves[0].presentation.kind,
        StaffKind::Tablature
    );
    assert_eq!(
        projected.views[0].staff_kind_overrides[0].staff,
        ViewStaffRef { part: 0, staff: 0 }
    );
    assert_eq!(
        score.parts[0].staves[0].presentation.kind,
        StaffKind::Standard
    );
}

#[test]
fn legacy_score_view_json_defaults_staff_kind_overrides() {
    let mut score = Score::new("Legacy", 120, 4, 4, 0, 1);
    score.views.push(ScoreView::linked_part("part", "Part", 0));
    let mut value = serde_json::to_value(score).expect("score serializes");
    value["views"][0]
        .as_object_mut()
        .expect("view is an object")
        .remove("staff_kind_overrides");

    let restored: Score = serde_json::from_value(value).expect("legacy score deserializes");
    assert!(restored.views[0].staff_kind_overrides.is_empty());
}

#[test]
fn typed_view_style_overrides_are_ordered_and_json_compatible() {
    let mut view = ScoreView::linked_part("part", "Part", 0);
    view.layout.typed_style_overrides = vec![
        ViewStyleOverride {
            property: ViewStyleProperty::TextScale,
            value: 0.9,
        },
        ViewStyleOverride {
            property: ViewStyleProperty::TextScale,
            value: 1.1,
        },
    ];
    assert_eq!(
        view.layout.style_value(ViewStyleProperty::TextScale),
        Some(1.1)
    );
    let restored: ScoreView = serde_json::from_str(&serde_json::to_string(&view).unwrap()).unwrap();
    assert_eq!(
        restored.layout.typed_style_overrides,
        view.layout.typed_style_overrides
    );
    assert_eq!(view.layout.resolved_style().text_scale, 1.1);
    assert_eq!(view.layout.resolved_style().system_gap, 2.0);
}

#[test]
fn score_style_defaults_are_inherited_then_overridden_by_view() {
    let mut score = Score::new("Style", 120, 4, 4, 0, 1);
    score.style_overrides = vec![
        ViewStyleOverride {
            property: ViewStyleProperty::StaffSpace,
            value: 1.2,
        },
        ViewStyleOverride {
            property: ViewStyleProperty::TextScale,
            value: 0.9,
        },
    ];
    let mut view = ScoreView::linked_part("part", "Part", 0);
    view.layout.typed_style_overrides.push(ViewStyleOverride {
        property: ViewStyleProperty::TextScale,
        value: 1.1,
    });
    let style = score.resolved_view_style(&view.layout);
    assert_eq!(style.staff_space, 1.2);
    assert_eq!(style.text_scale, 1.1);
    let restored: Score = serde_json::from_str(&serde_json::to_string(&score).unwrap()).unwrap();
    assert_eq!(restored.style_overrides, score.style_overrides);
}

#[test]
fn legacy_measure_json_defaults_source_voice_numbers() {
    let score = Score::new("Legacy", 120, 4, 4, 0, 1);
    let mut value = serde_json::to_value(&score).expect("score serializes");
    value["parts"][0]["staves"][0]["measures"][0]
        .as_object_mut()
        .expect("measure is an object")
        .remove("source_voice_numbers");

    let restored: Score = serde_json::from_value(value).expect("legacy score deserializes");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].source_voice_numbers,
        [None; 4]
    );
}

#[test]
fn legacy_measure_json_defaults_tempo_ramp() {
    let measure: Measure = serde_json::from_str(
            r#"{"number":1,"time_sig":null,"key_sig":null,"clef":null,"tempo":120,"barline_left":"Normal","barline_right":"Normal","voices":[[],[],[],[]]}"#,
        )
        .expect("legacy measure deserializes");
    assert_eq!(measure.tempo_ramp_to, None);
}

#[test]
fn note_without_new_percussion_fields_uses_serde_defaults() {
    let note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    let mut value = serde_json::to_value(note).unwrap();
    let object = value.as_object_mut().unwrap();
    object.remove("is_unpitched");
    object.remove("instrument_id");
    let restored: Note = serde_json::from_value(value).unwrap();
    assert!(!restored.is_unpitched);
    assert_eq!(restored.instrument_id, None);
}

#[test]
fn percussion_instrument_resolution_prefers_id_then_display_key() {
    let mut part = Part::new("Drums", "Dr.");
    part.percussion_instruments = vec![
        PercussionInstrument {
            id: "snare".to_string(),
            name: Some("Acoustic Snare".to_string()),
            midi_unpitched: Some(38),
            staff_position: None,
            notehead: None,
            preferred_voice: None,
            techniques: Vec::new(),
            midi_program: None,
        },
        PercussionInstrument {
            id: "rim".to_string(),
            name: Some("Side Stick".to_string()),
            midi_unpitched: Some(37),
            staff_position: None,
            notehead: None,
            preferred_voice: None,
            techniques: Vec::new(),
            midi_program: None,
        },
    ];
    let mut note = Note::new(Pitch::from_midi(38, false), Duration::Quarter);
    note.is_unpitched = true;
    assert_eq!(
        part.percussion_instrument_for_note(&note)
            .map(|instrument| instrument.id.as_str()),
        Some("snare")
    );
    note.instrument_id = Some("rim".to_string());
    assert_eq!(
        part.percussion_instrument_for_note(&note)
            .map(|instrument| instrument.id.as_str()),
        Some("rim")
    );
    note.instrument_id = Some("missing".to_string());
    assert!(part.percussion_instrument_for_note(&note).is_none());
    note.instrument_id = None;
    note.is_unpitched = false;
    assert!(part.percussion_instrument_for_note(&note).is_none());
}

#[test]
fn percussion_kit_extensions_are_json_backward_compatible() {
    let mut instrument = PercussionInstrument {
        id: "snare".to_string(),
        name: Some("Acoustic Snare".to_string()),
        midi_unpitched: Some(38),
        staff_position: Some(0),
        notehead: Some(NoteHead::Cross),
        preferred_voice: Some(1),
        techniques: vec!["rim-shot".to_string()],
        midi_program: None,
    };
    let mut value = serde_json::to_value(&instrument).expect("instrument serializes");
    let object = value
        .as_object_mut()
        .expect("percussion instrument is an object");
    object.remove("staff_position");
    object.remove("notehead");
    object.remove("preferred_voice");
    object.remove("techniques");
    instrument = serde_json::from_value(value).expect("legacy instrument deserializes");
    assert_eq!(instrument.staff_position, None);
    assert_eq!(instrument.notehead, None);
    assert_eq!(instrument.preferred_voice, None);
    assert!(instrument.techniques.is_empty());
}

// ── ScoreTemplate ─────────────────────────────────────────────────────────

#[test]
fn score_template_solo_has_one_part_treble() {
    let score = Score::template(ScoreTemplate::Solo);
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.parts[0].staves.len(), 1);
    assert_eq!(score.parts[0].staves[0].clef, Clef::Treble);
    assert_eq!(score.parts[0].midi_program, 0);
}

#[test]
fn score_template_piano_has_two_staves() {
    let score = Score::template(ScoreTemplate::Piano);
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.parts[0].staves.len(), 2);
    assert_eq!(score.parts[0].staves[0].clef, Clef::Treble);
    assert_eq!(score.parts[0].staves[1].clef, Clef::Bass);
}

#[test]
fn score_template_string_quartet_has_four_parts() {
    let score = Score::template(ScoreTemplate::StringQuartet);
    assert_eq!(score.parts.len(), 4);
    assert_eq!(score.parts[2].staves[0].clef, Clef::Alto); // Viola
    assert_eq!(score.parts[3].staves[0].clef, Clef::Bass); // Cello
    assert_eq!(score.parts[0].midi_program, 40);
    assert_eq!(score.parts[3].midi_program, 42);
}

#[test]
fn score_template_string_orchestra_has_five_parts() {
    let score = Score::template(ScoreTemplate::StringOrchestra);
    assert_eq!(score.parts.len(), 5);
    assert_eq!(score.parts[4].midi_program, 43); // Contrabass
}

#[test]
fn score_template_brass_quintet_has_five_parts() {
    let score = Score::template(ScoreTemplate::BrassQuintet);
    assert_eq!(score.parts.len(), 5);
    assert_eq!(score.parts[2].midi_program, 60); // French Horn
}

#[test]
fn score_template_default_measures_are_four() {
    let score = Score::template(ScoreTemplate::StringQuartet);
    for part in &score.parts {
        for staff in &part.staves {
            assert_eq!(staff.measures.len(), 4);
        }
    }
}

// ── system_break / page_break ─────────────────────────────────────────────

#[test]
fn measure_empty_has_no_breaks() {
    let m = Measure::empty(4, 4);
    assert!(!m.system_break);
    assert!(!m.page_break);
    assert!(!m.section_break);
}

#[test]
fn section_range_uses_semantic_boundaries_not_layout_breaks() {
    let mut score = Score::new("sections", 120, 4, 4, 0, 6);
    score.parts[0].staves[0].measures[0].section_break = true;
    score.parts[0].staves[0].measures[2].section_break = true;
    score.parts[0].staves[0].measures[4].section_break = true;
    score.parts[0].staves[0].measures[5].section_break = true;
    score.parts[0].staves[0].measures[1].system_break = true;
    score.parts[0].staves[0].measures[3].page_break = true;
    assert_eq!(score.section_range(0).unwrap(), 0..=1);
    assert_eq!(score.section_range(3).unwrap(), 2..=3);
    assert_eq!(score.section_range(4).unwrap(), 4..=4);
    assert_eq!(score.section_range(5).unwrap(), 5..=5);
    assert!(score.section_range(6).is_err());
}

#[test]
fn system_break_survives_json_roundtrip() {
    let mut m = Measure::empty(4, 4);
    m.system_break = true;
    let json = serde_json::to_string(&m).unwrap();
    let m2: Measure = serde_json::from_str(&json).unwrap();
    assert!(m2.system_break);
    assert!(!m2.page_break);
}

// ── diff ──────────────────────────────────────────────────────────────────

#[test]
fn diff_identical_scores_is_empty() {
    let s = Score::new("T", 120, 4, 4, 0, 2);
    assert!(diff(&s, &s).is_empty());
}

#[test]
fn score_patch_covers_measure_semantics_and_note_insert_index() {
    let mut a = Score::new("T", 120, 4, 4, 0, 1);
    a.parts[0].staves[0].measures[0].voices[0].clear();
    let mut b = a.clone();
    let measure = &mut b.parts[0].staves[0].measures[0];
    measure.key_sig = Some(KeySignature {
        fifths: -2,
        mode: "major".to_string(),
    });
    measure.time_sig = Some(TimeSignature {
        numerator: 3,
        denominator: 4,
    });
    measure.barline_left = Barline::RepeatStart;
    measure.barline_right = Barline::RepeatEnd;
    measure.rehearsal = Some("A".to_string());
    measure.volta = Some(VoltaBracket {
        number: 1,
        kind: "begin_end".to_string(),
        numbers: Vec::new(),
    });
    measure.texts.push(StyledText {
        enclosure: None,
        position_beats: None,
        style: TextStyle::RehearsalMark,
        text: "A".to_string(),
        placement: None,
        offset_x: None,
        offset_y: None,
        relative_x: None,
        relative_y: None,
        metronome: None,
        runs: Vec::new(),
        other_dynamics: false,
    });
    measure.figured_bass.push(FiguredBassFigure {
        number: "6".to_string(),
        alter: None,
        prefix: None,
        suffix: None,
        extender: false,
    });
    measure.harp_pedal_diagrams.push(HarpPedalDiagram {
        positions: [
            HarpPedalPosition::Flat,
            HarpPedalPosition::Natural,
            HarpPedalPosition::Sharp,
            HarpPedalPosition::Natural,
            HarpPedalPosition::Flat,
            HarpPedalPosition::Sharp,
            HarpPedalPosition::Natural,
        ],
        placement: Some("above".to_string()),
    });
    measure.voices[0].insert(0, Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
    let expected = b.parts[0].staves[0].measures[0].clone();

    let patches = score_patch(&a, &b);
    assert!(
        patches
            .iter()
            .any(|p| matches!(p, ScorePatch::SetTimeSignature { .. }))
    );
    assert!(
        patches
            .iter()
            .any(|p| matches!(p, ScorePatch::SetBarlines { .. }))
    );
    assert!(
        patches
            .iter()
            .any(|p| matches!(p, ScorePatch::SetRehearsal { .. }))
    );
    assert!(
        patches
            .iter()
            .any(|p| matches!(p, ScorePatch::SetVolta { .. }))
    );
    assert!(
        patches
            .iter()
            .any(|p| matches!(p, ScorePatch::SetMeasureTexts { .. }))
    );
    assert!(
        patches
            .iter()
            .any(|p| matches!(p, ScorePatch::SetFiguredBass { .. }))
    );
    assert!(
        patches
            .iter()
            .any(|p| matches!(p, ScorePatch::SetHarpPedalDiagrams { .. }))
    );
    let result = apply_patch(&a, &patches).expect("patch application failed");
    let result_measure = &result.parts[0].staves[0].measures[0];
    assert_eq!(result_measure.key_sig, expected.key_sig);
    assert_eq!(result_measure.time_sig, expected.time_sig);
    assert_eq!(result_measure.barline_left, expected.barline_left);
    assert_eq!(result_measure.barline_right, expected.barline_right);
    assert_eq!(result_measure.rehearsal, expected.rehearsal);
    assert_eq!(result_measure.volta, expected.volta);
    assert_eq!(result_measure.texts, expected.texts);
    assert_eq!(result_measure.figured_bass, expected.figured_bass);
    assert_eq!(
        result_measure.harp_pedal_diagrams,
        expected.harp_pedal_diagrams
    );
    assert_eq!(result_measure.voices[0].len(), expected.voices[0].len());
}

#[test]
fn malformed_note_patches_do_not_mutate_the_original_score() {
    let score = Score::new("Patch boundary", 120, 4, 4, 0, 1);
    let before = serde_json::to_value(&score).unwrap();
    let note = Box::new(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
    for (part, staff, measure, voice, note_index) in [
        (8, 0, 0, 0, 0),
        (0, 8, 0, 0, 0),
        (0, 0, 8, 0, 0),
        (0, 0, 0, 8, 0),
        (0, 0, 0, 0, 99),
    ] {
        let patches = [
            ScorePatch::AddNote {
                part,
                staff,
                measure,
                voice,
                note_index,
                note: note.clone(),
            },
            ScorePatch::RemoveNote {
                part,
                staff,
                measure,
                voice,
                note_index,
            },
            ScorePatch::ReplaceNote {
                part,
                staff,
                measure,
                voice,
                note_index,
                note: note.clone(),
            },
        ];
        for patch in patches {
            assert!(apply_patch(&score, &[patch]).is_err());
            assert_eq!(serde_json::to_value(&score).unwrap(), before);
        }
    }
}

#[test]
fn measure_patches_reject_missing_part_staff_and_measure() {
    let score = Score::new("Patch boundary", 120, 4, 4, 0, 1);
    let before = serde_json::to_value(&score).unwrap();
    for (part, staff, measure) in [(8, 0, 0), (0, 8, 0), (0, 0, 8)] {
        let patches = vec![
            ScorePatch::SetMeasureTexts {
                part,
                staff,
                measure,
                value: vec![],
            },
            ScorePatch::SetFiguredBass {
                part,
                staff,
                measure,
                value: vec![],
            },
            ScorePatch::SetHarpPedalDiagrams {
                part,
                staff,
                measure,
                value: vec![],
            },
            ScorePatch::SetMeasureTablatureChange {
                part,
                staff,
                measure,
                value: None,
            },
            ScorePatch::SetMeasureMidClefs {
                part,
                staff,
                measure,
                value: vec![],
            },
            ScorePatch::SetKeySignature {
                part,
                staff,
                measure,
                value: None,
            },
            ScorePatch::SetTimeSignature {
                part,
                staff,
                measure,
                value: None,
            },
            ScorePatch::SetTimeSymbol {
                part,
                staff,
                measure,
                value: None,
            },
            ScorePatch::SetBarlines {
                part,
                staff,
                measure,
                left: Barline::default(),
                right: Barline::default(),
            },
            ScorePatch::SetRehearsal {
                part,
                staff,
                measure,
                value: None,
            },
            ScorePatch::SetVolta {
                part,
                staff,
                measure,
                value: None,
            },
            ScorePatch::SetMeasureTempo {
                part,
                staff,
                measure,
                value: None,
            },
            ScorePatch::SetMeasureTempoRamp {
                part,
                staff,
                measure,
                value: None,
            },
            ScorePatch::SetMeasureMetronomeMark {
                part,
                staff,
                measure,
                value: None,
            },
            ScorePatch::SetFiguredBassGroups {
                part,
                staff,
                measure,
                value: vec![],
            },
            ScorePatch::SetTimedPedals {
                part,
                staff,
                measure,
                value: vec![],
            },
            ScorePatch::SetTimedDynamics {
                part,
                staff,
                measure,
                value: vec![],
            },
            ScorePatch::SetTimeVisibility {
                part,
                staff,
                measure,
                hidden: true,
            },
        ];
        for patch in patches {
            assert!(apply_patch(&score, &[patch]).is_err());
            assert_eq!(serde_json::to_value(&score).unwrap(), before);
        }
    }
}

#[test]
fn part_and_staff_patches_reject_missing_targets() {
    let score = Score::new("Patch targets", 120, 4, 4, 0, 1);
    let original = serde_json::to_value(&score).unwrap();
    let part = 99;
    let patches = vec![
        ScorePatch::SetPartNames {
            part,
            name: "Violin".into(),
            short_name: "Vln".into(),
        },
        ScorePatch::SetPartMidi {
            part,
            channel: 1,
            program: 40,
        },
        ScorePatch::SetInstrumentDefinition { part, value: None },
        ScorePatch::SetPartMidiAutomation {
            part,
            pitch_bends: vec![],
            control_changes: vec![],
            program_changes: vec![],
            aftertouch: vec![],
        },
    ];
    for patch in patches {
        assert!(apply_patch(&score, &[patch]).is_err());
    }
    for (part, staff) in [(99, 0), (0, 99)] {
        let patches = vec![
            ScorePatch::SetStaffConfiguration {
                part,
                staff,
                clef: Clef::Treble,
                transpose_semitones: 0,
            },
            ScorePatch::SetStaffPresentation {
                part,
                staff,
                value: StaffPresentation::default(),
            },
            ScorePatch::SetTablatureConfig {
                part,
                staff,
                value: None,
            },
        ];
        for patch in patches {
            assert!(apply_patch(&score, &[patch]).is_err());
        }
    }
    assert_eq!(serde_json::to_value(&score).unwrap(), original);
}

#[test]
fn print_credits_survive_metadata_patches_and_old_json() {
    let before = Score::new("Work", 120, 4, 4, 0, 1);
    let mut after = before.clone();
    after.metadata.print_title = "Printed title".into();
    after.metadata.print_subtitle = "Printed subtitle".into();
    let patched = apply_patch(&before, &score_patch(&before, &after)).unwrap();
    assert_eq!(patched.metadata.print_title, after.metadata.print_title);
    assert_eq!(
        patched.metadata.print_subtitle,
        after.metadata.print_subtitle
    );
    let mut old = serde_json::to_value(&before).unwrap();
    old["metadata"]
        .as_object_mut()
        .unwrap()
        .remove("print_title");
    old["metadata"]
        .as_object_mut()
        .unwrap()
        .remove("print_subtitle");
    let decoded: Score = serde_json::from_value(old).unwrap();
    assert_eq!(decoded.metadata.display_title(), "Work");
    assert!(decoded.metadata.print_title.is_empty());
}

#[test]
fn part_name_visibility_uses_lossless_replacement_patch() {
    let before = Score::new("T", 120, 4, 4, 0, 1);
    let mut after = before.clone();
    after.parts[0].name_hidden = true;
    after.parts[0].short_name_hidden = true;
    let patch = score_patch(&before, &after);
    let result = apply_patch(&before, &patch).unwrap();
    assert!(result.parts[0].name_hidden && result.parts[0].short_name_hidden);
    let mut old = serde_json::to_value(&before).unwrap();
    old["parts"][0]
        .as_object_mut()
        .unwrap()
        .remove("name_hidden");
    old["parts"][0]
        .as_object_mut()
        .unwrap()
        .remove("short_name_hidden");
    let restored: Score = serde_json::from_value(old).unwrap();
    assert!(!restored.parts[0].name_hidden && !restored.parts[0].short_name_hidden);
}

#[test]
fn print_defaults_are_omitted_but_authored_values_round_trip() {
    let mut score = Score::new("Work", 120, 4, 4, 0, 1);
    let json = serde_json::to_value(&score).unwrap();
    assert!(json["metadata"].get("print_title").is_none());
    assert!(json["metadata"].get("print_subtitle").is_none());
    assert!(json["parts"][0].get("name_hidden").is_none());
    assert!(json["parts"][0].get("short_name_hidden").is_none());
    score.metadata.print_title = "Print title".into();
    score.metadata.print_subtitle = "Subtitle".into();
    score.parts[0].name_hidden = true;
    score.parts[0].short_name_hidden = true;
    let json = serde_json::to_value(&score).unwrap();
    assert_eq!(json["metadata"]["print_title"], "Print title");
    assert_eq!(json["metadata"]["print_subtitle"], "Subtitle");
    assert_eq!(json["parts"][0]["name_hidden"], true);
    assert_eq!(json["parts"][0]["short_name_hidden"], true);
    let decoded: Score = serde_json::from_value(json).unwrap();
    assert_eq!(decoded.metadata.print_title, score.metadata.print_title);
    assert_eq!(
        decoded.metadata.print_subtitle,
        score.metadata.print_subtitle
    );
    assert!(decoded.parts[0].name_hidden && decoded.parts[0].short_name_hidden);
}

#[test]
fn diff_and_patch_preserve_score_level_texts() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.texts.push(StyledText {
        enclosure: None,
        position_beats: None,
        style: TextStyle::Expression,
        text: "Prelude".to_string(),
        placement: Some("above".to_string()),
        offset_x: Some(12.0),
        offset_y: Some(-8.0),
        relative_x: None,
        relative_y: None,
        metronome: None,
        runs: Vec::new(),
        other_dynamics: false,
    });

    let changes = diff(&a, &b);
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::ScoreTextChanged { old, new }
            if old.is_empty() && new == &b.texts
    )));

    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetScoreTexts { value } if value == &b.texts
    )));
    let result = apply_patch(&a, &patches).expect("score text patch failed");
    assert_eq!(result.texts, b.texts);
}

/// Each measure- and part-level edit is reported by name and replays exactly from its
/// patches; a removed part is reported at its index.
#[test]
fn measure_and_part_edits_are_diffed_by_kind_and_replay_from_patches() {
    let mut before = Score::new("Edits", 120, 4, 4, 0, 2);
    before.parts.push(before.parts[0].clone());
    type Edit = fn(&mut Score);
    let cases: [(&str, Edit); 6] = [
        ("MeasureTempo", |s| {
            s.parts[0].staves[0].measures[1].tempo = Some(84)
        }),
        ("FiguredBassGroups", |s| {
            s.parts[0].staves[0].measures[0].figured_bass_groups =
                serde_json::from_value(serde_json::json!([{
                    "position_beats": 1.0,
                    "duration_beats": 2.0,
                    "figures": [{"number": "6"}]
                }]))
                .unwrap()
        }),
        ("HarpPedalDiagrams", |s| {
            let mut diagram = HarpPedalDiagram::default();
            diagram.positions[3] = HarpPedalPosition::Sharp;
            s.parts[0].staves[0].measures[0].harp_pedal_diagrams = vec![diagram]
        }),
        ("TimedDynamics", |s| {
            s.parts[0].staves[0].measures[1].timed_dynamics = vec![TimedDynamicDirection {
                position_beats: 2.0,
                dynamic: Dynamic::Mf,
                above: Some(false),
                components: vec![],
            }]
        }),
        ("InstrumentDefinition", |s| {
            s.parts[1].instrument = Some(InstrumentDefinition::new("cello", "Cello"))
        }),
        ("PartRemoved", |s| {
            s.parts.pop();
        }),
    ];
    for (kind, edit) in cases {
        let mut after = before.clone();
        edit(&mut after);
        let changes = diff(&before, &after);
        let names: Vec<String> = changes.iter().map(|change| format!("{change:?}")).collect();
        assert!(
            names.iter().any(|name| name.starts_with(kind)),
            "{kind}: {names:?}"
        );
        let patched = apply_patch(&before, &score_patch(&before, &after)).unwrap();
        assert_eq!(
            serde_json::to_value(&patched).unwrap(),
            serde_json::to_value(&after).unwrap(),
            "{kind}"
        );
    }
}

#[test]
fn meter_change_is_diffed_and_patched_locally() {
    let before = Score::new("Meter", 120, 4, 4, 0, 2);
    let mut after = before.clone();
    after.parts[0].staves[0].measures[1].time_sig = Some(TimeSignature {
        numerator: 3,
        denominator: 4,
    });
    let changes = diff(&before, &after);
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::TimeSigChanged {
            part: 0,
            staff: 0,
            measure: 1,
            old: None,
            new: Some(_),
        }
    )));
    let patches = score_patch(&before, &after);
    assert!(
        !patches
            .iter()
            .any(|patch| matches!(patch, ScorePatch::ReplaceScore { .. }))
    );
    let patched = apply_patch(&before, &patches).unwrap();
    assert_eq!(
        serde_json::to_value(&patched).unwrap(),
        serde_json::to_value(&after).unwrap()
    );
}

#[test]
fn mixed_editor_changes_round_trip_as_local_patches() {
    let mut before = Score::new("Before", 120, 4, 4, 0, 2);
    before.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    before.parts[0].staves[0].measures[1].voices[0] = vec![
        Note::new(Pitch::new(Step::E, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::F, 4), Duration::Quarter),
    ];
    let mut after = before.clone();
    after.metadata.title = "After".into();
    after.metadata.composer = "Composer".into();
    after.metadata.lyricist = "Lyricist".into();
    after.metadata.copyright = "Copyright".into();
    after.metadata.work_number = "Op. 1".into();
    after.metadata.movement_title = "Prelude".into();
    after.settings.tempo_bpm = 96;
    after.parts[0].name = "Piano".into();
    after.parts[0].short_name = "Pno.".into();
    after.parts[0].midi_channel = 1;
    after.parts[0].midi_program = 41;
    after.parts[0].midi_pitch_bends.push(MidiPitchBend {
        tick: 240,
        channel: 1,
        value: 512,
    });
    after.parts[0].staves[0].clef = Clef::Bass;
    after.parts[0].staves[0].measures[0].voices[0][0] =
        Note::new(Pitch::new(Step::G, 3), Duration::Quarter);
    after.parts[0].staves[0].measures[0].voices[0]
        .push(Note::new(Pitch::new(Step::A, 3), Duration::Quarter));
    after.parts[0].staves[0].measures[1].voices[0].pop();

    let changes = diff(&before, &after);
    assert!(
        changes
            .iter()
            .any(|change| matches!(change, ScoreChange::PartMidiAutomationChanged { .. }))
    );
    assert!(
        changes
            .iter()
            .any(|change| matches!(change, ScoreChange::NoteModified { .. }))
    );
    assert!(
        changes
            .iter()
            .any(|change| matches!(change, ScoreChange::NoteAdded { .. }))
    );
    assert!(
        changes
            .iter()
            .any(|change| matches!(change, ScoreChange::NoteRemoved { .. }))
    );
    let patches = score_patch(&before, &after);
    assert!(
        !patches
            .iter()
            .any(|patch| matches!(patch, ScorePatch::ReplaceScore { .. }))
    );
    let result = apply_patch(&before, &patches).expect("local patches apply");
    assert_eq!(
        serde_json::to_value(result).expect("patched score"),
        serde_json::to_value(after).expect("expected score")
    );
}

#[test]
fn measure_presentation_changes_use_typed_diff_and_local_patch() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    let measure = &mut b.parts[0].staves[0].measures[0];
    measure.number = 8;
    measure.clef = Some(Clef::Bass);
    measure.tempo_text = Some("Allegro".to_string());
    measure.navigation = Some("D.S.".to_string());
    measure.expression_text = Some("espressivo".to_string());
    measure.multi_rest_count = Some(3);
    measure.system_break = true;
    measure.page_break = true;

    let changes = diff(&a, &b);
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::MeasurePresentationChanged {
            part: 0,
            staff: 0,
            measure: 0,
            old_number: 1,
            new_number: 8,
            old_clef: None,
            new_clef: Some(Clef::Bass),
            new_tempo_text: Some(text),
            new_navigation: Some(navigation),
            new_expression_text: Some(expression),
            new_multi_rest_count: Some(3),
            old_system_break: false,
            new_system_break: true,
            old_page_break: false,
            new_page_break: true,
            ..
        } if text == "Allegro" && navigation == "D.S." && expression == "espressivo"
    )));
    assert!(!changes.iter().any(|change| matches!(
        change,
        ScoreChange::UnrepresentedFieldChanged { path }
            if path == "parts[0].staves[0].measures[0].number"
    )));

    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetMeasurePresentation {
            part: 0,
            staff: 0,
            measure: 0,
            number: 8,
            clef: Some(Clef::Bass),
            tempo_text: Some(text),
            navigation: Some(navigation),
            expression_text: Some(expression),
            multi_rest_count: Some(3),
            system_break: true,
            page_break: true,
            section_break: false,
        } if text == "Allegro" && navigation == "D.S." && expression == "espressivo"
    )));
    assert!(
        !patches
            .iter()
            .any(|patch| matches!(patch, ScorePatch::ReplaceScore { .. }))
    );
    let json = serde_json::to_string(&patches).expect("measure presentation patch JSON");
    let decoded: Vec<ScorePatch> =
        serde_json::from_str(&json).expect("measure presentation patch should decode");
    let mut legacy_json: serde_json::Value = serde_json::from_str(&json).expect("patch JSON value");
    for patch in legacy_json.as_array_mut().expect("patch JSON array") {
        patch
            .as_object_mut()
            .expect("patch JSON object")
            .remove("section_break");
    }
    let legacy: Vec<ScorePatch> =
        serde_json::from_value(legacy_json).expect("legacy patch should decode");
    assert!(matches!(
        legacy.first(),
        Some(ScorePatch::SetMeasurePresentation {
            section_break: false,
            ..
        })
    ));
    let result = apply_patch(&a, &decoded).expect("measure presentation patch failed");
    assert_eq!(result.parts[0].staves[0].measures[0].number, 8);
    assert_eq!(result.parts[0].staves[0].measures[0].clef, Some(Clef::Bass));
    assert_eq!(
        serde_json::to_value(&result).expect("patched score JSON"),
        serde_json::to_value(&b).expect("expected score JSON")
    );
}

#[test]
fn chord_definition_changes_use_typed_diff_and_local_patch() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.chord_definitions.push(ChordDefinition {
        id: Some("c-major".to_string()),
        label: Some("C".to_string()),
        kind: Some("major".to_string()),
        fret_position: Some(0),
        tab_strings: Some("x32010".to_string()),
        tab_courses: None,
        members: Vec::new(),
        barres: Vec::new(),
    });

    let changes = diff(&a, &b);
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::ChordDefinitionsChanged { old, new }
            if old.is_empty() && new == &b.chord_definitions
    )));
    assert!(!changes.iter().any(|change| matches!(
        change,
        ScoreChange::UnrepresentedFieldChanged { path }
            if path == "chord_definitions"
    )));

    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetChordDefinitions { value } if value == &b.chord_definitions
    )));
    assert!(
        !patches
            .iter()
            .any(|patch| matches!(patch, ScorePatch::ReplaceScore { .. }))
    );
    let json = serde_json::to_string(&patches).expect("chord definition patch JSON");
    let decoded: Vec<ScorePatch> =
        serde_json::from_str(&json).expect("chord definition patch should decode");
    let result = apply_patch(&a, &decoded).expect("chord definition patch failed");
    assert_eq!(result.chord_definitions, b.chord_definitions);
}

#[test]
fn part_name_changes_use_typed_diff_and_local_patch() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.parts[0].name = "Violin".to_string();
    b.parts[0].short_name = "Vln.".to_string();
    b.parts[0].midi_channel = 4;
    b.parts[0].midi_program = 40;
    b.parts[0].midi_pitch_bends.push(MidiPitchBend {
        tick: 120,
        channel: 4,
        value: 2048,
    });
    b.parts[0].midi_control_changes.push(MidiControlChange {
        tick: 240,
        channel: 4,
        controller: 64,
        value: 127,
    });
    b.parts[0].midi_program_changes.push(MidiProgramChange {
        tick: 0,
        channel: 4,
        program: 40,
    });
    b.parts[0].midi_aftertouch.push(MidiAftertouch {
        tick: 360,
        channel: 4,
        key: Some(64),
        value: 80,
    });
    b.parts[0].staves[0].clef = Clef::Bass;
    b.parts[0].staves[0].transpose_semitones = -2;

    let changes = diff(&a, &b);
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::PartNamesChanged {
            part: 0,
            old_name,
            new_name,
            old_short_name,
            new_short_name,
        } if old_name == "Piano"
            && new_name == "Violin"
            && old_short_name == "Pno."
            && new_short_name == "Vln."
    )));
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::PartMidiChanged {
            part: 0,
            old_channel: 0,
            new_channel: 4,
            old_program: 0,
            new_program: 40,
        }
    )));
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::PartMidiAutomationChanged {
            part: 0,
            new_pitch_bends,
            new_control_changes,
            new_program_changes,
            new_aftertouch,
            ..
        } if new_pitch_bends == &b.parts[0].midi_pitch_bends
            && new_control_changes == &b.parts[0].midi_control_changes
            && new_program_changes == &b.parts[0].midi_program_changes
            && new_aftertouch == &b.parts[0].midi_aftertouch
    )));
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::StaffConfigurationChanged {
            part: 0,
            staff: 0,
            old_clef: Clef::Treble,
            new_clef: Clef::Bass,
            old_transpose_semitones: 0,
            new_transpose_semitones: -2,
        }
    )));
    assert!(!changes.iter().any(|change| matches!(
        change,
        ScoreChange::UnrepresentedFieldChanged { path }
            if path == "parts[0].name"
    )));

    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetPartNames {
            part: 0,
            name,
            short_name,
        } if name == "Violin" && short_name == "Vln."
    )));
    assert!(
        !patches
            .iter()
            .any(|patch| matches!(patch, ScorePatch::ReplaceScore { .. }))
    );
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetPartMidi {
            part: 0,
            channel: 4,
            program: 40,
        }
    )));
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetPartMidiAutomation {
            part: 0,
            pitch_bends,
            control_changes,
            program_changes,
            aftertouch,
        } if pitch_bends == &b.parts[0].midi_pitch_bends
            && control_changes == &b.parts[0].midi_control_changes
            && program_changes == &b.parts[0].midi_program_changes
            && aftertouch == &b.parts[0].midi_aftertouch
    )));
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetStaffConfiguration {
            part: 0,
            staff: 0,
            clef: Clef::Bass,
            transpose_semitones: -2,
        }
    )));
    let result = apply_patch(&a, &patches).expect("part name patch failed");
    assert_eq!(result.parts[0].name, b.parts[0].name);
    assert_eq!(result.parts[0].short_name, b.parts[0].short_name);
    assert_eq!(result.parts[0].midi_channel, b.parts[0].midi_channel);
    assert_eq!(result.parts[0].midi_program, b.parts[0].midi_program);
    assert_eq!(
        result.parts[0].midi_pitch_bends,
        b.parts[0].midi_pitch_bends
    );
    assert_eq!(
        result.parts[0].midi_control_changes,
        b.parts[0].midi_control_changes
    );
    assert_eq!(
        result.parts[0].midi_program_changes,
        b.parts[0].midi_program_changes
    );
    assert_eq!(result.parts[0].midi_aftertouch, b.parts[0].midi_aftertouch);
    assert_eq!(result.parts[0].staves[0].clef, b.parts[0].staves[0].clef);
    assert_eq!(
        result.parts[0].staves[0].transpose_semitones,
        b.parts[0].staves[0].transpose_semitones
    );
}

#[test]
fn diff_reports_measure_text_and_figured_bass_changes() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    let measure = &mut b.parts[0].staves[0].measures[0];
    measure.texts.push(StyledText {
        enclosure: None,
        position_beats: None,
        style: TextStyle::Lyrics,
        text: "la".to_string(),
        placement: None,
        offset_x: None,
        offset_y: None,
        relative_x: None,
        relative_y: None,
        metronome: None,
        runs: Vec::new(),
        other_dynamics: false,
    });
    measure.figured_bass.push(FiguredBassFigure {
        number: "6".to_string(),
        alter: None,
        prefix: None,
        suffix: None,
        extender: false,
    });

    let changes = diff(&a, &b);
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::MeasureTextChanged { part: 0, staff: 0, measure: 0, old, new }
            if old.is_empty() && new.len() == 1
    )));
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::FiguredBassChanged { part: 0, staff: 0, measure: 0, old, new }
            if old.is_empty() && new.len() == 1
    )));
}

#[test]
fn diff_reports_tablature_changes_and_patches_them_locally() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.parts[0].staves[0].tablature = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 2,
    });

    let changes = diff(&a, &b);
    assert!(!changes.iter().any(|change| matches!(
        change,
        ScoreChange::UnrepresentedFieldChanged { path }
            if path == "parts[0].staves[0].tablature"
    )));
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::TablatureConfigChanged { part: 0, staff: 0, old: None, new: Some(config) }
            if config.lines == 6 && config.capo == 2
    )));
    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetTablatureConfig { part: 0, staff: 0, value: Some(config) }
            if config.lines == 6 && config.capo == 2
    )));
    assert_eq!(
        apply_patch(&a, &patches).unwrap().parts[0].staves[0].tablature,
        b.parts[0].staves[0].tablature
    );
}

#[test]
fn diff_and_patch_preserve_hidden_time_signature() {
    let a = Score::new("Meter", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.parts[0].staves[0].measures[0].time_sig_hidden = true;
    assert!(diff(&a, &b).iter().any(|change| matches!(
        change,
        ScoreChange::TimeVisibilityChanged {
            old: false,
            new: true,
            ..
        }
    )));
    let patch = score_patch(&a, &b);
    assert!(matches!(
        patch.as_slice(),
        [ScorePatch::SetTimeVisibility { hidden: true, .. }]
    ));
    assert!(apply_patch(&a, &patch).unwrap().parts[0].staves[0].measures[0].time_sig_hidden);
}

#[test]
fn diff_and_patch_preserve_common_time_symbol() {
    let a = Score::new("Meter", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.parts[0].staves[0].measures[0].time_symbol = Some(TimeSymbol::Common);
    assert!(diff(&a, &b).iter().any(|change| matches!(
        change,
        ScoreChange::TimeSymbolChanged {
            part: 0,
            staff: 0,
            measure: 0,
            new: Some(TimeSymbol::Common),
            ..
        }
    )));
    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetTimeSymbol {
            part: 0,
            staff: 0,
            measure: 0,
            value: Some(TimeSymbol::Common)
        }
    )));
    assert_eq!(
        apply_patch(&a, &patches).unwrap().parts[0].staves[0].measures[0].time_symbol,
        Some(TimeSymbol::Common)
    );
}

#[test]
fn legacy_metronome_json_has_no_written_override() {
    let original = MetronomeMark {
        beat_unit: Duration::Quarter,
        beat_unit_dots: 0,
        per_minute: 120,
        parentheses: false,
        written: None,
        position_beats: None,
    };
    let mut json = serde_json::to_value(&original).unwrap();
    json.as_object_mut().unwrap().remove("written");
    let restored: MetronomeMark = serde_json::from_value(json).unwrap();
    assert_eq!(restored, original);
}

#[test]
fn diff_and_patch_preserve_written_metronome_marks() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.parts[0].staves[0].measures[0].metronome_mark = Some(MetronomeMark {
        beat_unit: Duration::Quarter,
        beat_unit_dots: 0,
        per_minute: 69,
        parentheses: true,
        written: Some(MetronomeText {
            per_minute: "ca 69".into(),
            before: "Moderato".into(),
            after: String::new(),
        }),
        position_beats: None,
    });
    let changes = diff(&a, &b);
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::MeasureMetronomeMarkChanged {
            part: 0,
            staff: 0,
            measure: 0,
            ..
        }
    )));
    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetMeasureMetronomeMark {
            part: 0,
            staff: 0,
            measure: 0,
            ..
        }
    )));
    assert_eq!(
        apply_patch(&a, &patches).unwrap().parts[0].staves[0].measures[0].metronome_mark,
        b.parts[0].staves[0].measures[0].metronome_mark
    );
}

#[test]
fn diff_reports_measure_tablature_changes_and_patches_them_locally() {
    let mut a = Score::new("T", 120, 4, 4, 0, 2);
    a.parts[0].staves[0].tablature = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 0,
    });
    let mut b = a.clone();
    b.parts[0].staves[0].measures[1].tablature_change = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![40, 45, 50, 55, 59, 64],
        capo: 3,
    });

    let changes = diff(&a, &b);
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::TablatureChangeChanged {
            part: 0,
            staff: 0,
            measure: 1,
            old: None,
            new: Some(config),
        } if config.capo == 3
    )));
    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetMeasureTablatureChange {
            part: 0,
            staff: 0,
            measure: 1,
            value: Some(config),
        } if config.capo == 3
    )));
    assert_eq!(
        apply_patch(&a, &patches).unwrap().parts[0].staves[0].measures[1].tablature_change,
        b.parts[0].staves[0].measures[1].tablature_change
    );
}

#[test]
fn diff_reports_measure_tempo_ramps_and_patches_them_locally() {
    let a = Score::new("Ramp", 120, 4, 4, 0, 2);
    let mut b = a.clone();
    b.parts[0].staves[0].measures[1].tempo_ramp_to = Some(72);

    assert!(diff(&a, &b).iter().any(|change| matches!(
        change,
        ScoreChange::MeasureTempoRampChanged {
            part: 0,
            staff: 0,
            measure: 1,
            old: None,
            new: Some(72),
        }
    )));
    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetMeasureTempoRamp {
            part: 0,
            staff: 0,
            measure: 1,
            value: Some(72),
        }
    )));
    assert_eq!(
        apply_patch(&a, &patches).expect("patch applies").parts[0].staves[0].measures[1]
            .tempo_ramp_to,
        b.parts[0].staves[0].measures[1].tempo_ramp_to
    );
}

#[test]
fn diff_reports_staff_presentation_changes_and_patches_them_locally() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.parts[0].staves[0].presentation = StaffPresentation {
        kind: StaffKind::Percussion,
        lines: 1,
        line_distance: 1.5,
        small: true,
        cutaway: true,
        visible: false,
        notehead_scheme: StaffNoteheadScheme::PitchNames,
        tablature_rhythm_display: TablatureRhythmDisplay::FretOnly,
        tablature_fret_mark_style: TablatureFretMarkStyle::Arabic,
    };

    let changes = diff(&a, &b);
    assert!(changes.iter().any(|change| matches!(
        change,
        ScoreChange::StaffPresentationChanged { part: 0, staff: 0, new, .. }
            if new == &b.parts[0].staves[0].presentation
    )));
    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetStaffPresentation { part: 0, staff: 0, value }
            if value == &b.parts[0].staves[0].presentation
    )));
    assert!(
        !patches
            .iter()
            .any(|patch| matches!(patch, ScorePatch::ReplaceScore { .. }))
    );
    assert_eq!(
        apply_patch(&a, &patches).unwrap().parts[0].staves[0].presentation,
        b.parts[0].staves[0].presentation
    );
}

#[test]
fn score_patch_uses_local_presentation_patch_for_display_fields() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.parts[0].name = "Piano".to_string();
    b.parts[0].staves[0].measures[0].expression_text = Some("dolce".to_string());
    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetMeasurePresentation {
            part: 0,
            staff: 0,
            measure: 0,
            expression_text: Some(text),
            ..
        } if text == "dolce"
    )));
    assert!(
        !patches
            .iter()
            .any(|patch| matches!(patch, ScorePatch::ReplaceScore { .. }))
    );
    let result = apply_patch(&a, &patches).expect("measure presentation patch failed");
    assert_eq!(result.parts[0].name, "Piano");
    assert_eq!(
        result.parts[0].staves[0].measures[0].expression_text,
        Some("dolce".to_string())
    );
}

#[test]
fn diff_detects_tempo_change() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.settings.tempo_bpm = 90;
    let changes = diff(&a, &b);
    assert_eq!(changes.len(), 1);
    assert!(matches!(
        changes[0],
        ScoreChange::TempoChanged { old: 120, new: 90 }
    ));
}

#[test]
fn diff_detects_title_change() {
    let a = Score::new("Old Title", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.metadata.title = "New Title".to_string();
    let changes = diff(&a, &b);
    assert!(
        changes
            .iter()
            .any(|c| matches!(c, ScoreChange::MetadataChanged { field, .. } if field == "title"))
    );
}

#[test]
fn diff_detects_note_modification() {
    let mut a = Score::new("T", 120, 4, 4, 0, 1);
    a.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let mut b = a.clone();
    b.parts[0].staves[0].measures[0].voices[0][0] =
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    let changes = diff(&a, &b);
    assert!(
        changes
            .iter()
            .any(|c| matches!(c, ScoreChange::NoteModified { .. }))
    );
}

#[test]
fn diff_detects_part_added() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    let mut p = Part::new("Violin", "Vln.");
    p.staves.push(Staff::new(Clef::Treble));
    b.parts.push(p);
    let changes = diff(&a, &b);
    assert!(
        changes
            .iter()
            .any(|c| matches!(c, ScoreChange::PartAdded { part_index: 1 }))
    );
}

#[test]
fn diff_detects_measure_tempo_change() {
    let a = Score::new("T", 120, 4, 4, 0, 2);
    let mut b = a.clone();
    b.parts[0].staves[0].measures[1].tempo = Some(60);
    let changes = diff(&a, &b);
    assert!(changes.iter().any(|c| matches!(
        c,
        ScoreChange::MeasureTempoChanged {
            measure: 1,
            old: None,
            new: Some(60),
            ..
        }
    )));
}

#[test]
fn diff_detects_barline_change() {
    use crate::model::notation::Barline;
    let a = Score::new("T", 120, 4, 4, 0, 2);
    let mut b = a.clone();
    b.parts[0].staves[0].measures[0].barline_left = Barline::RepeatStart;
    let changes = diff(&a, &b);
    assert!(
        changes
            .iter()
            .any(|c| matches!(c, ScoreChange::BarlineChanged { measure: 0, .. }))
    );
}

#[test]
fn diff_detects_rehearsal_change() {
    let a = Score::new("T", 120, 4, 4, 0, 2);
    let mut b = a.clone();
    b.parts[0].staves[0].measures[0].rehearsal = Some("A".to_string());
    let changes = diff(&a, &b);
    assert!(
        changes
            .iter()
            .any(|c| matches!(c, ScoreChange::RehearsalMarkChanged { measure: 0, .. }))
    );
}

#[test]
fn diff_detects_volta_change() {
    use super::VoltaBracket;
    let a = Score::new("T", 120, 4, 4, 0, 2);
    let mut b = a.clone();
    b.parts[0].staves[0].measures[0].volta = Some(VoltaBracket {
        number: 1,
        kind: "begin_end".into(),
        numbers: Vec::new(),
    });
    let changes = diff(&a, &b);
    assert!(
        changes
            .iter()
            .any(|c| matches!(c, ScoreChange::VoltaChanged { measure: 0, .. }))
    );
}

#[test]
fn diff_detects_key_signature_change() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.settings.key_signature.fifths = 2; // C major → D major
    let changes = diff(&a, &b);
    assert!(
        changes
            .iter()
            .any(|c| matches!(c, ScoreChange::KeySignatureChanged { .. }))
    );
}

#[test]
fn measure_key_signature_uses_typed_local_patch() {
    let a = Score::new("T", 120, 4, 4, 0, 1);
    let mut b = a.clone();
    b.parts[0].staves[0].measures[0].key_sig = Some(KeySignature {
        fifths: 2,
        mode: "major".to_string(),
    });
    let changes = diff(&a, &b);
    assert!(!changes.iter().any(|change| matches!(
        change,
        ScoreChange::UnrepresentedFieldChanged { path }
            if path == "parts[0].staves[0].measures[0].key_sig"
    )));
    let patches = score_patch(&a, &b);
    assert!(patches.iter().any(|patch| matches!(
        patch,
        ScorePatch::SetKeySignature {
            part: 0,
            staff: 0,
            measure: 0,
            value: Some(KeySignature { fifths: 2, .. }),
        }
    )));
    assert!(
        !patches
            .iter()
            .any(|patch| matches!(patch, ScorePatch::ReplaceScore { .. }))
    );
}

#[test]
fn diff_same_key_signature_no_change() {
    let a = Score::new("T", 120, 4, 4, 2, 1);
    let changes = diff(&a, &a);
    assert!(changes.is_empty());
}

#[test]
fn score_duration_secs_region_partial() {
    use super::score_duration_secs_region;
    // 4/4, 120 BPM, 4 measures → each measure = 2.0 s; region [1,2] = 4.0 s
    let score = Score::new("T", 120, 4, 4, 0, 4);
    let secs = score_duration_secs_region(&score, (1, 2));
    assert!((secs - 4.0).abs() < 0.01, "expected ~4.0 s, got {secs}");
}

#[test]
fn score_duration_secs_region_single_measure() {
    use super::score_duration_secs_region;
    // 4/4, 120 BPM → 1 measure = 2.0 s
    let score = Score::new("T", 120, 4, 4, 0, 4);
    let secs = score_duration_secs_region(&score, (0, 0));
    assert!((secs - 2.0).abs() < 0.01, "expected ~2.0 s, got {secs}");
}

// ── measure_beats_remaining ───────────────────────────────────────────────

#[test]
fn measure_beats_remaining_empty_voice_returns_full() {
    use super::measure_beats_remaining;
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0].clear();
    let rem = measure_beats_remaining(&score, 0, 0, 0, 0).unwrap();
    assert!(
        (rem - 4.0).abs() < 1e-9,
        "expected 4.0 remaining, got {rem}"
    );
}

#[test]
fn measure_beats_remaining_half_full_returns_half() {
    use super::measure_beats_remaining;
    use crate::model::pitch::Step;
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
    ];
    let rem = measure_beats_remaining(&score, 0, 0, 0, 0).unwrap();
    assert!(
        (rem - 2.0).abs() < 1e-9,
        "expected 2.0 remaining, got {rem}"
    );
}

#[test]
fn measure_beats_remaining_full_voice_returns_zero() {
    use super::measure_beats_remaining;
    use crate::model::pitch::Step;
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    let rem = measure_beats_remaining(&score, 0, 0, 0, 0).unwrap();
    assert!((rem).abs() < 1e-9, "expected 0.0 remaining, got {rem}");
}

#[test]
fn measure_beats_remaining_tuplet_accounting() {
    use super::measure_beats_remaining;
    use crate::model::notation::TupletInfo;
    use crate::model::pitch::Step;
    // 3 quarter-note triplets each take 2/3 of a beat → total 2.0 beats used → 2.0 remaining
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let tuplet = TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    };
    let mk = |step| {
        let mut n = Note::new(Pitch::new(step, 4), Duration::Quarter);
        n.tuplet = Some(tuplet.clone());
        n
    };
    score.parts[0].staves[0].measures[0].voices[0] = vec![mk(Step::C), mk(Step::D), mk(Step::E)];
    let rem = measure_beats_remaining(&score, 0, 0, 0, 0).unwrap();
    assert!(
        (rem - 2.0).abs() < 1e-9,
        "expected 2.0 remaining (triplets used 2.0), got {rem}"
    );
}

#[test]
fn measure_beats_remaining_out_of_range_returns_err() {
    use super::measure_beats_remaining;
    let score = Score::new("T", 120, 4, 4, 0, 1);
    assert!(measure_beats_remaining(&score, 99, 0, 0, 0).is_err());
    assert!(measure_beats_remaining(&score, 0, 99, 0, 0).is_err());
    assert!(measure_beats_remaining(&score, 0, 0, 99, 0).is_err());
    assert!(measure_beats_remaining(&score, 0, 0, 0, 4).is_err());
}

#[test]
fn note_content_eq_ignores_id() {
    use crate::model::pitch::Step;
    let mut a = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    let mut b = a.clone();
    b.id = "different-id".to_string();
    assert!(note_content_eq(&a, &b));
    // Actual pitch change should differ
    b.pitches[0] = Pitch::new(Step::D, 4);
    assert!(!note_content_eq(&a, &b));
    // stem_up difference
    let mut c = a.clone();
    a.stem_up = Some(true);
    c.stem_up = Some(false);
    assert!(!note_content_eq(&a, &c));
}

#[test]
fn diff_and_patch_preserve_note_print_visibility_and_placement() {
    let mut before = Score::new("Print metadata", 120, 4, 4, 0, 1);
    before.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(crate::Step::C, 4), Duration::Whole)];
    before.parts[0].staves[0].measures[0].voices[0][0]
        .articulations
        .push(Articulation::Staccato);
    for field in 0..3 {
        let mut after = before.clone();
        let note = &mut after.parts[0].staves[0].measures[0].voices[0][0];
        match field {
            0 => note.hidden_articulations = vec![0],
            1 => note.dynamic_above = Some(true),
            _ => {
                note.tuplet_display = Some(crate::TupletDisplay {
                    bracket: Some(false),
                    number: crate::TupletNumberDisplay::None,
                    above: None,
                });
            }
        }
        assert!(
            diff(&before, &after)
                .iter()
                .any(|change| matches!(change, ScoreChange::NoteModified { .. }))
        );
        let patched = apply_patch(&before, &score_patch(&before, &after)).unwrap();
        assert_eq!(
            serde_json::to_value(&patched).unwrap(),
            serde_json::to_value(&after).unwrap()
        );
    }
}

#[test]
fn suggested_stem_up_below_middle() {
    use crate::model::notation::Clef;
    // C4 = MIDI 60, Treble middle = B4 = 71 → stem up
    let pitches = vec![Pitch::new(Step::C, 4)];
    assert!(suggested_stem_up(&pitches, &Clef::Treble));
}

#[test]
fn suggested_stem_up_above_middle() {
    use crate::model::notation::Clef;
    // G5 = MIDI 79, Treble middle = 71 → stem down
    let pitches = vec![Pitch::new(Step::G, 5)];
    assert!(!suggested_stem_up(&pitches, &Clef::Treble));
}

#[test]
fn suggested_stem_up_at_middle_line() {
    use crate::model::notation::Clef;
    // B4 = MIDI 71, Treble middle = 71 → stem down (avg >= middle)
    let pitches = vec![Pitch::new(Step::B, 4)];
    assert!(!suggested_stem_up(&pitches, &Clef::Treble));
}

#[test]
fn suggested_stem_up_chord() {
    use crate::model::notation::Clef;
    // [C4=60, G4=67] avg=63.5 < 71 → stem up
    let pitches = vec![Pitch::new(Step::C, 4), Pitch::new(Step::G, 4)];
    assert!(suggested_stem_up(&pitches, &Clef::Treble));
}

#[test]
fn suggested_stem_up_bass_clef() {
    use crate::model::notation::Clef;
    // D3=50 is exactly at Bass middle line → stem down
    let pitches = vec![Pitch::new(Step::D, 3)];
    assert!(!suggested_stem_up(&pitches, &Clef::Bass));
    // C3=48 < 50 → stem up
    let pitches2 = vec![Pitch::new(Step::C, 3)];
    assert!(suggested_stem_up(&pitches2, &Clef::Bass));
}

#[test]
fn suggested_stem_up_empty_pitches() {
    use crate::model::notation::Clef;
    assert!(suggested_stem_up(&[], &Clef::Treble));
}

fn eighth(pitch: Pitch) -> Note {
    Note::new(pitch, Duration::Eighth)
}
fn quarter(pitch: Pitch) -> Note {
    Note::new(pitch, Duration::Quarter)
}
fn rest_eighth() -> Note {
    Note::rest(Duration::Eighth)
}

#[test]
fn compute_beams_4_4_four_eighths() {
    use crate::model::notation::{Clef, TimeSignature};
    let _ = Clef::Treble; // suppress unused import warning
    let ts = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let c4 = Pitch::new(Step::C, 4);
    let notes = vec![
        eighth(c4.clone()),
        eighth(c4.clone()),
        eighth(c4.clone()),
        eighth(c4.clone()),
    ];
    let beams = compute_beams(&notes, &ts);
    // 4 eighths in 4/4: beat size=1.0, two groups of 2 each
    assert_eq!(beams[0], BeamState::Begin);
    assert_eq!(beams[1], BeamState::End);
    assert_eq!(beams[2], BeamState::Begin);
    assert_eq!(beams[3], BeamState::End);
}

#[test]
fn compute_beams_4_4_all_eighth_one_group() {
    use crate::model::notation::TimeSignature;
    let ts = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let c4 = Pitch::new(Step::C, 4);
    // 2 eighths in a beat → group of 2
    let notes = vec![eighth(c4.clone()), eighth(c4.clone())];
    let beams = compute_beams(&notes, &ts);
    assert_eq!(beams[0], BeamState::Begin);
    assert_eq!(beams[1], BeamState::End);
}

#[test]
fn compute_beams_quarter_not_beamed() {
    use crate::model::notation::TimeSignature;
    let ts = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let c4 = Pitch::new(Step::C, 4);
    let notes = vec![quarter(c4.clone()), quarter(c4.clone())];
    let beams = compute_beams(&notes, &ts);
    assert_eq!(beams[0], BeamState::None);
    assert_eq!(beams[1], BeamState::None);
}

#[test]
fn compute_beams_rest_breaks_beam() {
    use crate::model::notation::TimeSignature;
    let ts = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let c4 = Pitch::new(Step::C, 4);
    let notes = vec![eighth(c4.clone()), rest_eighth(), eighth(c4.clone())];
    let beams = compute_beams(&notes, &ts);
    // rest breaks beam group
    assert_eq!(beams[0], BeamState::None);
    assert_eq!(beams[1], BeamState::None);
    assert_eq!(beams[2], BeamState::None);
}

#[test]
fn compute_beams_6_8_compound() {
    use crate::model::notation::TimeSignature;
    let ts = TimeSignature {
        numerator: 6,
        denominator: 8,
    };
    let c4 = Pitch::new(Step::C, 4);
    // 6 eighths in 6/8 compound → two groups of 3 (beam size=1.5 beats)
    let notes: Vec<Note> = (0..6).map(|_| eighth(c4.clone())).collect();
    let beams = compute_beams(&notes, &ts);
    assert_eq!(beams[0], BeamState::Begin);
    assert_eq!(beams[1], BeamState::Continue);
    assert_eq!(beams[2], BeamState::End);
    assert_eq!(beams[3], BeamState::Begin);
    assert_eq!(beams[4], BeamState::Continue);
    assert_eq!(beams[5], BeamState::End);
}

#[test]
fn compute_beams_single_eighth() {
    use crate::model::notation::TimeSignature;
    let ts = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let c4 = Pitch::new(Step::C, 4);
    let notes = vec![eighth(c4.clone())];
    let beams = compute_beams(&notes, &ts);
    assert_eq!(beams[0], BeamState::None);
}

#[test]
fn compute_beams_stops_fifteen_in_eight_tuplet_at_the_beat_boundary() {
    let ts = TimeSignature {
        numerator: 2,
        denominator: 4,
    };
    let pitch = Pitch::new(Step::C, 4);
    let mut tuplet_note = Note::new(pitch.clone(), Duration::ThirtySecond);
    tuplet_note.tuplet = Some(TupletInfo {
        actual_notes: 15,
        normal_notes: 8,
    });
    let mut notes = vec![tuplet_note; 15];
    notes.extend([eighth(pitch.clone()), eighth(pitch)]);
    let original = serde_json::to_value(&notes).unwrap();

    let beams = compute_beams(&notes, &ts);
    let mut expected = vec![BeamState::Begin];
    expected.extend([BeamState::Continue; 13]);
    expected.extend([BeamState::End, BeamState::Begin, BeamState::End]);
    assert_eq!(beams, expected);
    assert_eq!(
        serde_json::to_value(&notes).unwrap(),
        original,
        "beam inference must not change notation or timing"
    );
    assert!((notes[..15].iter().map(Note::beats).sum::<f64>() - 1.0).abs() < 1e-12);
}
