//! Voice-leading quartet tests agree with music21 10.5.2 on adjacent-voice
//! moves of 20 Bach chorales (in their analyzed keys) plus seeded random
//! quartets (`scripts/generate_music21_voice_leading_oracle.py`).

use acorde_analysis::{MotionType, SpelledKey, SpelledQuartet};
use acorde_core::{Pitch, Step};

fn pitch(text: &str) -> Pitch {
    let mut chars = text.chars();
    let step = match chars.next().unwrap() {
        'C' => Step::C,
        'D' => Step::D,
        'E' => Step::E,
        'F' => Step::F,
        'G' => Step::G,
        'A' => Step::A,
        'B' => Step::B,
        other => panic!("step {other}"),
    };
    let rest: String = chars.collect();
    let sharps = rest.chars().filter(|c| *c == '#').count() as i8;
    let flats = rest.chars().filter(|c| *c == '-').count() as i8;
    let octave = rest.trim_start_matches(['#', '-']);
    let mut pitch = Pitch::new(
        step,
        if octave.is_empty() {
            4
        } else {
            octave.parse().unwrap()
        },
    );
    pitch.alter = sharps - flats;
    pitch
}

fn motion(m: MotionType) -> &'static str {
    match m {
        MotionType::Oblique => "oblique",
        MotionType::Parallel => "parallel",
        MotionType::Similar => "similar",
        MotionType::AntiParallel => "antiParallel",
        MotionType::Contrary => "contrary",
        MotionType::NoMotion => "noMotion",
        _ => "-",
    }
}

#[test]
fn quartets_match_music21() {
    let oracle = include_str!("fixtures/music21_voice_leading.tsv");
    let (mut rows, mut keyed) = (0, 0);
    let mut failures = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let p: Vec<Pitch> = f[0].split(' ').map(pitch).collect();
        let mut q = SpelledQuartet::new(p[0].clone(), p[1].clone(), p[2].clone(), p[3].clone());
        if let Some((tonic, mode)) = f[1].split_once(' ') {
            q = q.with_key(SpelledKey {
                tonic: pitch(tonic),
                minor: mode == "minor",
            });
            keyed += 1;
        }
        let flags: String = [
            q.no_motion(),
            q.oblique_motion(),
            q.similar_motion(),
            q.contrary_motion(),
            q.outward_contrary_motion(),
            q.inward_contrary_motion(),
            q.anti_parallel_motion(),
            q.parallel_fifth(),
            q.parallel_octave(),
            q.parallel_unison(),
            q.parallel_unison_or_octave(),
            q.hidden_fifth(),
            q.hidden_octave(),
            q.voice_overlap(),
            q.voice_crossing(),
            q.is_proper_resolution(),
            q.leap_not_set_with_step(),
            q.parallel_motion(false),
            q.parallel_motion(true),
        ]
        .iter()
        .map(|b| if *b { '1' } else { '0' })
        .collect();
        let got = [
            flags.as_str(),
            motion(q.motion_type(false)),
            motion(q.motion_type(true)),
        ];
        if got[..] != f[2..5] {
            failures.push(format!(
                "{} [{}]: {got:?}\n   expected {:?}",
                f[0],
                f[1],
                &f[2..5]
            ));
        }
        rows += 1;
    }
    assert!(
        rows > 8000 && keyed > 6000,
        "{rows} rows, {keyed} with a key"
    );
    assert!(
        failures.is_empty(),
        "{} of {rows} rows differ:\n{}",
        failures.len(),
        failures[..failures.len().min(25)].join("\n")
    );
}
