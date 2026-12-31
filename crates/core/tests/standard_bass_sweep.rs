//! Sweeps the profiled standard-bass arrangers over meters, chord kinds, layouts and awkward
//! sources. Every request must end in a score or a diagnostic that says why not.
#![cfg(feature = "unstable-arrangement")]

use acorde_core::model::arrange::{AccordionBassMode, PositionedAccordionChord};
use acorde_core::model::arrange_presets::AccordionPresetSelection;
use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
use acorde_core::model::standard_bass_button_layout::LocatedStandardBassProfile;
use acorde_core::model::standard_bass_button_search::{
    arrange_standard_bass_find_buttons, arrange_standard_bass_find_voicings,
    find_located_standard_bass_path,
};
use acorde_core::model::standard_bass_patterns::{
    ProfiledAccompanimentOptions, arrange_profiled_accompaniment,
    profiled_accompaniment_capabilities,
};
use acorde_core::model::standard_bass_transition::StandardBassTransitionPolicy;
use acorde_core::*;

const KINDS: &[&str] = &[
    "major",
    "minor",
    "dominant",
    "diminished",
    "augmented",
    "suspended-fourth",
    "suspended-second",
    "major-seventh",
    "minor-seventh",
    "half-diminished",
    "diminished-seventh",
    "major-sixth",
    "dominant-ninth",
    "power",
    "unheard-of",
];
const METERS: &[(u8, u8)] = &[
    (1, 4),
    (2, 4),
    (3, 4),
    (4, 4),
    (5, 4),
    (6, 4),
    (7, 4),
    (2, 2),
    (3, 2),
    (3, 8),
    (6, 8),
    (9, 8),
    (12, 8),
    (5, 8),
];

fn chord(root: &str, kind: &str, bass: Option<&str>) -> ChordSymbol {
    serde_json::from_value(serde_json::json!({"root": root, "kind": kind, "bass": bass})).unwrap()
}

fn melody(meter: (u8, u8), bars: u32) -> Score {
    let mut score = Score::new("sweep", 120, meter.0, meter.1, 0, bars);
    for measure in &mut score.parts[0].staves[0].measures {
        let unit = if meter.1 == 8 {
            Duration::Eighth
        } else if meter.1 == 2 {
            Duration::Half
        } else {
            Duration::Quarter
        };
        measure.voices[0] = (0..meter.0)
            .map(|_| Note::new(Pitch::new(Step::E, 5), unit.clone()))
            .collect();
    }
    score
}

fn profile(size: u16) -> LocatedStandardBassProfile {
    stradella_profile(size).unwrap()
}

fn placed(measure_index: usize, offset_beats: f64, chord: ChordSymbol) -> PositionedAccordionChord {
    PositionedAccordionChord {
        measure_index,
        offset_beats,
        chord,
    }
}

fn run(score: &Score, pattern: &str, chords: Vec<PositionedAccordionChord>, size: u16) -> bool {
    let options = ProfiledAccompanimentOptions {
        pattern: pattern.into(),
        selection: AccordionPresetSelection {
            chords,
            alternative_chords: None,
            inversion: None,
            bass_mode: AccordionBassMode::StandardBass,
        },
        profile: profile(size).profile,
        allow_chord_omissions: size < 120,
        allow_chord_additions: size > 60,
        transition_policy: Some(StandardBassTransitionPolicy {
            max_position_delta: 6,
            min_attack_interval_ms: 40,
        }),
    };
    let result = arrange_profiled_accompaniment(score, &options);
    assert!(
        result.score.is_some() || !result.diagnostics.is_empty(),
        "{pattern}: neither a score nor a reason"
    );
    result.score.is_some()
}

#[test]
fn every_pattern_meter_and_chord_kind_is_answered() {
    let mut arranged = 0;
    for pattern in profiled_accompaniment_capabilities().patterns {
        for &meter in METERS {
            let score = melody(meter, 2);
            for (i, kind) in KINDS.iter().enumerate() {
                let root = ["C", "F#", "Bb", "G"][i % 4];
                let bass = (i % 3 == 0).then_some("E");
                let chords = vec![
                    placed(0, 0.0, chord(root, kind, bass)),
                    placed(1, 0.0, chord("G", kind, None)),
                ];
                let size = [8, 48, 120][i % 3];
                arranged += usize::from(run(&score, &pattern.id, chords, size));
            }
        }
    }
    assert!(arranged > 100, "arranged: {arranged}");
}

