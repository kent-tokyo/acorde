//! One score carrying many kinds of marks, sent through every writer, renderer and player.

use acorde_core::{
    Articulation, Barline, Clef, Duration, NoteHead, PlaybackOptions, Score,
};
use serde_json::json;

const TUNE: &str = "X:1\nT:Dense\nC:Anon\nM:4/4\nL:1/8\nK:D\n\
DEFG ABcd | [DFA]2 [EG]2 z2 d2 | (3ABc (3def g2 a2 | d8 |\n\
DEFG ABcd | [DFA]2 [EG]2 z2 d2 | (3ABc (3def g2 a2 | d8 |]\n";

fn dense(variant: usize) -> Score {
    let mut score = acorde_io::parse_abc(TUNE).expect("abc");
    let articulations: Vec<Articulation> = [
        "Staccato", "Staccatissimo", "Accent", "Tenuto", "Marcato", "Fermata", "Trill", "Mordent",
        "InvertedMordent", "Turn", "InvertedTurn", "Shake", "Tremolo", "BreathMark", "Caesura",
        "UpBow", "DownBow", "Harmonic", "OpenString", "Stopped", "SnapPizzicato", "Tap",
        "LeftHandTap", "Vibrato", "Scoop", "Plop", "Doit", "Falloff",
    ]
    .iter()
    .filter_map(|name| serde_json::from_value(json!(name)).ok())
    .collect();
    let heads = [
        NoteHead::Diamond,
        NoteHead::X,
        NoteHead::Slash,
        NoteHead::Cross,
        NoteHead::Triangle,
    ];
    let lines = [
        Barline::Double,
        Barline::Final,
        Barline::RepeatStart,
        Barline::RepeatEnd,
        Barline::RepeatBoth,
        Barline::Dashed,
        Barline::Dotted,
        Barline::Invisible,
    ];
    let clefs = [
        Clef::Bass,
        Clef::Alto,
        Clef::Tenor,
        Clef::Percussion,
        Clef::Treble8vb,
        Clef::Treble8va,
        Clef::Bass8vb,
        Clef::Bass8va,
        Clef::Soprano,
        Clef::MezzoSoprano,
        Clef::Baritone,
    ];
    let mut index = variant * 7;
    for (number, measure) in score.parts[0].staves[0].measures.iter_mut().enumerate() {
        let turn = number + variant * 3;
        measure.barline_right = lines[turn % lines.len()].clone();
        if number % 2 == 1 {
            measure.clef = Some(clefs[turn % clefs.len()].clone());
        }
        measure.tempo = (number % 3 == 0).then_some(90 + number as u16);
        measure.tempo_text = (number % 3 == 0).then(|| "Allegro <&>".into());
        measure.rehearsal = (number % 4 == 0).then(|| "A".into());
        for note in measure.voices.iter_mut().flatten() {
            index += 1;
            note.articulations = vec![articulations[index % articulations.len()].clone()];
            if index % 3 == 0 {
                note.articulations
                    .push(articulations[(index * 5) % articulations.len()].clone());
            }
            note.fermata_inverted = index % 4 == 0;
            note.tie_start = index % 9 == 0 && !note.is_rest;
            note.tie_end = index % 9 == 1 && !note.is_rest;
            if index % 5 == 0 && !note.is_rest {
                note.note_head = heads[index % heads.len()].clone();
            }
            if index % 6 == 0 {
                note.dot_count = 1 + (index % 2) as u8;
            }
            if index % 11 == 0 {
                note.duration = [
                    Duration::Breve,
                    Duration::Longa,
                    Duration::Sixteenth,
                    Duration::ThirtySecond,
                    Duration::SixtyFourth,
                    Duration::HundredTwentyEighth,
                ][index % 6]
                    .clone();
            }
        }
    }
    // The marks with their own shape are set through JSON, where each is a plain value.
    let mut value = serde_json::to_value(&score).expect("json");
    let measures = value["parts"][0]["staves"][0]["measures"]
        .as_array_mut()
        .expect("measures");
    let dynamics = ["PPP", "PP", "P", "MP", "MF", "F", "FF", "FFF", "Sfz", "Fp"];
    let kinds = ["Bend", "Slide", "HammerOn", "PullOff"];
    let mut seen = variant;
    for (number, measure) in measures.iter_mut().enumerate() {
        measure["navigation"] = [
            json!(null),
            json!("Segno"),
            json!("Coda"),
            json!("Fine"),
            json!("DaCapo"),
            json!("DalSegno"),
            json!("DalSegnoAlCoda"),
            json!("DaCapoAlFine"),
        ][(number + variant) % 8]
            .clone();
        for voice in measure["voices"].as_array_mut().expect("voices") {
            for note in voice.as_array_mut().expect("voice") {
                seen += 1;
                let extra = match seen % 9 {
                    0 => ("dynamic", json!(dynamics[seen % dynamics.len()])),
                    1 => ("fingering", json!(seen % 5 + 1)),
                    2 => ("string_number", json!(seen % 6 + 1)),
                    3 => ("technique_text", json!("pizz.")),
                    4 => ("expression_text", json!("dolce")),
                    5 => ("guitar_technique", json!(kinds[seen % kinds.len()])),
                    6 => ("chord_symbol", json!("F#m7b5/C")),
                    7 => ("stem_up", json!(seen % 2 == 0)),
                    _ => ("cue", json!(true)),
                };
                let mut changed = note.clone();
                changed[extra.0] = extra.1;
                // Keep only changes the model accepts.
                if serde_json::from_value::<acorde_core::Note>(changed.clone()).is_ok() {
                    *note = changed;
                }
            }
        }
    }
    serde_json::from_value(value).unwrap_or(score)
}

