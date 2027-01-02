#![cfg(feature = "unstable-arrangement")]
use acorde_core::model::arrange::{AccordionBassMode, PositionedAccordionChord};
use acorde_core::model::arrange_presets::AccordionPresetSelection;
use acorde_core::model::standard_bass_button_layout::{
    StandardBassButtonRow, located_standard_bass_candidates,
};
use acorde_core::model::standard_bass_patterns::{
    ProfiledAccompanimentOptions, ProfiledAccompanimentResult, arrange_profiled_accompaniment,
    profiled_accompaniment_capabilities,
};
use acorde_core::model::standard_bass_preset::ProfiledBassPulseActionKind;
use acorde_core::*;

fn chord(root: &str, kind: &str) -> ChordSymbol {
    serde_json::from_str(&format!(r#"{{"root":"{root}","kind":"{kind}"}}"#)).unwrap()
}

fn melody(bars: u32) -> Score {
    let mut score = Score::new("melody", 120, 4, 4, 0, bars);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::E, 5), Duration::Whole)];
    }
    score
}

fn arranged(pattern: &str, kind: &str, size: u16) -> ProfiledAccompanimentResult {
    let instrument = stradella_profile(size).unwrap();
    let options = ProfiledAccompanimentOptions {
        pattern: pattern.into(),
        selection: AccordionPresetSelection {
            chords: vec![PositionedAccordionChord {
                measure_index: 0,
                offset_beats: 0.0,
                chord: chord("C", kind),
            }],
            alternative_chords: None,
            inversion: None,
            bass_mode: AccordionBassMode::StandardBass,
        },
        profile: instrument.profile,
        allow_chord_omissions: true,
        allow_chord_additions: false,
        transition_policy: None,
    };
    let result = arrange_profiled_accompaniment(&melody(2), &options);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    result
}

#[test]
fn every_built_in_size_has_that_many_buttons() {
    for size in STRADELLA_SIZES {
        let instrument = stradella_profile(size).unwrap();
        assert_eq!(instrument.locations.len(), usize::from(size));
        // The layout passes the existing button validation.
        located_standard_bass_candidates(&instrument, &chord("C", "major"), false, false, None)
            .unwrap();
    }
    assert!(stradella_profile(100).is_err());
}

#[test]
fn layouts_name_the_line_of_fifths_and_counter_basses() {
    assert_eq!(stradella_column_name(-9), "Bbb");
    assert_eq!(stradella_column_name(10), "A#");
    let full = stradella_profile(120).unwrap();
    let counter = full
        .profile
        .bass_buttons
        .iter()
        .find(|b| b.id == "counter:C")
        .unwrap();
    assert_eq!(counter.midi % 12, 4);
    let seventh = full
        .profile
        .chord_buttons
        .iter()
        .find(|b| b.id == "seventh:C")
        .unwrap();
    assert_eq!(seventh.midi, vec![48, 52, 58]);
    assert!(build_stradella_profile(0, 0, &[StandardBassButtonRow::Fundamental]).is_err());
    assert!(build_stradella_profile(0, 4, &[StandardBassButtonRow::Major]).is_err());
}

fn fingers(pattern: &str, kind: &str) -> Vec<u8> {
    let result = arranged(pattern, kind, 120);
    propose_stradella_fingering(
        &result.actions,
        &stradella_profile(120).unwrap(),
        StradellaFingeringSystem::FourThree,
    )
    .unwrap()
}

#[test]
fn documented_fingering_figures_are_reproduced() {
    assert_eq!(&fingers("bass-pulse", "major")[..2], [4, 3]);
    assert_eq!(&fingers("alternating-bass", "major")[..4], [4, 3, 2, 3]);
    assert_eq!(&fingers("alternating-bass", "minor")[..4], [4, 2, 3, 2]);
}

