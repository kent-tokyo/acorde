use super::*;
use crate::model::{pitch::Step, score::Score, validate::validate};

fn note(step: Step, octave: i8, duration: Duration) -> Note {
    Note::new(Pitch::new(step, octave), duration)
}

fn guided_fixture() -> Score {
    let mut score = Score::new("melody", 120, 4, 4, 0, 2);
    let first = &mut score.parts[0].staves[0].measures[0];
    first.number = 0;
    first.actual_length = super::super::score::MeasureLength::from_beats(1.0);
    first.voices[0] = vec![note(Step::C, 5, Duration::Quarter)];
    let second = &mut score.parts[0].staves[0].measures[1];
    second.voices[0] = vec![note(Step::D, 5, Duration::Whole)];
    second.barline_right = Barline::RepeatEnd;
    score
}

fn guided_options(pattern: AccordionPattern) -> GuidedAccordionOptions {
    let chord = |root: &str| {
        serde_json::from_value(serde_json::json!({"root": root, "kind": "major", "bass": null}))
            .unwrap()
    };
    GuidedAccordionOptions {
        pattern,
        chords: vec![
            PositionedAccordionChord {
                measure_index: 0,
                offset_beats: 0.0,
                chord: chord("C"),
            },
            PositionedAccordionChord {
                measure_index: 1,
                offset_beats: 0.0,
                chord: chord("G"),
            },
        ],
    }
}

#[test]
fn guided_patterns_preserve_source_and_pickup_repeat_timing() {
    let score = guided_fixture();
    let before = serde_json::to_value(&score).unwrap();
    let original_events: Vec<_> = crate::to_playback_events(&score, &Default::default())
        .into_iter()
        .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
        .collect();
    let mut bass_patterns = Vec::new();
    for pattern in [
        AccordionPattern::HeldBassChord,
        AccordionPattern::AlternatingBassChord,
        AccordionPattern::Arpeggio,
    ] {
        let result = arrange_with_explicit_chords(&score, guided_options(pattern));
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let arranged = result.score.expect("valid arrangement");
        assert_eq!(arranged.parts.len(), 1);
        assert_eq!(arranged.parts[0].staves.len(), 2);
        assert_eq!(arranged.parts[0].staves[0].measures[0].number, 0);
        assert_eq!(
            arranged.parts[0].staves[1].measures[0].actual_length,
            score.parts[0].staves[0].measures[0].actual_length
        );
        assert_eq!(
            arranged.parts[0].staves[1].measures[1].barline_right,
            Barline::RepeatEnd
        );
        assert_eq!(
            arranged.parts[0].staves[0].measures[0].voices[0][0].id,
            score.parts[0].staves[0].measures[0].voices[0][0].id
        );
        let melody_events: Vec<_> = crate::to_playback_events(&arranged, &Default::default())
            .into_iter()
            .filter(|event| {
                event
                    .source
                    .as_ref()
                    .is_some_and(|address| address.staff == 0)
            })
            .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
            .collect();
        assert_eq!(melody_events, original_events);
        bass_patterns.push(
            arranged.parts[0].staves[1].measures[1].voices[0]
                .iter()
                .map(|note| {
                    (
                        note.pitches.iter().map(Pitch::to_midi).collect::<Vec<_>>(),
                        note.beats(),
                    )
                })
                .collect::<Vec<_>>(),
        );
    }
    assert_ne!(bass_patterns[0], bass_patterns[1]);
    assert_ne!(bass_patterns[1], bass_patterns[2]);
    assert_eq!(serde_json::to_value(&score).unwrap(), before);
}