#[test]
fn awkward_sources_are_answered_for_every_pattern() {
    let c = || chord("C", "major", None);
    for pattern in profiled_accompaniment_capabilities().patterns {
        let meter = if pattern.id.starts_with("waltz") {
            (3, 4)
        } else {
            (4, 4)
        };
        let base = melody(meter, 3);

        // A pickup bar, a chord that starts late, off-beat changes and no chords at all.
        let mut pickup = base.clone();
        pickup.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::G, 4), Duration::Quarter)];
        pickup.parts[0].staves[0].measures[0].actual_length =
            serde_json::from_value(serde_json::json!({"numerator": 1, "denominator": 4})).unwrap();
        run(&pickup, &pattern.id, vec![placed(1, 0.0, c())], 120);
        run(&base, &pattern.id, vec![placed(0, 1.0, c())], 120);
        run(&base, &pattern.id, vec![placed(1, 0.0, c())], 120);
        for offset in [0.125, 0.5, 1.5, 0.3] {
            let chords = vec![
                placed(0, 0.0, c()),
                placed(0, offset, chord("F", "minor", None)),
            ];
            run(&base, &pattern.id, chords, 120);
        }
        run(&base, &pattern.id, Vec::new(), 120);
        run(&base, &pattern.id, vec![placed(9, 0.0, c())], 120);
        run(&base, &pattern.id, vec![placed(0, 99.0, c())], 120);
        run(&base, &pattern.id, vec![placed(0, f64::NAN, c())], 120);
        run(
            &base,
            &pattern.id,
            vec![placed(0, 0.0, chord("H", "major", None))],
            120,
        );

        // Chorded melody with a second voice, a meter change and a multi-measure rest.
        let mut busy = base.clone();
        let staff = &mut busy.parts[0].staves[0];
        staff.measures[0].voices[0][0]
            .pitches
            .push(Pitch::new(Step::C, 5));
        staff.measures[0].voices[1] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
        staff.measures[1].time_sig = Some(TimeSignature {
            numerator: 2,
            denominator: 4,
        });
        staff.measures[1].voices[0].truncate(2);
        run(&busy, &pattern.id, vec![placed(0, 0.0, c())], 120);
        staff_multi_rest(&mut busy);
        run(&busy, &pattern.id, vec![placed(0, 0.0, c())], 120);

        let mut two_parts = base.clone();
        two_parts.parts.push(two_parts.parts[0].clone());
        run(&two_parts, &pattern.id, vec![placed(0, 1.0, c())], 120);
        let mut two_staves = base.clone();
        let staff = two_staves.parts[0].staves[0].clone();
        two_staves.parts[0].staves.push(staff);
        run(&two_staves, &pattern.id, vec![placed(0, 1.0, c())], 120);
    }
    run(
        &melody((4, 4), 1),
        "no-such-pattern",
        vec![placed(0, 0.0, c())],
        120,
    );
}

fn staff_multi_rest(score: &mut Score) {
    score.parts[0].staves[0].measures[2].multi_rest_count = Some(2);
}