#[test]
fn notation_and_fingering_leave_sound_unchanged() {
    let result = arranged("alternating-bass", "major", 120);
    let instrument = stradella_profile(120).unwrap();
    let before = result.score.clone().unwrap();
    let mut score = before.clone();
    let fingering = propose_stradella_fingering(
        &result.actions,
        &instrument,
        StradellaFingeringSystem::ThreeTwo,
    )
    .unwrap();
    annotate_stradella_notation(&mut score, &result.actions, &instrument).unwrap();
    apply_stradella_fingering(&mut score, &result.actions, &fingering).unwrap();
    let signs: Vec<_> = score.parts[0].staves[1]
        .measures
        .iter()
        .flat_map(|m| &m.voices[0])
        .filter_map(|n| n.technique_text.clone())
        .collect();
    assert_eq!(signs, ["M"]);
    let sounds = |s: &Score| {
        to_playback_events(s, &PlaybackOptions::default())
            .into_iter()
            .map(|e| {
                (
                    e.time_secs.to_bits(),
                    e.pitch_midi,
                    e.duration_secs.to_bits(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(sounds(&before), sounds(&score));
    assert!(apply_stradella_fingering(&mut score, &result.actions, &fingering).is_err());
}

#[test]
fn counter_bass_notes_get_a_tenuto() {
    let instrument = stradella_profile(120).unwrap();
    let mut result = arranged("bass-pulse", "major", 120);
    result.actions[0].button_id = "counter:Ab".into();
    let mut score = result.score.unwrap();
    annotate_stradella_notation(&mut score, &result.actions, &instrument).unwrap();
    let note = &score.parts[0].staves[1].measures[0].voices[0][0];
    assert!(note.articulations.contains(&Articulation::Tenuto));
}

#[test]
fn registers_round_trip_and_sound_their_reeds() {
    use AccordionRegisterName as Name;
    for name in [
        Name::Piccolo,
        Name::Clarinet,
        Name::Musette,
        Name::Bandoneon,
        Name::Master,
    ] {
        assert_eq!(
            accordion_register_name(&accordion_register(name, 0.0)),
            Some(name)
        );
    }
    let mut score = melody(2);
    score.parts[0].staves[0].measures[1]
        .accordion_registrations
        .push(accordion_register(Name::Bandoneon, 0.0));
    let events = to_playback_events(&score, &PlaybackOptions::default());
    let pitches: Vec<_> = apply_accordion_registers(&score, &events)
        .iter()
        .map(|e| e.pitch_midi)
        .collect();
    assert_eq!(pitches, [76, 76, 64]);
    score.parts[0].staves[0].measures[0]
        .accordion_registrations
        .push(accordion_register(Name::Piccolo, 0.0));
    let pitches: Vec<_> = apply_accordion_registers(&score, &events)
        .iter()
        .map(|e| e.pitch_midi)
        .collect();
    assert_eq!(pitches, [88, 76, 64]);
}

#[test]
fn bellows_reverse_within_the_limit_and_prefer_rests() {
    // Whole notes at 120 bpm last 2 s, so an 8 s stroke holds four bars.
    let score = melody(10);
    let proposal = propose_bellows_marks(&score, 0, &BellowsProposalOptions::default()).unwrap();
    let measures: Vec<_> = proposal.marks.iter().map(|m| m.measure_index).collect();
    assert_eq!(measures, [0, 4, 8]);
    assert!(proposal.overlong_measures.is_empty());

    let mut phrased = melody(8);
    phrased.parts[0].staves[0].measures[2].voices[0] = vec![
        Note::new(Pitch::new(Step::E, 5), Duration::Half),
        Note::rest(Duration::Quarter),
        Note::new(Pitch::new(Step::E, 5), Duration::Quarter),
    ];
    let proposal = propose_bellows_marks(&phrased, 0, &BellowsProposalOptions::default()).unwrap();
    assert_eq!(proposal.marks[1].measure_index, 2);
    assert_eq!(proposal.marks[1].mark.position_beats, 3.0);

    let mut applied = phrased.clone();
    apply_bellows_proposal(&mut applied, 0, &proposal).unwrap();
    assert!(apply_bellows_proposal(&mut applied, 0, &proposal).is_err());
}

#[test]
fn a_held_note_longer_than_a_stroke_is_reported() {
    let mut score = melody(3);
    for (index, measure) in score.parts[0].staves[0].measures.iter_mut().enumerate() {
        measure.voices[0][0].tie_start = index < 2;
        measure.voices[0][0].tie_end = index > 0;
    }
    let options = BellowsProposalOptions {
        max_seconds_per_stroke: 3.0,
        ..Default::default()
    };
    let proposal = propose_bellows_marks(&score, 0, &options).unwrap();
    assert_eq!(proposal.marks.len(), 1);
    assert_eq!(proposal.overlong_measures, [0]);
}

#[test]
fn one_call_edition_marks_both_hands() {
    let options = AccordionEditionOptions {
        pattern: "alternating-bass".into(),
        selection: AccordionPresetSelection {
            chords: vec![PositionedAccordionChord {
                measure_index: 0,
                offset_beats: 0.0,
                chord: chord("C", "major"),
            }],
            alternative_chords: None,
            inversion: None,
            bass_mode: AccordionBassMode::StandardBass,
        },
        bass_buttons: 72,
        allow_chord_omissions: false,
        allow_chord_additions: false,
        fingering: Default::default(),
        register: Some(AccordionRegisterName::Master),
        bellows: Default::default(),
        right_hand_chords: false,
        right_hand_fingering: false,
        right_hand_keyboard: Default::default(),
        melody: None,
        right_hand_range: None,
        right_hand_harmony: None,
    };
    let source = melody(8);
    let result = arrange_accordion_edition(&source, &options);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let score = result.score.unwrap();
    assert_eq!(result.fingering.len(), result.actions.len());
    let treble = &score.parts[0].staves[0].measures;
    assert_eq!(
        accordion_register_name(&treble[0].accordion_registrations[0]),
        Some(AccordionRegisterName::Master)
    );
    assert!(!treble[0].bellows_marks.is_empty());
    let left = &score.parts[0].staves[1].measures[0].voices[0];
    assert_eq!(left[0].fingering, Some(4));
    assert_eq!(left[1].technique_text.as_deref(), Some("M"));

    let mut bad = options.clone();
    bad.bass_buttons = 100;
    let failed = arrange_accordion_edition(&source, &bad);
    assert!(failed.score.is_none());
    assert_eq!(failed.diagnostics[0].code, "unknown-instrument-size");
}

fn edition(root: &str, kind: &str, bass: Option<&str>) -> AccordionEditionResult {
    let mut symbol = chord(root, kind);
    symbol.bass = bass.map(Into::into);
    arrange_accordion_edition(
        &melody(2),
        &AccordionEditionOptions {
            pattern: "alternating-bass".into(),
            selection: AccordionPresetSelection {
                chords: vec![PositionedAccordionChord {
                    measure_index: 0,
                    offset_beats: 0.0,
                    chord: symbol,
                }],
                alternative_chords: None,
                inversion: None,
                bass_mode: AccordionBassMode::StandardBass,
            },
            bass_buttons: 120,
            allow_chord_omissions: false,
            allow_chord_additions: false,
            fingering: Default::default(),
            register: None,
            bellows: Default::default(),
            right_hand_chords: false,
            right_hand_fingering: false,
            right_hand_keyboard: Default::default(),
            melody: None,
            right_hand_range: None,
            right_hand_harmony: None,
        },
    )
}

/// Scientific names of the left hand in the first bar: bass, chord, other bass.
fn left_hand(result: &AccordionEditionResult) -> [String; 3] {
    let voice = &result.score.as_ref().unwrap().parts[0].staves[1].measures[0].voices[0];
    let names = |note: &Note| {
        note.pitches
            .iter()
            .map(Pitch::to_scientific_name)
            .collect::<Vec<_>>()
            .join(" ")
    };
    [names(&voice[0]), names(&voice[1]), names(&voice[2])]
}

#[test]
fn chords_are_voiced_and_spelled_as_players_read_them() {
    // A dominant seventh uses its own seventh button, without the fifth.
    let a7 = edition("A", "dominant", None);
    assert_eq!(a7.actions[1].button_id, "seventh:A");
    assert_eq!(a7.voicings[0].omitted_pitch_classes, [4]);
    assert_eq!(left_hand(&a7), ["A2", "C#3 G3 A3", "E2"]);
    // B flat, not A sharp.
    let gm = edition("G", "minor", None);
    assert!(gm.voicings.is_empty());
    assert_eq!(left_hand(&gm), ["G2", "D3 G3 Bb3", "D2"]);
    // The alternate bass is the chord's fifth, not the fifth above a slash bass.
    let slash = edition("D", "major", Some("F#"));
    assert_eq!(left_hand(&slash), ["F#2", "D3 F#3 A3", "A2"]);
    let dim = edition("B", "diminished", None);
    assert_eq!(left_hand(&dim)[2], "F2");
}

#[test]
fn richer_chords_are_combined_and_reported() {
    for (kind, chord_button) in [
        ("minor-seventh", "major:Eb"),
        ("major-seventh", "minor:E"),
        ("half-diminished", "minor:Eb"),
        ("diminished-seventh", "dim:C"),
        ("major-sixth", "minor:A"),
        ("minor-sixth", "dim:C"),
        ("minor-ninth", "major:Eb"),
        ("major-ninth", "minor:E"),
    ] {
        let result = edition("C", kind, None);
        // A ninth chord built from another root's button leaves the ninth out.
        if kind.ends_with("ninth") {
            assert_eq!(result.diagnostics[0].code, "chord-tones-omitted", "{kind}");
            continue;
        }
        assert!(
            result.diagnostics.is_empty(),
            "{kind}: {:?}",
            result.diagnostics
        );
        assert_eq!(result.actions[1].button_id, chord_button, "{kind}");
        assert_eq!(result.voicings.len(), 1, "{kind}");
    }
    assert!(edition("C", "augmented", None).score.is_none());
}

#[test]
fn chords_can_come_from_the_score_and_the_right_hand_can_be_filled() {
    let mut score = melody(2);
    score.parts[0].staves[0].measures[0].voices[0][0].chord_symbol = Some(chord("C", "major"));
    let options: AccordionEditionOptions = serde_json::from_value(serde_json::json!({
        "pattern": "bass-pulse",
        "bass_buttons": 120,
        "selection": {"chords": [], "bass_mode": "standard-bass"},
        "right_hand_chords": true,
        "right_hand_fingering": true
    }))
    .unwrap();
    let result = arrange_accordion_edition(&score, &options);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.chord_source, Some(AccordionChordSource::Written));
    let voice = &result.score.unwrap().parts[0].staves[0].measures[0].voices[0];
    assert!(voice.iter().all(|note| note.fingering.is_some()));

    let proposed = arrange_accordion_edition(&melody(2), &options);
    assert!(
        proposed.diagnostics.is_empty(),
        "{:?}",
        proposed.diagnostics
    );
    assert_eq!(proposed.chord_source, Some(AccordionChordSource::Proposed));
}

fn run(meter: (u8, u8), pattern: &str, kind: &str, offset: f64) -> ProfiledAccompanimentResult {
    let mut score = Score::new("meter", 100, meter.0, meter.1, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        let beats = f64::from(meter.0) * 4.0 / f64::from(meter.1);
        let count = (beats * 2.0) as usize;
        measure.voices[0] = vec![Note::new(Pitch::new(Step::E, 5), Duration::Eighth); count];
    }
    let mut chords = vec![PositionedAccordionChord {
        measure_index: 0,
        offset_beats: 0.0,
        chord: chord("C", "major"),
    }];
    chords.push(PositionedAccordionChord {
        measure_index: 1,
        offset_beats: offset,
        chord: chord("G", kind),
    });
    let instrument = stradella_profile(120).unwrap();
    arrange_profiled_accompaniment(
        &score,
        &ProfiledAccompanimentOptions {
            pattern: pattern.into(),
            selection: AccordionPresetSelection {
                chords,
                alternative_chords: None,
                inversion: None,
                bass_mode: AccordionBassMode::StandardBass,
            },
            profile: instrument.profile,
            allow_chord_omissions: true,
            allow_chord_additions: false,
            transition_policy: None,
        },
    )
}

#[test]
fn every_listed_meter_of_every_pattern_is_arranged() {
    for pattern in profiled_accompaniment_capabilities().patterns {
        for [numerator, denominator] in &pattern.meters {
            let result = run((*numerator, *denominator), &pattern.id, "major", 0.0);
            assert!(
                result.diagnostics.is_empty(),
                "{} {numerator}/{denominator}: {:?}",
                pattern.id,
                result.diagnostics
            );
        }
    }
}

#[test]
fn chords_may_change_off_the_beat() {
    let result = run((4, 4), "bass-pulse", "major", 1.5);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let voice = &result.score.unwrap().parts[0].staves[1].measures[1].voices[0];
    assert_eq!(voice.iter().map(Note::beats).sum::<f64>(), 4.0);
    // Bass of G as soon as the harmony changes.
    assert_eq!(voice[2].pitches[0].to_scientific_name(), "G2");
    assert_eq!(voice[2].chord_symbol.as_ref().unwrap().root, "G");
}

#[test]
fn chords_without_a_button_are_played_on_the_bass() {
    for (pattern, kind) in [
        ("bass-pulse", "suspended-fourth"),
        ("offbeat-chords", "augmented"),
    ] {
        let result = run((4, 4), pattern, kind, 0.0);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let bar: Vec<_> = result
            .actions
            .iter()
            .filter(|action| action.target.measure == 1)
            .collect();
        assert!(!bar.is_empty());
        assert!(
            bar.iter()
                .all(|a| a.kind == ProfiledBassPulseActionKind::Bass)
        );
    }
}

#[test]
fn a_small_instrument_is_told_which_keys_it_can_play() {
    let options: AccordionEditionOptions = serde_json::from_value(serde_json::json!({
        "pattern": "bass-pulse",
        "bass_buttons": 8,
        "selection": {
            "bass_mode": "standard-bass",
            "chords": [
                {"measure_index": 0, "offset_beats": 0, "chord": {"root": "E", "kind": "major"}}
            ]
        }
    }))
    .unwrap();
    let result = arrange_accordion_edition(&melody(1), &options);
    assert_eq!(result.diagnostics[0].code, "no-standard-bass-candidate");
    assert!(!result.transpositions.is_empty());
    let shift = result.transpositions[0];
    let mut shifted = options.clone();
    shifted.selection.chords[0].chord.root = Pitch::from_midi((64 + i16::from(shift)) as u8, true)
        .to_scientific_name()
        .trim_end_matches(char::is_numeric)
        .to_string();
    let played = arrange_accordion_edition(&transpose(&melody(1), shift), &shifted);
    assert!(played.diagnostics.is_empty(), "{:?}", played.diagnostics);
}

#[test]
fn presets_play_sevenths_and_diminished_chords_with_standard_bass_buttons() {
    let selection = AccordionPresetSelection {
        chords: vec![
            PositionedAccordionChord {
                measure_index: 0,
                offset_beats: 0.0,
                chord: chord("C", "minor-seventh"),
            },
            PositionedAccordionChord {
                measure_index: 1,
                offset_beats: 0.0,
                chord: chord("B", "diminished"),
            },
        ],
        alternative_chords: None,
        inversion: None,
        bass_mode: AccordionBassMode::StandardBass,
    };
    let result = acorde_core::model::arrange_presets::arrange_accordion_preset(
        &melody(2),
        selection,
        "alternating-bass",
    );
    let messages: Vec<_> = result
        .diagnostics
        .iter()
        .map(|d| (d.code.as_str(), d.message.as_str()))
        .collect();
    assert_eq!(
        messages,
        [
            (
                "standard-bass-voicing",
                "Cm7 is played with the D# major button"
            ),
            (
                "standard-bass-voicing",
                "Bdim is played with the B diminished button, which adds the diminished seventh"
            ),
        ]
    );
    let score = result.score.unwrap();
    let sounded: std::collections::BTreeSet<u8> = score.parts[0]
        .staves
        .iter()
        .skip(1)
        .flat_map(|staff| &staff.measures[1].voices[0])
        .flat_map(|note| &note.pitches)
        .map(|pitch| (pitch.to_midi() % 12) as u8)
        .collect();
    // B bass, F (the diminished fifth) and the diminished button B D G#.
    assert_eq!(sounded.into_iter().collect::<Vec<_>>(), [2, 5, 8, 11]);
}

fn unchorded(score: &Score) -> AccordionEditionResult {
    arrange_accordion_edition(
        score,
        &AccordionEditionOptions {
            pattern: "alternating-bass".into(),
            selection: AccordionPresetSelection {
                chords: vec![],
                alternative_chords: None,
                inversion: None,
                bass_mode: AccordionBassMode::StandardBass,
            },
            bass_buttons: 120,
            allow_chord_omissions: false,
            allow_chord_additions: false,
            fingering: Default::default(),
            register: None,
            bellows: Default::default(),
            right_hand_chords: false,
            right_hand_fingering: false,
            right_hand_keyboard: Default::default(),
            melody: None,
            right_hand_range: None,
            right_hand_harmony: None,
        },
    )
}

#[test]
fn written_chords_after_the_start_are_used_and_the_left_hand_waits() {
    let mut score = melody(3);
    score.parts[0].staves[0].measures[1].voices[0][0].chord_symbol = Some(chord("D", "minor"));
    let result = unchorded(&score);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.chord_source, Some(AccordionChordSource::Written));
    let left = &result.score.unwrap().parts[0].staves[1].measures;
    assert!(left[0].voices[0].iter().all(|note| note.is_rest));
    assert!(left[1].voices[0].iter().any(|note| !note.is_rest));
    assert!(result.actions.iter().all(|a| a.target.measure > 0));
}

#[test]
fn modal_and_double_stopped_melodies_get_proposed_chords() {
    let mut score = melody(4);
    score.settings.key_signature.fifths = 2;
    score.settings.key_signature.mode = "dorian".into();
    score.parts[0].staves[0].measures[0].voices[0][0]
        .pitches
        .push(Pitch::new(Step::B, 4));
    let result = unchorded(&score);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.chord_source, Some(AccordionChordSource::Proposed));
    // The melody keeps its double stop.
    let output = result.score.unwrap();
    assert_eq!(
        output.parts[0].staves[0].measures[0].voices[0][0]
            .pitches
            .len(),
        2
    );
}

#[test]
fn a_melody_no_chords_can_be_proposed_for_says_why() {
    let mut score = melody(2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::rest(Duration::Whole)];
    }
    let result = unchorded(&score);
    assert_eq!(result.diagnostics[0].code, "chords-unavailable");
    assert!(result.diagnostics[0].message.contains("silent-melody"));
}

#[test]
fn words_read_as_chords_are_not_played() {
    let mut score = melody(2);
    score.parts[0].staves[0].measures[0].voices[0][0].chord_symbol = Some(chord("D", ".C."));
    let result = unchorded(&score);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.chord_source, Some(AccordionChordSource::Proposed));
}