#[test]
fn repeated_harmony_does_not_restart_pulse_arpeggio_or_walking_patterns() {
    let mut score = Score::new("same harmony", 60, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    for pattern in [
        AccordionPattern::AlternatingBassChord,
        AccordionPattern::Arpeggio,
        AccordionPattern::RisingArpeggio,
        AccordionPattern::AlbertiBass,
        AccordionPattern::WalkingBass,
    ] {
        let mut single = guided_options(pattern);
        single.chords.truncate(1);
        let mut repeated = single.clone();
        let mut redundant = single.chords[0].clone();
        redundant.offset_beats = 2.0;
        repeated.chords.push(redundant);
        let baseline = arrange_with_explicit_chords(&score, single);
        let actual = arrange_with_explicit_chords(&score, repeated.clone());
        assert!(
            baseline.diagnostics.is_empty(),
            "{pattern:?}: {:?}",
            baseline.diagnostics
        );
        assert!(
            actual.diagnostics.is_empty(),
            "{pattern:?}: {:?}",
            actual.diagnostics
        );
        assert_eq!(actual.resolved_options, repeated);
        let left = |score: &Score| {
            score.parts[0].staves[1].measures[0].voices[0]
                .iter()
                .map(|note| {
                    (
                        note.pitches.iter().map(Pitch::to_midi).collect::<Vec<_>>(),
                        note.beats(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            left(baseline.score.as_ref().unwrap()),
            left(actual.score.as_ref().unwrap()),
            "{pattern:?}"
        );
    }
}

#[test]
fn changed_harmony_keeps_measure_phase_across_pickup_and_three_four() {
    let mut score = Score::new("pickup phase", 60, 3, 4, 0, 2);
    score.parts[0].staves[0].measures[0].actual_length =
        super::super::score::MeasureLength::from_beats(1.0);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Quarter)];
    let mut dotted = note(Step::G, 5, Duration::Half);
    dotted.dot_count = 1;
    score.parts[0].staves[0].measures[1].voices[0] = vec![dotted];
    let mut options = guided_options(AccordionPattern::AlternatingBassChord);
    options.chords[1].offset_beats = 1.0;
    let result = arrange_with_explicit_chords(&score, options);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let arranged = result.score.unwrap();
    let midi = |bar: usize| {
        arranged.parts[0].staves[1].measures[bar].voices[0]
            .iter()
            .map(|note| note.pitches.iter().map(Pitch::to_midi).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    assert_eq!(midi(0), vec![vec![36]]);
    // The inherited C starts the new bar. G begins on its second beat,
    // where the measure-anchored pattern calls for the chord, then D bass.
    assert_eq!(midi(1), vec![vec![36], vec![67, 71, 74], vec![50]]);
    assert_eq!(
        arranged.parts[0].staves[0].measures[0].actual_length,
        score.parts[0].staves[0].measures[0].actual_length
    );
}

#[test]
fn four_four_arpeggios_keep_phase_after_weak_beat_chord_change() {
    let mut score = Score::new("arpeggio change", 60, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    for (pattern, expected) in [
        (AccordionPattern::Arpeggio, 74),
        (AccordionPattern::RisingArpeggio, 74),
        (AccordionPattern::AlbertiBass, 71),
    ] {
        let mut options = guided_options(pattern);
        options.chords[1].measure_index = 0;
        options.chords[1].offset_beats = 1.0;
        let result = arrange_with_explicit_chords(&score, options);
        assert!(
            result.diagnostics.is_empty(),
            "{pattern:?}: {:?}",
            result.diagnostics
        );
        let arranged = result.score.unwrap();
        let left = &arranged.parts[0].staves[1].measures[0].voices[0];
        assert_eq!(left.len(), 8);
        assert_eq!(left[2].pitches[0].to_midi(), expected, "{pattern:?}");
    }
}

#[test]
fn layered_and_preset_paths_use_the_same_continuous_pattern() {
    let mut score = Score::new("layered pulse", 60, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    let mut guided = guided_options(AccordionPattern::AlternatingBassChord);
    guided.chords.truncate(1);
    let mut repeated = guided.chords[0].clone();
    repeated.offset_beats = 2.0;
    guided.chords.push(repeated);
    let direct = arrange_with_explicit_chords(&score, guided.clone());
    let layered = arrange_with_layers(
        &score,
        LayeredAccordionOptions {
            chords: guided.chords.clone(),
            alternative_chords: None,
            inversion: None,
            accompaniment: Some(AccordionPattern::AlternatingBassChord),
            melodic_voice: AccordionMelodicVoice::Unchanged,
            swing: AccordionSwingPolicy::Straight,
            bass_mode: AccordionBassMode::FreeBass,
        },
    );
    let preset = crate::arrange_accordion_preset(
        &score,
        crate::AccordionPresetSelection {
            chords: guided.chords,
            alternative_chords: None,
            inversion: None,
            bass_mode: AccordionBassMode::FreeBass,
        },
        "alternating-bass",
    );
    for arranged in [
        direct.score.unwrap(),
        layered.score.unwrap(),
        preset.score.unwrap(),
    ] {
        let left = &arranged.parts[0].staves[1].measures[0].voices[0];
        assert_eq!(left[2].pitches[0].to_midi(), 43);
        assert_eq!(left.len(), 4);
    }
}

#[test]
fn guided_arrangement_rejects_uncovered_unsupported_and_out_of_range_input() {
    let score = guided_fixture();
    let mut options = guided_options(AccordionPattern::Arpeggio);
    options.chords.remove(0);
    let result = arrange_with_explicit_chords(&score, options);
    assert!(result.score.is_none());
    assert_eq!(result.diagnostics[0].code, "missing-chords");

    let mut options = guided_options(AccordionPattern::AlternatingBassChord);
    options.chords[1].offset_beats = 0.5;
    let result = arrange_with_explicit_chords(&score, options);
    assert!(result.score.is_none());
    assert_eq!(result.diagnostics[0].code, "unsupported-rhythm");

    let mut high = guided_fixture();
    high.parts[0].staves[0].measures[0].voices[0][0].pitches[0] = Pitch::new(Step::C, 9);
    let result =
        arrange_with_explicit_chords(&high, guided_options(AccordionPattern::HeldBassChord));
    assert!(result.score.is_none());
    assert_eq!(result.diagnostics[0].code, "out-of-range");
}

#[test]
fn guided_arrangement_carries_explicit_harmony_into_internal_short_bar() {
    let mut score = Score::new("short cadence", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    let cadence = &mut score.parts[0].staves[0].measures[1];
    cadence.actual_length = super::super::score::MeasureLength::from_beats(3.0);
    let mut dotted = note(Step::D, 5, Duration::Half);
    dotted.dot_count = 1;
    cadence.voices[0] = vec![dotted];
    let cadence_length = cadence.actual_length;
    let mut options = guided_options(AccordionPattern::AlternatingBassChord);
    options.chords.pop();
    let first = arrange_with_explicit_chords(&score, options.clone());
    let second = arrange_with_explicit_chords(&score, options);
    assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
    let arranged = first.score.unwrap();
    assert_eq!(
        arranged.parts[0].staves[1].measures[1].actual_length,
        cadence_length
    );
    let left = |score: &Score| {
        crate::to_playback_events(score, &Default::default())
            .into_iter()
            .filter(|event| {
                event
                    .source
                    .as_ref()
                    .is_some_and(|address| address.staff == 1)
            })
            .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
            .collect::<Vec<_>>()
    };
    assert_eq!(left(&arranged), left(second.score.as_ref().unwrap()));
    let mut starts = left(&arranged)
        .iter()
        .map(|event| event.1)
        .collect::<Vec<_>>();
    starts.dedup();
    assert_eq!(starts, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
}

fn layered_options(pattern: AccordionPattern) -> LayeredAccordionOptions {
    let guided = guided_options(pattern);
    LayeredAccordionOptions {
        chords: guided.chords,
        alternative_chords: None,
        inversion: None,
        accompaniment: Some(pattern),
        melodic_voice: AccordionMelodicVoice::Unchanged,
        swing: AccordionSwingPolicy::Straight,
        bass_mode: AccordionBassMode::FreeBass,
    }
}

#[test]
fn extended_accompaniments_are_distinct_and_walking_approaches_next_bass() {
    let score = guided_fixture();
    let mut signatures = std::collections::BTreeSet::new();
    for pattern in [
        AccordionPattern::HeldBassChord,
        AccordionPattern::BassChordPulse,
        AccordionPattern::AlternatingBassChord,
        AccordionPattern::Arpeggio,
        AccordionPattern::RisingArpeggio,
        AccordionPattern::AlbertiBass,
        AccordionPattern::OffbeatChords,
        AccordionPattern::WalkingBass,
    ] {
        let result = arrange_with_layers(&score, layered_options(pattern));
        assert!(
            result.diagnostics.is_empty(),
            "{pattern:?}: {:?}",
            result.diagnostics
        );
        let arranged = result.score.unwrap();
        let signature = arranged.parts[0].staves[1].measures[1].voices[0]
            .iter()
            .map(|note| {
                (
                    note.is_rest,
                    note.pitches.iter().map(Pitch::to_midi).collect::<Vec<_>>(),
                    note.beats().to_bits(),
                )
            })
            .collect::<Vec<_>>();
        assert!(
            signatures.insert(format!("{signature:?}")),
            "duplicate pattern: {pattern:?}"
        );
        if pattern == AccordionPattern::WalkingBass {
            let pickup = &arranged.parts[0].staves[1].measures[0].voices[0][0];
            assert_eq!(
                pickup.pitches[0].to_midi(),
                42,
                "approaches G bass (43) from below"
            );
        }
    }
}

#[test]
fn explicit_seventh_harmony_and_inversion_change_only_generated_notes() {
    let score = guided_fixture();
    let original = serde_json::to_value(&score).unwrap();
    let mut options = layered_options(AccordionPattern::HeldBassChord);
    options.chords[0].chord.kind = "major-seventh".to_string();
    options.chords[1].chord.kind = "dominant".to_string();
    let result = arrange_with_layers(&score, options.clone());
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let arranged = result.score.unwrap();
    assert_eq!(
        serde_json::to_value(&arranged.parts[0].staves[0]).unwrap(),
        serde_json::to_value(&score.parts[0].staves[0]).unwrap(),
        "the authored melody staff must be identical in the JSON contract"
    );
    assert!(
        arranged.parts[0].staves[1].measures[0].voices[0][0]
            .pitches
            .iter()
            .any(|pitch| pitch.to_midi() == 71)
    );
    assert!(
        arranged.parts[0].staves[1].measures[1].voices[0][0]
            .pitches
            .iter()
            .any(|pitch| pitch.to_midi() == 77)
    );
    assert_eq!(
        arranged.parts[0].staves[0].measures[0].voices[0][0].id,
        score.parts[0].staves[0].measures[0].voices[0][0].id
    );

    options.alternative_chords = Some(guided_options(AccordionPattern::HeldBassChord).chords);
    options.alternative_chords.as_mut().unwrap()[0].chord.root = "F".to_string();
    options.inversion = Some(AccordionInversion::First);
    let alternative = arrange_with_layers(&score, options);
    assert!(
        alternative.diagnostics.is_empty(),
        "{:?}",
        alternative.diagnostics
    );
    assert_eq!(
        alternative.resolved_chords[0].chord.bass.as_deref(),
        Some("A")
    );
    assert_eq!(
        alternative.score.unwrap().parts[0].staves[1].measures[0].voices[0][0].pitches[0].to_midi(),
        45
    );
    assert_eq!(serde_json::to_value(&score).unwrap(), original);
}

#[test]
fn each_inversion_puts_its_chord_tone_in_the_bass() {
    let mut score = Score::new("inversions", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    let arrange = |inversion| {
        let mut options = layered_options(AccordionPattern::HeldBassChord);
        options.chords.truncate(1);
        options.chords[0].chord.root = "F".to_string();
        options.chords[0].chord.kind = "major".to_string();
        options.inversion = Some(inversion);
        arrange_with_layers(&score, options)
    };
    for (inversion, bass) in [
        (AccordionInversion::Root, "F"),
        (AccordionInversion::First, "A"),
        (AccordionInversion::Second, "C"),
        (AccordionInversion::Nearby, "F"),
    ] {
        let result = arrange(inversion);
        assert!(
            result.diagnostics.is_empty(),
            "{inversion:?}: {:?}",
            result.diagnostics
        );
        assert_eq!(
            result.resolved_chords[0].chord.bass.as_deref(),
            Some(bass),
            "{inversion:?}"
        );
    }
    // A triad has no fourth tone for a third inversion.
    let result = arrange(AccordionInversion::Third);
    assert!(result.score.is_none());
    assert!(
        format!("{:?}", result.diagnostics).contains("requested inversion has no chord tone"),
        "{:?}",
        result.diagnostics
    );
}

#[test]
fn supplied_jazz_sevenths_have_exact_pitch_classes_and_symbols() {
    let mut score = Score::new("sevenths", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    for (root, kind, expected) in [
        ("C", "major-seventh", [0, 4, 7, 11]),
        ("F", "major-seventh", [5, 9, 0, 4]),
        ("A", "minor-seventh", [9, 0, 4, 7]),
        ("D", "minor-seventh", [2, 5, 9, 0]),
        ("E", "minor-seventh", [4, 7, 11, 2]),
        ("G", "dominant", [7, 11, 2, 5]),
        ("E", "dominant", [4, 8, 11, 2]),
    ] {
        let mut options = layered_options(AccordionPattern::HeldBassChord);
        options.chords.truncate(1);
        options.chords[0].chord.root = root.to_string();
        options.chords[0].chord.kind = kind.to_string();
        let result = arrange_with_layers(&score, options);
        assert!(
            result.diagnostics.is_empty(),
            "{root} {kind}: {:?}",
            result.diagnostics
        );
        let arranged = result.score.unwrap();
        let chord = &arranged.parts[0].staves[1].measures[0].voices[0][0];
        assert_eq!(
            chord
                .pitches
                .iter()
                .skip(1)
                .map(|pitch| pitch.to_midi() % 12)
                .collect::<Vec<_>>(),
            expected.map(|value| value as i16)
        );
        assert_eq!(
            chord
                .chord_symbol
                .as_ref()
                .map(|symbol| (symbol.root.as_str(), symbol.kind.as_str())),
            Some((root, kind))
        );
    }
}

#[test]
fn notated_swing_is_exact_two_to_one_without_measure_drift() {
    let score = guided_fixture();
    let mut options = layered_options(AccordionPattern::BassChordPulse);
    options.swing = AccordionSwingPolicy::NotatedAccompanimentTwoToOne;
    let result = arrange_with_layers(&score, options);
    assert!(result.notated_swing);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let arranged = result.score.unwrap();
    let notes = &arranged.parts[0].staves[1].measures[1].voices[0];
    assert_eq!(notes.len(), 8);
    assert_eq!(
        crate::tuplet_group_ranges(notes),
        [(0, 1), (2, 3), (4, 5), (6, 7)]
    );
    for pair in notes.chunks(2) {
        assert_eq!(pair.len(), 2);
        assert!((pair[0].beats() / pair[1].beats() - 2.0).abs() < 1e-9);
        assert_eq!(
            pair[0]
                .tuplet
                .as_ref()
                .map(|tuplet| (tuplet.actual_notes, tuplet.normal_notes)),
            Some((3, 2))
        );
    }
    assert!((notes.iter().map(Note::beats).sum::<f64>() - 4.0).abs() < 1e-9);
    let starts = crate::to_playback_events(&arranged, &Default::default())
        .into_iter()
        .filter(|event| {
            event
                .source
                .as_ref()
                .is_some_and(|address| address.staff == 1 && address.measure == 1)
        })
        .map(|event| event.time_beats)
        .collect::<Vec<_>>();
    assert!(
        starts
            .iter()
            .any(|time| (*time - (1.0 + 2.0 / 3.0)).abs() < 1e-9)
    );
}

#[test]
fn melodic_voice_layer_is_independent_of_accompaniment() {
    let mut score = Score::new("layers", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::G, 4, Duration::Whole)];
    let mut options = layered_options(AccordionPattern::BassChordPulse);
    options.chords.truncate(1);
    options.melodic_voice = AccordionMelodicVoice::ThirdBelow;
    let with_voice = arrange_with_layers(&score, options.clone());
    assert!(
        with_voice.diagnostics.is_empty(),
        "{:?}",
        with_voice.diagnostics
    );
    let arranged = with_voice.score.unwrap();
    assert_eq!(
        arranged.parts[0].staves[0].measures[0].voices[1][0].pitches[0].to_midi(),
        64
    );
    options.melodic_voice = AccordionMelodicVoice::Unchanged;
    let without_voice = arrange_with_layers(&score, options.clone()).score.unwrap();
    let bass = |score: &Score| {
        score.parts[0].staves[1].measures[0].voices[0]
            .iter()
            .map(|note| {
                (
                    note.pitches.iter().map(Pitch::to_midi).collect::<Vec<_>>(),
                    note.beats(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(bass(&arranged), bass(&without_voice));
    options.accompaniment = None;
    options.melodic_voice = AccordionMelodicVoice::ThirdBelow;
    let without_bass = arrange_with_layers(&score, options);
    assert!(
        without_bass.score.as_ref().unwrap().parts[0].staves[1].measures[0].voices[0].is_empty()
    );
    assert_eq!(
        without_bass.score.unwrap().parts[0].staves[0].measures[0].voices[1][0].pitches[0]
            .to_midi(),
        64
    );

    score.parts[0].staves[0].measures[0].voices[0][0].pitches[0] = Pitch::new(Step::C, 5);
    for (voice, expected) in [
        (AccordionMelodicVoice::SixthBelow, 64),
        (AccordionMelodicVoice::OctaveBelow, 60),
    ] {
        let mut options = layered_options(AccordionPattern::HeldBassChord);
        options.chords.truncate(1);
        options.melodic_voice = voice;
        let result = arrange_with_layers(&score, options);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(
            result.score.unwrap().parts[0].staves[0].measures[0].voices[1][0].pitches[0].to_midi(),
            expected
        );
    }
}

#[test]
fn standard_bass_rejects_augmented_chords_without_partial_score() {
    let score = guided_fixture();
    let mut options = layered_options(AccordionPattern::HeldBassChord);
    options.bass_mode = AccordionBassMode::StandardBass;
    options.chords[0].chord.kind = "augmented".to_string();
    let result = arrange_with_layers(&score, options);
    assert!(result.score.is_none());
    assert_eq!(result.diagnostics[0].code, "unsupported-standard-bass");
}

#[test]
fn walking_bass_keeps_pickups_rests_and_supported_meters_aligned() {
    for (numerator, duration, dots) in [
        (2, Duration::Quarter, 0),
        (3, Duration::Half, 0),
        (4, Duration::Half, 1),
    ] {
        let mut score = Score::new("meter", 120, numerator, 4, 0, 2);
        score.parts[0].staves[0].measures[0].actual_length =
            super::super::score::MeasureLength::from_beats(1.0);
        score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Quarter)];
        let mut final_note = note(Step::G, 4, duration);
        final_note.dot_count = dots;
        score.parts[0].staves[0].measures[1].voices[0] =
            vec![Note::rest(Duration::Quarter), final_note];
        let result = arrange_with_layers(&score, layered_options(AccordionPattern::WalkingBass));
        assert!(
            result.diagnostics.is_empty(),
            "{numerator}/4: {:?}",
            result.diagnostics
        );
        let arranged = result.score.unwrap();
        assert!(
            (arranged.parts[0].staves[1].measures[0].voices[0]
                .iter()
                .map(Note::beats)
                .sum::<f64>()
                - 1.0)
                .abs()
                < 1e-9
        );
        assert!(
            (arranged.parts[0].staves[1].measures[1].voices[0]
                .iter()
                .map(Note::beats)
                .sum::<f64>()
                - f64::from(numerator))
            .abs()
                < 1e-9
        );
        let melody = crate::to_playback_events(&arranged, &Default::default())
            .into_iter()
            .filter(|event| {
                event
                    .source
                    .as_ref()
                    .is_some_and(|address| address.staff == 0)
            })
            .map(|event| event.time_beats)
            .collect::<Vec<_>>();
        assert_eq!(melody, [0.0, 2.0]);
    }
}

#[test]
fn layered_score_preserves_accidental_pickup_meter_change_and_short_final_bar() {
    let mut score = Score::new("mixed bars", 120, 4, 4, 0, 3);
    let first = &mut score.parts[0].staves[0].measures[0];
    first.number = 0;
    first.actual_length = super::super::score::MeasureLength::from_beats(1.0);
    first.voices[0] = vec![Note::new(
        Pitch::with_alter(Step::C, 5, 1),
        Duration::Quarter,
    )];
    let middle = &mut score.parts[0].staves[0].measures[1];
    middle.time_sig = Some(super::super::notation::TimeSignature {
        numerator: 3,
        denominator: 4,
    });
    middle.voices[0] = vec![
        Note::rest(Duration::Quarter),
        note(Step::G, 4, Duration::Half),
    ];
    let last = &mut score.parts[0].staves[0].measures[2];
    last.time_sig = Some(super::super::notation::TimeSignature {
        numerator: 4,
        denominator: 4,
    });
    last.actual_length = super::super::score::MeasureLength::from_beats(2.0);
    last.voices[0] = vec![note(Step::F, 4, Duration::Half)];

    let input_json = serde_json::to_value(&score).unwrap();
    let input_staff = serde_json::to_value(&score.parts[0].staves[0]).unwrap();
    let mut options = layered_options(AccordionPattern::WalkingBass);
    options.chords.push(PositionedAccordionChord {
        measure_index: 2,
        offset_beats: 0.0,
        chord: serde_json::from_value(serde_json::json!({"root":"F","kind":"major","bass":null}))
            .unwrap(),
    });
    let result = arrange_with_layers(&score, options);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let arranged = result.score.unwrap();
    assert_eq!(
        serde_json::to_value(&arranged.parts[0].staves[0]).unwrap(),
        input_staff
    );
    assert_eq!(serde_json::to_value(&score).unwrap(), input_json);
    let left = &arranged.parts[0].staves[1].measures;
    assert_eq!(
        left.iter()
            .map(|bar| bar.voices[0].iter().map(Note::beats).sum::<f64>())
            .collect::<Vec<_>>(),
        [1.0, 3.0, 2.0]
    );
    assert_eq!(
        left[1].time_sig.as_ref().map(|meter| meter.numerator),
        Some(3)
    );
    assert_eq!(
        left[2].actual_length,
        super::super::score::MeasureLength::from_beats(2.0)
    );
    let melody_events = |source: &Score| {
        crate::to_playback_events(source, &Default::default())
            .into_iter()
            .filter(|event| {
                event
                    .source
                    .as_ref()
                    .is_some_and(|address| address.staff == 0)
            })
            .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
            .collect::<Vec<_>>()
    };
    assert_eq!(melody_events(&arranged), melody_events(&score));
}

fn reduction_fixture() -> Score {
    let mut score = guided_fixture();
    let mut bass = score.parts[0].clone();
    bass.name = "bass".to_string();
    bass.staves[0].clef = Clef::Bass;
    bass.staves[0].measures[0].voices[0] = vec![note(Step::C, 3, Duration::Quarter)];
    bass.staves[0].measures[1].voices[0] = vec![note(Step::G, 3, Duration::Whole)];
    let mut middle = bass.clone();
    middle.name = "countermelody".to_string();
    middle.staves[0].measures[0].voices[0] = vec![note(Step::E, 4, Duration::Quarter)];
    middle.staves[0].measures[1].voices[0] = vec![note(Step::F, 4, Duration::Whole)];
    score.parts.push(bass);
    score.parts.push(middle);
    score
}

fn reduction_options(policy: AccordionLossPolicy) -> AccordionReductionOptions {
    AccordionReductionOptions {
        right_hand_part_index: Some(0),
        left_hand_part_indices: vec![1, 2],
        loss_policy: policy,
        octave_fit: false,
    }
}

#[test]
fn reduction_rejects_invalid_selections_and_misaligned_parts_without_mutation() {
    let score = reduction_fixture();
    let original = serde_json::to_value(&score).unwrap();
    let mut options = reduction_options(AccordionLossPolicy::RequireAll);
    for (right, left) in [(99, vec![1]), (0, vec![0]), (0, vec![1, 1]), (0, vec![99])] {
        options.right_hand_part_index = Some(right);
        options.left_hand_part_indices = left;
        let result = arrange_for_accordion_with_options(&score, options.clone());
        assert!(result.score.is_none());
        assert_eq!(result.diagnostics[0].code, "invalid-selection");
        assert!(result.source_map.is_empty());
        assert_eq!(serde_json::to_value(&score).unwrap(), original);
    }
    options = reduction_options(AccordionLossPolicy::RequireAll);
    let mut missing_right = score.clone();
    missing_right.parts[0].staves.clear();
    assert_eq!(
        arrange_for_accordion_with_options(&missing_right, options.clone()).diagnostics[0].code,
        "unsupported-source"
    );
    let mut missing_left = score.clone();
    missing_left.parts[1].staves.clear();
    assert_eq!(
        arrange_for_accordion_with_options(&missing_left, options.clone()).diagnostics[0].code,
        "unsupported-source"
    );
    let mut misaligned = score.clone();
    misaligned.parts[1].staves[0].measures.pop();
    assert_eq!(
        arrange_for_accordion_with_options(&misaligned, options).diagnostics[0].code,
        "misaligned-bars"
    );
}

#[test]
fn explicit_reduction_preserves_three_parts_and_source_timing() {
    let score = reduction_fixture();
    let before = serde_json::to_value(&score).unwrap();
    let result = arrange_for_accordion_with_options(
        &score,
        reduction_options(AccordionLossPolicy::RequireAll),
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let reduced = result.score.unwrap();
    assert_eq!(reduced.parts[0].staves.len(), 2);
    assert_eq!(
        reduced.parts[0].staves[1].measures[0].actual_length,
        score.parts[1].staves[0].measures[0].actual_length
    );
    assert_eq!(
        reduced.parts[0].staves[1].measures[1].barline_right,
        Barline::RepeatEnd
    );
    assert_eq!(result.source_map.len(), 6);
    assert!(
        result
            .source_map
            .iter()
            .all(|mapping| mapping.target.is_some())
    );
    for mapping in &result.source_map {
        let source_note = &score.parts[mapping.source.part].staves[mapping.source.staff].measures
            [mapping.source.measure]
            .voices[mapping.source.voice][mapping.source.note];
        let target = mapping.target.as_ref().unwrap();
        let copied = &reduced.parts[target.part].staves[target.staff].measures[target.measure]
            .voices[target.voice][target.note];
        assert_eq!(copied.id, source_note.id);
        assert_eq!(copied.beats(), source_note.beats());
        assert_eq!(copied.pitches, source_note.pitches);
    }
    let original_melody = crate::to_playback_events(&score, &Default::default())
        .into_iter()
        .filter(|event| event.source.as_ref().is_some_and(|addr| addr.part == 0))
        .map(|event| (event.pitch_midi, event.time_beats))
        .collect::<Vec<_>>();
    let reduced_melody = crate::to_playback_events(&reduced, &Default::default())
        .into_iter()
        .filter(|event| event.source.as_ref().is_some_and(|addr| addr.staff == 0))
        .map(|event| (event.pitch_midi, event.time_beats))
        .collect::<Vec<_>>();
    assert_eq!(original_melody, reduced_melody);
    assert_eq!(serde_json::to_value(&score).unwrap(), before);
}

#[test]
fn lossless_reduction_rejects_voice_overflow_and_permitted_reduction_reports_each_note() {
    let mut score = reduction_fixture();
    for offset in 0..3 {
        let mut extra = score.parts[1].clone();
        extra.name = format!("extra {offset}");
        extra.staves[0].measures[0].voices[0][0].pitches[0] = Pitch::new(Step::D, 3 + offset);
        score.parts.push(extra);
    }
    let mut options = reduction_options(AccordionLossPolicy::RequireAll);
    options.left_hand_part_indices = vec![1, 2, 3, 4, 5];
    let rejected = arrange_for_accordion_with_options(&score, options.clone());
    assert!(rejected.score.is_none());
    assert_eq!(rejected.diagnostics.len(), 2);
    assert!(rejected.diagnostics.iter().all(|diagnostic| {
        diagnostic.code == "voice-capacity"
            && diagnostic
                .source
                .as_ref()
                .is_some_and(|source| source.part == 5)
    }));
    options.loss_policy = AccordionLossPolicy::PermitReduction;
    let reduced = arrange_for_accordion_with_options(&score, options);
    assert!(reduced.score.is_some());
    assert_eq!(
        reduced
            .source_map
            .iter()
            .filter(|mapping| mapping.target.is_none())
            .count(),
        2
    );
    assert!(
        reduced
            .source_map
            .iter()
            .filter(|mapping| mapping.target.is_none())
            .all(|mapping| mapping.source.part == 5)
    );
}

#[test]
fn reduction_reports_unselected_notes_and_optional_octave_shift() {
    let mut score = reduction_fixture();
    let mut options = reduction_options(AccordionLossPolicy::RequireAll);
    options.left_hand_part_indices = vec![1];
    let rejected = arrange_for_accordion_with_options(&score, options.clone());
    assert!(rejected.score.is_none());
    assert_eq!(rejected.diagnostics.len(), 2);
    assert!(rejected.diagnostics.iter().all(|diagnostic| {
        diagnostic.code == "unselected-source"
            && diagnostic
                .source
                .as_ref()
                .is_some_and(|source| source.part == 2)
    }));

    options.loss_policy = AccordionLossPolicy::PermitReduction;
    let reduced = arrange_for_accordion_with_options(&score, options.clone());
    assert!(reduced.score.is_some());
    assert_eq!(
        reduced
            .source_map
            .iter()
            .filter(|mapping| mapping.target.is_none())
            .count(),
        2
    );

    for part in &mut score.parts {
        for measure in &mut part.staves[0].measures {
            for note in &mut measure.voices[0] {
                if !note.is_rest {
                    note.pitches[0] = Pitch::new(Step::C, 7);
                }
            }
        }
    }
    options.left_hand_part_indices = vec![1, 2];
    options.loss_policy = AccordionLossPolicy::RequireAll;
    options.octave_fit = true;
    let fitted = arrange_for_accordion_with_options(&score, options);
    assert!(fitted.score.is_some());
    assert_ne!(fitted.transposition_semitones, 0);
    assert!(
        fitted
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "octave-shift")
    );
}

#[test]
fn reduction_reports_measure_annotations_that_cannot_merge() {
    let mut score = reduction_fixture();
    score.parts[2].staves[0].measures[1].tempo_text = Some("rubato".to_string());
    let options = reduction_options(AccordionLossPolicy::RequireAll);
    let rejected = arrange_for_accordion_with_options(&score, options.clone());
    assert!(rejected.score.is_none());
    assert!(
        rejected
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "unsupported-notation"
                && diagnostic.source_location.as_deref()
                    == Some("/score/part/3/staff/1/measure/2"))
    );
    let mut permitted = options;
    permitted.loss_policy = AccordionLossPolicy::PermitReduction;
    let result = arrange_for_accordion_with_options(&score, permitted);
    assert!(result.score.is_some());
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "unsupported-notation")
    );
}

#[test]
fn analyze_ranks_by_mean_pitch_descending() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].name = "Low".to_string();
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 3, Duration::Whole)];

    let mut high = score.parts[0].clone();
    high.name = "High".to_string();
    high.staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    score.parts.push(high);

    let analysis = analyze_for_accordion(&score);
    assert_eq!(analysis.candidates.len(), 2);
    assert_eq!(analysis.candidates[0].name, "High");
    assert_eq!(analysis.candidates[1].name, "Low");
}

#[test]
fn analyze_excludes_percussion_channel() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].midi_channel = 9;
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 4, Duration::Whole)];
    assert!(analyze_for_accordion(&score).candidates.is_empty());
}

#[test]
fn analyze_excludes_silent_part() {
    // Score::new's default measures are rest-filled, not truly empty — mean_pitch
    // must filter is_rest notes out, not just check for an empty voice.
    let score = Score::new("T", 120, 4, 4, 0, 1);
    assert!(analyze_for_accordion(&score).candidates.is_empty());
}

#[test]
fn arrange_no_candidates_errors() {
    let score = Score::new("T", 120, 4, 4, 0, 1);
    assert!(arrange_for_accordion(&score, None).is_err());
}

#[test]
fn arrange_rejects_out_of_range_part_index() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 4, Duration::Whole)];
    let result = arrange_for_accordion(&score, Some(99));
    assert!(matches!(result, Err(Error::PartNotFound(99))));
}