#[test]
fn button_searches_answer_under_tight_movement_limits() {
    let mut score = melody((4, 4), 4);
    score.parts[0].staves[0].measures[0].barline_left = Barline::RepeatStart;
    score.parts[0].staves[0].measures[3].barline_right = Barline::RepeatEnd;
    let chords: Vec<_> = [
        ("C", "major"),
        ("F#", "minor"),
        ("Bb", "dominant"),
        ("E", "major"),
    ]
    .iter()
    .enumerate()
    .map(|(bar, (root, kind))| placed(bar, 0.0, chord(root, kind, None)))
    .collect();
    for size in [48, 72, 120] {
        let instrument = profile(size);
        let options = StandardBassArrangementOptions {
            harmony_source: Default::default(),
            melody_part: 0,
            melody_staff: 0,
            melody_voice: 0,
            allow_source_omissions: false,
            chords: chords.clone(),
            profile: instrument.profile.clone(),
            allow_chord_omissions: true,
            allow_chord_additions: true,
        };
        for max_position_delta in [0, 1, 3, 12] {
            let policy = StandardBassTransitionPolicy {
                max_position_delta,
                min_attack_interval_ms: 0,
            };
            let results = [
                arrange_standard_bass_find_buttons(&score, &options, &[], &policy),
                arrange_standard_bass_find_voicings(&score, &options, &[], &policy),
                find_located_standard_bass_path(&score, &options, &[], &instrument, &policy, false),
                find_located_standard_bass_path(&score, &options, &[], &instrument, &policy, true),
            ];
            for result in results {
                let arrangement = &result.arrangement.arrangement;
                assert!(
                    arrangement.score.is_some() || !arrangement.diagnostics.is_empty(),
                    "{size}/{max_position_delta}"
                );
            }
        }
    }
}

#[test]
fn unusable_pitch_selections_are_refused() {
    use acorde_core::model::standard_bass_pitch_selection::{
        MelodyPitchSelection, arrange_standard_bass_located_with_pitch_selection,
        arrange_standard_bass_with_pitch_selection,
    };
    let instrument = profile(120);
    let mut score = melody((4, 4), 2);
    score.parts[0].staves[0].measures[0].voices[0][0]
        .pitches
        .push(Pitch::new(Step::C, 5));
    score.parts[0].staves[0].measures[0].voices[0][1] = Note::rest(Duration::Quarter);
    let options = StandardBassArrangementOptions {
        harmony_source: Default::default(),
        melody_part: 0,
        melody_staff: 0,
        melody_voice: 0,
        allow_source_omissions: false,
        chords: vec![placed(0, 0.0, chord("C", "major", None))],
        profile: instrument.profile.clone(),
        allow_chord_omissions: true,
        allow_chord_additions: false,
    };
    let select = |part, staff, measure, voice, note, pitch_index| MelodyPitchSelection {
        source: NoteAddr {
            part,
            staff,
            measure,
            voice,
            note,
        },
        pitch_index,
    };
    let bad = [
        vec![select(1, 0, 0, 0, 0, 0)],
        vec![select(0, 1, 0, 0, 0, 0)],
        vec![select(0, 0, 0, 1, 0, 0)],
        vec![select(0, 0, 9, 0, 0, 0)],
        vec![select(0, 0, 0, 0, 9, 0)],
        vec![select(0, 0, 0, 0, 1, 0)],
        vec![select(0, 0, 0, 0, 2, 0)],
        vec![select(0, 0, 0, 0, 0, 7)],
        vec![select(0, 0, 0, 0, 0, 0), select(0, 0, 0, 0, 0, 0)],
    ];
    for selections in &bad {
        let result = arrange_standard_bass_with_pitch_selection(&score, &options, selections);
        assert!(result.arrangement.score.is_none(), "{selections:?}");
        assert!(!result.arrangement.diagnostics.is_empty());
    }
    for (part, staff, voice) in [(3, 0, 0), (0, 3, 0), (0, 0, 9)] {
        let mut missing = options.clone();
        (
            missing.melody_part,
            missing.melody_staff,
            missing.melody_voice,
        ) = (part, staff, voice);
        let result = arrange_standard_bass_with_pitch_selection(&score, &missing, &[]);
        assert!(result.arrangement.score.is_none());
    }
    // The chord melody note must be chosen explicitly, then both searches accept it.
    let chosen = [select(0, 0, 0, 0, 0, 1)];
    let plain = arrange_standard_bass_with_pitch_selection(&score, &options, &chosen);
    let located =
        arrange_standard_bass_located_with_pitch_selection(&score, &options, &chosen, &instrument);
    for result in [plain, located] {
        assert!(result.arrangement.score.is_some() || !result.arrangement.diagnostics.is_empty());
    }
}