fn options_without_chords() -> AccordionEditionOptions {
    AccordionEditionOptions {
        pattern: "alternating-bass".into(),
        selection: AccordionPresetSelection {
            chords: vec![],
            alternative_chords: None,
            inversion: None,
            bass_mode: AccordionBassMode::StandardBass,
        },
        bass_buttons: 120,
        allow_chord_omissions: false,
        allow_chord_additions: false,
        fingering: Default::default(),
        register: None,
        bellows: Default::default(),
        right_hand_chords: false,
        right_hand_fingering: false,
        right_hand_keyboard: Default::default(),
        melody: None,
        right_hand_range: None,
        right_hand_harmony: None,
    }
}

/// A melody part (high E) over a second part holding a chord in the bass.
fn song() -> Score {
    let mut score = melody(2);
    let mut lower = melody(2);
    let staff = &mut lower.parts[0].staves[0];
    for (measure, root) in staff.measures.iter_mut().zip([Step::C, Step::A]) {
        let mut note = Note::new(Pitch::new(root, 2), Duration::Whole);
        note.pitches.push(Pitch::new(Step::C, 4));
        note.pitches.push(Pitch::new(Step::E, 4));
        measure.voices[0] = vec![note];
    }
    score.parts.push(lower.parts.remove(0));
    score
}