#[test]
fn arrange_single_part_splits_chord_and_sets_accordion_program() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut chord = note(Step::C, 5, Duration::Whole);
    chord.pitches.push(Pitch::new(Step::C, 3));
    score.parts[0].staves[0].measures[0].voices[0] = vec![chord];

    let result = arrange_for_accordion(&score, None).unwrap();
    assert_eq!(result.score.parts.len(), 1);
    assert_eq!(result.score.parts[0].midi_program, ACCORDION_PROGRAM);
    assert_eq!(result.score.parts[0].staves.len(), 2);
    assert_eq!(result.score.parts[0].staves[0].clef, Clef::Treble);
    assert_eq!(result.score.parts[0].staves[1].clef, Clef::Bass);
}

#[test]
fn arrange_two_parts_puts_higher_mean_pitch_on_treble() {
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 3, Duration::Whole)];
    score.parts[0].staves[0].measures[1].voices[0] = vec![note(Step::C, 3, Duration::Whole)];

    let mut melody = score.parts[0].clone();
    melody.name = "Melody".to_string();
    melody.staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    melody.staves[0].measures[1].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    score.parts.push(melody);

    let result = arrange_for_accordion(&score, None).unwrap();
    assert_eq!(result.score.parts[0].midi_program, ACCORDION_PROGRAM);
    let treble_note = &result.score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(!treble_note.is_rest);
    assert_eq!(treble_note.pitches[0].octave, 5);
}