#[test]
fn every_writer_and_renderer_accepts_a_densely_marked_score() {
    for variant in 0..6 {
        let score = dense(variant);
        for written in [
            acorde_io::serialize_musicxml_with_report(&score).map(|r| r.output),
            acorde_io::serialize_mei_with_report(&score).map(|r| r.output),
            acorde_io::serialize_mscx_with_report(&score).map(|r| r.output),
            acorde_io::serialize_abc_with_report(&score).map(|r| r.output),
            acorde_io::serialize_mnx_with_report(&score).map(|r| r.output),
            acorde_io::serialize_kern_with_report(&score).map(|r| r.output),
            acorde_io::serialize_lilypond_with_report(&score).map(|r| r.output),
        ] {
            assert!(!written.expect("written").is_empty());
        }
        let xml = acorde_io::serialize_musicxml(&score).expect("xml");
        let back = acorde_io::parse_musicxml(&xml).expect("reads back");
        assert_eq!(back.parts.len(), 1);
        let mei = acorde_io::serialize_mei_with_report(&score).expect("mei");
        acorde_io::parse_mei(&mei.output).expect("mei reads back");
        let mscz = acorde_io::serialize_mscz_with_report(&score).expect("mscz");
        acorde_io::parse_mscz(&mscz.output).expect("mscz reads back");
        assert!(acorde_io::serialize_midi(&score).expect("midi").starts_with(b"MThd"));
        acorde_io::serialize_performance_midi_with_options(&score, &Default::default())
            .expect("performance");
        let mut options = acorde_render_svg::SvgRenderOptions::default();
        options.width = 2000.0;
        options.measures_per_system = 2 + variant % 3;
        assert!(
            acorde_render_svg::render_svg(&score, &options)
                .expect("svg")
                .contains("<svg")
        );
        let _ = acorde_render_svg::render_preflight(&score);
        let _ = acorde_layout::compute_print_layout(&score, &Default::default());
        assert!(!acorde_core::to_playback_events(&score, &PlaybackOptions::default()).is_empty());
        let _ = acorde_analysis::analyze_score(&score);
    }
}