#[test]
fn a_score_with_several_parts_is_reduced_to_melody_and_sounding_chords() {
    let result = arrange_accordion_edition(&song(), &options_without_chords());
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.chord_source, Some(AccordionChordSource::Sounding));
    let output = result.score.unwrap();
    assert_eq!(output.parts.len(), 1);
    assert_eq!(output.parts[0].staves.len(), 2);
    let roots: Vec<_> = output.parts[0].staves[1]
        .measures
        .iter()
        .flat_map(|m| m.voices[0].iter().filter_map(|n| n.chord_symbol.as_ref()))
        .map(|c| (c.root.as_str(), c.kind.as_str()))
        .collect();
    assert_eq!(roots, [("C", "major"), ("A", "minor")]);

    let mut options = options_without_chords();
    options.melody = Some(AccordionMelodySource { part: 5, staff: 0 });
    let failed = arrange_accordion_edition(&song(), &options);
    assert_eq!(failed.diagnostics[0].code, "unknown-melody-staff");
}

#[test]
fn melody_outside_the_keyboard_moves_by_octaves_and_is_reported() {
    let mut options = options_without_chords();
    options.right_hand_range = Some(AccordionKeyRange {
        lowest: 53,
        highest: 72,
    });
    let result = arrange_accordion_edition(&melody(2), &options);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.octave_moves.len(), 2);
    assert_eq!(result.octave_moves[0].semitones, -12);
    let output = result.score.unwrap();
    let note = &output.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.pitches[0].to_midi(), 64);

    options.right_hand_range = Some(AccordionKeyRange {
        lowest: 60,
        highest: 64,
    });
    let failed = arrange_accordion_edition(&melody(2), &options);
    assert_eq!(failed.diagnostics[0].code, "invalid-right-hand-range");
}