#[test]
fn arrange_right_hand_override_picks_requested_part() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].name = "Low".to_string();
    score.parts[0].staves[0].measures[0].voices[0] = vec![note(Step::C, 3, Duration::Whole)];

    let mut high = score.parts[0].clone();
    high.name = "High".to_string();
    high.staves[0].measures[0].voices[0] = vec![note(Step::C, 5, Duration::Whole)];
    score.parts.push(high);

    // Force the LOWER part (index 0) onto the treble staff, against the default ranking.
    let result = arrange_for_accordion(&score, Some(0)).unwrap();
    let treble_note = &result.score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(!treble_note.is_rest);
    assert_eq!(treble_note.pitches[0].octave, 3);
}

#[test]
fn arranged_measures_pass_beat_count_validation() {
    // Deliberately mismatched rhythmic density (2 halves vs 4 quarters vs a
    // whole note) across the two source parts — exercises the onset
    // bucketing + gap-fill path most likely to leave a measure underfull.
    let mut score = Score::new("T", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        note(Step::C, 3, Duration::Half),
        note(Step::E, 3, Duration::Half),
    ];
    score.parts[0].staves[0].measures[1].voices[0] = vec![note(Step::G, 3, Duration::Whole)];

    let mut melody = score.parts[0].clone();
    melody.staves[0].measures[0].voices[0] = vec![
        note(Step::C, 5, Duration::Quarter),
        note(Step::D, 5, Duration::Quarter),
        note(Step::E, 5, Duration::Quarter),
        note(Step::F, 5, Duration::Quarter),
    ];
    melody.staves[0].measures[1].voices[0] = vec![note(Step::G, 5, Duration::Whole)];
    score.parts.push(melody);

    let result = arrange_for_accordion(&score, None).unwrap();
    let report = validate(&result.score);
    assert!(
        report.errors.is_empty(),
        "expected no beat-count errors, got {:?}",
        report.errors
    );
}

