//! Scores that combine many notations across several systems must render on screen and on
//! printed pages, in every tablature fret style and system width.

use acorde_core::{
    Articulation, BeamState, Duration, Dynamic, Note, NoteHead, Pitch, Score, StaffKind, Step,
    TabPosition, TablatureConfig, TablatureFretMarkStyle,
};
use acorde_layout::{PrintConfig, compute_print_layout};
use acorde_render_svg::{SvgRenderOptions, render_print_page_svgs, render_svg};

fn note(step: Step, octave: i8, duration: Duration) -> Note {
    Note::new(Pitch::new(step, octave), duration)
}

fn marked_score() -> Score {
    let mut score = Score::new("Matrix", 96, 4, 4, 0, 8);
    let articulations = [
        Articulation::Staccato,
        Articulation::Staccatissimo,
        Articulation::Accent,
        Articulation::Tenuto,
        Articulation::Marcato,
        Articulation::Fermata,
        Articulation::Trill,
        Articulation::Mordent,
        Articulation::InvertedMordent,
        Articulation::Turn,
        Articulation::InvertedTurn,
        Articulation::Shake,
        Articulation::Tremolo(3),
        Articulation::BreathMark,
        Articulation::Caesura,
        Articulation::UpBow,
        Articulation::DownBow,
        Articulation::Harmonic,
        Articulation::OpenString,
        Articulation::Stopped,
        Articulation::SnapPizzicato,
        Articulation::Tap,
        Articulation::LeftHandTap,
        Articulation::Vibrato,
        Articulation::Scoop,
        Articulation::Plop,
        Articulation::Doit,
        Articulation::Falloff,
    ];
    let heads = [
        NoteHead::Diamond,
        NoteHead::X,
        NoteHead::Slash,
        NoteHead::Cross,
        NoteHead::Triangle,
    ];
    let steps = [Step::C, Step::E, Step::G, Step::B];
    let mut index = 0;
    for (bar, measure) in score.parts[0].staves[0].measures.iter_mut().enumerate() {
        let mut voice = Vec::new();
        for (beat, step) in steps.iter().enumerate() {
            let octave = if (bar + beat) % 3 == 0 { 6 } else { 4 };
            let mut n = note(step.clone(), octave, Duration::Quarter);
            n.articulations
                .push(articulations[index % articulations.len()].clone());
            n.articulations
                .push(articulations[(index + 7) % articulations.len()].clone());
            n.note_head = heads[index % heads.len()].clone();
            n.dynamic = (beat == 0).then_some(Dynamic::Mf);
            n.fingering = Some(1 + (index % 5) as u8);
            n.string_number = Some(1 + (index % 4) as u8);
            n.technique_text = (beat == 1).then(|| "pizz.".to_string());
            n.tie_end = beat == 0 && bar > 0;
            n.tie_start = beat == 3 && bar < 7;
            if beat == 2 {
                n.arpeggiate = Some(bar % 2 == 0);
                n.pitches.push(Pitch::new(Step::D, octave));
                n.chord_symbol = serde_json::from_value(serde_json::json!({
                    "root": "C", "kind": "major-seventh", "bass": "E"
                }))
                .unwrap();
            }
            voice.push(n);
            index += 1;
        }
        // Keep ties between equal pitches.
        voice[3].pitches = vec![Pitch::new(Step::C, 5)];
        voice[0].pitches = vec![Pitch::new(Step::C, 5)];
        let mut grace = note(Step::D, 5, Duration::Eighth);
        grace.is_grace = true;
        grace.grace_slash = bar % 2 == 0;
        voice.insert(1, grace);
        let mut lower = vec![
            note(Step::F, 3, Duration::Eighth),
            note(Step::A, 3, Duration::Eighth),
            Note::rest(Duration::Quarter),
            note(Step::G, 3, Duration::Half),
        ];
        lower[0].beam = BeamState::Begin;
        lower[1].beam = BeamState::End;
        lower[3].is_cue = bar % 2 == 1;
        measure.voices[0] = voice;
        measure.voices[1] = lower;
    }

    let mut tab = score.parts[0].staves[0].clone();
    tab.presentation.kind = StaffKind::Tablature;
    tab.presentation.lines = 6;
    tab.tablature = Some(TablatureConfig {
        lines: 6,
        tuning_midi: vec![64, 59, 55, 50, 45, 40],
        capo: 2,
    });
    for measure in &mut tab.measures {
        for voice in &mut measure.voices {
            for (i, n) in voice.iter_mut().enumerate() {
                if !n.is_rest {
                    n.tab_position = Some(TabPosition {
                        string: 1 + (i % 6) as u8,
                        fret: (3 * i) as u8,
                    });
                }
            }
        }
    }
    score.parts[0].staves.push(tab);

    let kinds = [
        "Slur",
        "Glissando",
        "TrillLine",
        "Pedal",
        "Ottava",
        "HairpinCrescendo",
        "HairpinDecrescendo",
        "Dashes",
    ];
    let spanners: Vec<_> = kinds
        .iter()
        .enumerate()
        .map(|(i, kind)| {
            serde_json::json!({
                "id": format!("span-{i}"),
                "kind": kind,
                "start": {"part": 0, "staff": 0, "measure": i % 2, "voice": 0, "note": 0},
                "end": {"part": 0, "staff": 0, "measure": 6, "voice": 0, "note": 3},
                "number": i + 1,
                "text": "cresc.",
                "placement": if i % 2 == 0 { "above" } else { "below" },
                "line_type": if i % 2 == 0 { "dashed" } else { "solid" },
                "ottava_size": 8,
                "ottava_type": if i % 2 == 0 { "up" } else { "down" },
            })
        })
        .collect();
    score.spanners = serde_json::from_value(serde_json::Value::Array(spanners)).unwrap();
    score
}

#[test]
fn every_notation_renders_at_any_system_width() {
    let score = marked_score();
    for measures_per_system in [1, 2, 4] {
        for interactive in [false, true] {
            let svg = render_svg(
                &score,
                &SvgRenderOptions {
                    width: 900.0,
                    staff_size: 20.0,
                    measures_per_system,
                    interactive,
                },
            )
            .unwrap();
            assert!(svg.starts_with("<svg") || svg.contains("<svg"));
            for class in ["acorde-slur", "acorde-pedal", "acorde-ottava", "acorde-tie"] {
                assert!(svg.contains(class), "{class} at {measures_per_system}");
            }
            assert!(!svg.contains("NaN"));
        }
    }
}

#[test]
fn every_fret_mark_style_renders_and_labels_differ() {
    let mut score = marked_score();
    let mut pages = Vec::new();
    for style in [
        TablatureFretMarkStyle::Arabic,
        TablatureFretMarkStyle::RomanUpper,
        TablatureFretMarkStyle::RomanLower,
    ] {
        score.parts[0].staves[1]
            .presentation
            .tablature_fret_mark_style = style;
        pages.push(render_svg(&score, &SvgRenderOptions::default()).unwrap());
    }
    assert_ne!(pages[0], pages[1]);
    assert_ne!(pages[1], pages[2]);
}

#[test]
fn every_notation_renders_on_print_pages() {
    let score = marked_score();
    let layout = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    let pages = render_print_page_svgs(&score, &layout).unwrap();
    assert!(!pages.is_empty());
    let all = pages.concat();
    assert!(all.contains("acorde-tie"));
    assert!(!all.contains("NaN"));
}