/// Three one-staff parts, two bars: a tune that rests in the second bar, a middle line and
/// a bass that plays the third of the first chord.
fn trio() -> Score {
    let mut score = melody(2);
    let line = |pitches: [(Step, i8); 2]| {
        let mut part = melody(2).parts.remove(0);
        for (measure, (step, octave)) in part.staves[0].measures.iter_mut().zip(pitches) {
            measure.voices[0] = vec![Note::new(Pitch::new(step, octave), Duration::Whole)];
        }
        part
    };
    score.parts[0].staves[0].measures[1].voices[0] = vec![Note::rest(Duration::Whole)];
    score.parts.push(line([(Step::G, 4), (Step::A, 4)]));
    score.parts.push(line([(Step::C, 3), (Step::F, 3)]));
    score.parts.push(line([(Step::E, 2), (Step::C, 3)]));
    score
}

fn right_hand(score: &Score, measure: usize) -> Vec<i16> {
    score.parts[0].staves[0].measures[measure].voices[0][0]
        .pitches
        .iter()
        .map(Pitch::to_midi)
        .collect()
}

#[test]
fn a_solo_takes_over_the_melody_and_keeps_harmony_and_bass() {
    let result = arrange_accordion_edition(&trio(), &options_without_chords());
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(
        result.melody_handoffs,
        [AccordionMelodyHandoff {
            measure_index: 1,
            part: 1,
            staff: 0
        }]
    );
    let output = result.score.unwrap();
    // E5 with the G4 struck with it below; the C3 is more than an octave down.
    assert_eq!(right_hand(&output, 0), [67, 76]);
    assert_eq!(right_hand(&output, 1), [69]);
    let first = output.parts[0].staves[1].measures[0].voices[0]
        .iter()
        .find_map(|n| n.chord_symbol.as_ref())
        .unwrap();
    assert_eq!(
        (first.root.as_str(), first.bass.as_deref()),
        ("C", Some("E"))
    );

    let mut options = options_without_chords();
    options.right_hand_harmony = Some(0);
    let single = arrange_accordion_edition(&trio(), &options).score.unwrap();
    assert_eq!(right_hand(&single, 0), [76]);
}