/// Each request the guided arranger cannot honor yields no score and one named code.
#[test]
fn guided_requests_it_cannot_honor_are_refused_with_a_code() {
    type Edit = fn(&mut Score, &mut GuidedAccordionOptions);
    let cases: [(&str, Edit); 11] = [
        ("unsupported-source", |score, _| {
            let part = score.parts[0].clone();
            score.parts.push(part);
        }),
        ("unsupported-source", |score, _| {
            score.parts[0].staves[0].measures.clear()
        }),
        ("chord-position", |_, options| {
            options.chords[1].measure_index = 0;
            options.chords[1].offset_beats = 0.0;
        }),
        ("unsupported-source", |score, _| {
            score.parts[0].staves[0].measures[1].voices[1] =
                vec![note(Step::E, 5, Duration::Whole)];
        }),
        ("unsupported-source", |score, _| {
            score.parts[0].staves[0].measures[1].voices[0][0]
                .pitches
                .push(Pitch::new(Step::G, 5));
        }),
        ("missing-chords", |_, options| options.chords.clear()),
        ("chord-position", |_, options| {
            options.chords[1].measure_index = 9
        }),
        ("chord-position", |_, options| {
            options.chords[1].offset_beats = 4.0
        }),
        ("chord-position", |_, options| {
            options.chords[1].offset_beats = 0.001
        }),
        ("unsupported-chord", |_, options| {
            options.chords[1].chord.root = "H".into();
        }),
        ("invalid-source", |score, _| {
            score.parts[0].staves[0].measures[1].voices[0][0].pitches[0].microtone_cents = 500;
        }),
    ];
    for (code, edit) in cases {
        let mut score = guided_fixture();
        let mut options = guided_options(AccordionPattern::HeldBassChord);
        edit(&mut score, &mut options);
        let result = arrange_with_explicit_chords(&score, options);
        assert!(result.score.is_none(), "{code}");
        assert_eq!(
            result
                .diagnostics
                .iter()
                .map(|d| d.code.as_str())
                .collect::<Vec<_>>(),
            [code],
            "{:?}",
            result.diagnostics
        );
    }
}