/// Two parts in 4/4: the upper holds or rests while the lower moves in quarters.
fn duet(upper: Vec<Note>, lower: [(Step, i8); 4]) -> Score {
    let mut score = melody(1);
    score.parts[0].staves[0].measures[0].voices[0] = upper;
    let mut second = melody(1).parts.remove(0);
    second.staves[0].measures[0].voices[0] = lower
        .iter()
        .map(|(step, octave)| Note::new(Pitch::new(step.clone(), *octave), Duration::Quarter))
        .collect();
    score.parts.push(second);
    score
}

fn voice_midis(score: &Score, voice: usize) -> Vec<i16> {
    score.parts[0].staves[0].measures[0].voices[voice]
        .iter()
        .flat_map(|n| n.pitches.iter().map(Pitch::to_midi))
        .collect()
}

#[test]
fn a_line_moving_under_a_held_note_becomes_a_second_voice() {
    let held = vec![Note::new(Pitch::new(Step::E, 5), Duration::Whole)];
    let line = [(Step::G, 3), (Step::A, 3), (Step::B, 3), (Step::C, 4)];
    let result = arrange_accordion_edition(&duet(held, line), &options_without_chords());
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let output = result.score.unwrap();
    assert_eq!(voice_midis(&output, 0), [76]);
    // An octave up, within reach under the held E5.
    assert_eq!(voice_midis(&output, 1), [67, 69, 71, 72]);
}