/// Per-measure plans must name exactly one entry per written measure; a plan of the
/// wrong length is refused before any measure is generated.
#[test]
fn measure_plans_of_the_wrong_length_are_refused() {
    let score = guided_fixture();
    let one = [Some(AccordionPattern::HeldBassChord)];
    let scheduled = arrange_with_pattern_schedule(
        &score,
        guided_options(AccordionPattern::HeldBassChord),
        Some(&one),
    );
    assert!(scheduled.score.is_none());
    assert_eq!(scheduled.diagnostics[0].code, "invalid-pattern-schedule");

    let sequence = arrange_with_explicit_chords_sequence(
        &score,
        guided_options(AccordionPattern::HeldBassChord),
        Some(&[AccordionPattern::HeldBassChord]),
    );
    assert!(sequence.score.is_none());
    assert_eq!(sequence.diagnostics[0].code, "invalid-plan");

    let layers = [AccordionMeasureLayers {
        accompaniment: Some(AccordionPattern::HeldBassChord),
        melodic_voice: AccordionMelodicVoice::Unchanged,
    }];
    let layered = arrange_with_layer_sequence(
        &score,
        layered_options(AccordionPattern::HeldBassChord),
        Some(&layers),
    );
    assert!(layered.score.is_none());
    assert_eq!(layered.diagnostics[0].code, "invalid-plan");

    // The same plans sized to the score are accepted.
    let two = [Some(AccordionPattern::HeldBassChord); 2];
    assert!(
        arrange_with_pattern_schedule(
            &score,
            guided_options(AccordionPattern::HeldBassChord),
            Some(&two),
        )
        .score
        .is_some()
    );
    assert!(
        arrange_with_layer_sequence(
            &score,
            layered_options(AccordionPattern::HeldBassChord),
            Some(&[layers[0]; 2]),
        )
        .score
        .is_some()
    );
}