#[test]
fn a_rest_inside_a_bar_is_filled_from_another_part() {
    let upper = vec![
        Note::new(Pitch::new(Step::E, 5), Duration::Half),
        Note::rest(Duration::Half),
    ];
    let line = [(Step::C, 4), (Step::C, 4), (Step::G, 4), (Step::A, 4)];
    let mut options = options_without_chords();
    options.right_hand_harmony = Some(0);
    let result = arrange_accordion_edition(&duet(upper, line), &options);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    // G4 and A4 move to the octave nearest the melody's E5.
    assert_eq!(voice_midis(&result.score.unwrap(), 0), [76, 79, 81]);
}

#[test]
fn the_bass_line_pattern_follows_the_lowest_part() {
    let held = vec![Note::new(Pitch::new(Step::E, 5), Duration::Whole)];
    let line = [(Step::C, 3), (Step::D, 3), (Step::E, 3), (Step::E, 3)];
    let mut options = options_without_chords();
    options.pattern = "bass-line".into();
    options.right_hand_harmony = Some(0);
    let result = arrange_accordion_edition(&duet(held, line), &options);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let basses: Vec<_> = result
        .actions
        .iter()
        .filter(|a| a.kind == ProfiledBassPulseActionKind::Bass)
        .map(|a| a.sounding_midi[0] % 12)
        .collect();
    // The repeated E is struck once.
    assert_eq!(basses, [0, 2, 4]);
}

#[test]
fn a_solo_needs_no_settings_and_grows_with_the_level() {
    let attacks = |level| {
        let options = AccordionSoloOptions {
            level,
            ..Default::default()
        };
        let result = arrange_accordion_solo(&trio(), &options);
        assert!(
            result.edition.diagnostics.is_empty(),
            "{:?}",
            result.edition.diagnostics
        );
        assert_eq!(result.transposed_semitones, 0);
        let score = result.edition.score.unwrap();
        let notes = right_hand(&score, 0).len();
        (result.pattern, notes)
    };
    let (easy_pattern, easy) = attacks(AccordionSoloLevel::Easy);
    let (standard_pattern, standard) = attacks(AccordionSoloLevel::Standard);
    let (full_pattern, full) = attacks(AccordionSoloLevel::Full);
    assert_eq!(
        [easy_pattern, standard_pattern, full_pattern],
        ["bass-pulse", "alternating-bass", "bass-line"]
    );
    assert!(
        easy < standard && standard <= full,
        "{easy} {standard} {full}"
    );
}

#[test]
fn a_solo_takes_the_sung_line_as_its_melody() {
    let mut score = trio();
    score.parts[1].staves[0].measures[0].voices[0][0].lyric =
        Some(serde_json::from_str(r#"{"text":"la","syllabic":"single"}"#).unwrap());
    let result = arrange_accordion_solo(&score, &AccordionSoloOptions::default());
    assert_eq!(result.melody, AccordionMelodySource { part: 1, staff: 0 });
    let options: AccordionSoloOptions = serde_json::from_str("{}").unwrap();
    assert_eq!(options.bass_buttons, 120);
    assert!(options.transpose_to_fit);
}

#[test]
fn a_solo_moves_to_a_key_the_small_instrument_has() {
    // B minor is past the last column of a 48-bass instrument.
    let mut score = Score::new("melody", 120, 4, 4, 2, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![
            Note::new(Pitch::new(Step::B, 4), Duration::Half),
            Note::new(Pitch::new(Step::D, 5), Duration::Half),
        ];
        measure.voices[0][0].chord_symbol = Some(chord("B", "minor"));
    }
    let mut options = AccordionSoloOptions {
        bass_buttons: 48,
        ..Default::default()
    };
    let result = arrange_accordion_solo(&score, &options);
    assert!(
        result.edition.score.is_some(),
        "{:?}",
        result.edition.diagnostics
    );
    assert_ne!(result.transposed_semitones, 0);
    options.transpose_to_fit = false;
    let kept = arrange_accordion_solo(&score, &options);
    assert_eq!(kept.transposed_semitones, 0);
    assert!(!kept.edition.substitutions.is_empty());
}

#[test]
fn a_solo_is_beamed_without_words_or_finger_numbers() {
    let mut score = Score::new("melody", 120, 4, 4, 0, 1);
    let mut notes: Vec<Note> = (0..8)
        .map(|_| Note::new(Pitch::new(Step::E, 5), Duration::Eighth))
        .collect();
    notes[0].lyric = Some(serde_json::from_str(r#"{"text":"la","syllabic":"single"}"#).unwrap());
    score.parts[0].staves[0].measures[0].voices[0] = notes;
    let mut options = AccordionSoloOptions::default();
    let written = |options: &AccordionSoloOptions| {
        let score = arrange_accordion_solo(&score, options)
            .edition
            .score
            .unwrap();
        score.parts[0]
            .staves
            .iter()
            .flat_map(|s| s.measures[0].voices[0].clone())
            .collect::<Vec<_>>()
    };
    let plain = written(&options);
    assert_eq!(plain[0].beam, BeamState::Begin);
    assert!(
        plain
            .iter()
            .all(|n| n.lyric.is_none() && n.fingering.is_none())
    );
    options.fingering = true;
    assert!(written(&options).iter().any(|n| n.fingering.is_some()));
}

#[test]
fn a_chord_no_key_can_give_is_played_as_a_near_one() {
    // C and F# lie six columns apart: more than 8 bass buttons hold in any key.
    let mut score = Score::new("melody", 120, 4, 4, 0, 2);
    for (measure, root) in score.parts[0].staves[0]
        .measures
        .iter_mut()
        .zip(["C", "F#"])
    {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::E, 5), Duration::Whole)];
        measure.voices[0][0].chord_symbol = Some(chord(root, "major"));
    }
    let options = AccordionSoloOptions {
        bass_buttons: 8,
        ..Default::default()
    };
    let result = arrange_accordion_solo(&score, &options);
    assert!(
        result.edition.score.is_some(),
        "{:?}",
        result.edition.diagnostics
    );
    assert_eq!(result.transposed_semitones, 0);
    let [substitution] = result.edition.substitutions.as_slice() else {
        panic!("{:?}", result.edition.substitutions);
    };
    assert_eq!(substitution.measure_index, 1);
    assert_ne!(substitution.written, substitution.played);
}

#[test]
fn slurs_without_their_end_do_not_stop_the_bellows_reversing() {
    // A slur that a rest interrupts, and one that ends on a grace note.
    let mut score = melody(10);
    let measures = &mut score.parts[0].staves[0].measures;
    measures[0].voices[0][0].slur_start = true;
    measures[1].voices[0] = vec![Note::rest(Duration::Whole)];
    measures[5].voices[0][0].slur_start = true;
    let mut end = Note::new(Pitch::new(Step::E, 5), Duration::Eighth);
    end.is_grace = true;
    end.slur_end = true;
    measures[5].voices[0].push(end);
    let proposal = propose_bellows_marks(&score, 0, &BellowsProposalOptions::default()).unwrap();
    assert!(proposal.overlong_measures.is_empty());
    assert!(proposal.marks.len() > 2);
}