#[test]
fn drone_requests_it_cannot_honor_are_refused_with_a_code() {
    let options = |pitch_midi, bass_mode| AccordionDroneOptions {
        pitch_midi,
        bass_mode,
        layers: None,
    };
    let mut two_parts = guided_fixture();
    two_parts.parts.push(two_parts.parts[0].clone());
    let mut chordal = guided_fixture();
    chordal.parts[0].staves[0].measures[1].voices[0][0]
        .pitches
        .push(Pitch::new(Step::G, 5));
    let mut high = guided_fixture();
    high.parts[0].staves[0].measures[1].voices[0][0].pitches[0] = Pitch::new(Step::C, 8);
    let mut invalid = guided_fixture();
    invalid.parts[0].staves[0].measures[1].voices[0][0].pitches[0].microtone_cents = 500;
    let mut empty = guided_fixture();
    empty.parts[0].staves[0].measures.clear();
    let mut accompanied = options(40, AccordionBassMode::FreeBass);
    accompanied.layers = Some(layered_options(AccordionPattern::HeldBassChord));
    let mut other_bass = options(40, AccordionBassMode::StandardBass);
    other_bass.layers = Some(LayeredAccordionOptions {
        accompaniment: None,
        ..layered_options(AccordionPattern::HeldBassChord)
    });
    for (score, request, code) in [
        (
            empty,
            options(40, AccordionBassMode::StandardBass),
            "unsupported-source",
        ),
        (guided_fixture(), accompanied, "invalid-layers"),
        (guided_fixture(), other_bass, "invalid-layers"),
        (
            guided_fixture(),
            options(60, AccordionBassMode::StandardBass),
            "out-of-range",
        ),
        (
            two_parts,
            options(40, AccordionBassMode::StandardBass),
            "unsupported-source",
        ),
        (
            chordal,
            options(40, AccordionBassMode::StandardBass),
            "unsupported-source",
        ),
        (
            high,
            options(40, AccordionBassMode::StandardBass),
            "out-of-range",
        ),
        (
            invalid,
            options(40, AccordionBassMode::StandardBass),
            "invalid-source",
        ),
    ] {
        let result = arrange_with_drone(&score, request);
        assert!(result.score.is_none(), "{code}");
        assert_eq!(result.diagnostics[0].code, code, "{:?}", result.diagnostics);
    }
    assert!(
        arrange_with_drone(
            &guided_fixture(),
            options(40, AccordionBassMode::StandardBass)
        )
        .score
        .is_some()
    );
}

#[test]
fn diminished_seventh_chords_can_be_realized() {
    let symbol: ChordSymbol = serde_json::from_value(serde_json::json!({
        "root": "C", "kind": "diminished-seventh", "bass": null, "degrees": [],
    }))
    .unwrap();
    assert!(preset_chord_supported(
        &symbol,
        AccordionBassMode::StandardBass
    ));
    assert!(preset_chord_supported(&symbol, AccordionBassMode::FreeBass));
}
