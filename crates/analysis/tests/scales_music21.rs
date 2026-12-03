//! Concrete scales agree with music21 10.5.2 (`scripts/generate_music21_scale_oracle.py`):
//! `getPitches`, `pitchFromDegree`, `getScaleDegreeFromPitch`, `nextPitch`,
//! `deriveRanked` and `deriveAll` on every scale kind over many tonics.

use acorde_analysis::{ConcreteScale, PitchComparison, ScaleDirection, ScaleKind, pitch_name};
use acorde_core::{Pitch, Step};

fn parse_pitch(text: &str) -> Pitch {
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
    let rest = chars.as_str();
    let digits = rest
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (accidental, octave) = rest.split_at(digits);
    let alter = accidental
        .chars()
        .map(|c| if c == '#' { 1 } else { -1 })
        .sum();
    Pitch::with_alter(step, octave.parse().unwrap_or(4), alter)
}

fn name(p: &Pitch) -> String {
    format!("{}{}", pitch_name(p), p.octave)
}

fn direction(text: &str) -> Option<ScaleDirection> {
    match text {
        "asc" => Some(ScaleDirection::Ascending),
        "desc" => Some(ScaleDirection::Descending),
        "bi" => Some(ScaleDirection::Bidirectional),
        _ => None,
    }
}

fn answer(scale: &ConcreteScale, op: &str, args: &[&str]) -> String {
    let optional = |t: &str| (t != "-").then(|| parse_pitch(t));
    let pitch_or_dash = |p: Option<Pitch>| p.map_or("-".to_string(), |p| name(&p));
    let pitch_list = |t: &str| t.split(',').map(parse_pitch).collect::<Vec<_>>();
    let result = match op {
        "pitches" => scale
            .pitches(
                optional(args[0]).as_ref(),
                optional(args[1]).as_ref(),
                direction(args[2]),
            )
            .map(|ps| ps.iter().map(name).collect::<Vec<_>>().join(" ")),
        "degree" => scale
            .pitch_from_degree(
                args[0].parse().unwrap(),
                direction(args[1]).unwrap(),
                args[2] == "1",
            )
            // music21 raises AttributeError caching a missing degree.
            .map(|p| p.map_or("!AttributeError".to_string(), |p| name(&p))),
        "degree_of" => {
            let comparison = match args[2] {
                "name" => PitchComparison::Name,
                "pitchClass" => PitchComparison::PitchClass,
                _ => PitchComparison::Step,
            };
            scale
                .scale_degree_from_pitch(
                    &parse_pitch(args[0]),
                    direction(args[1]).unwrap(),
                    comparison,
                )
                .map(|d| d.map_or("-".to_string(), |d| d.to_string()))
        }
        "next" => scale
            .next_pitch(&parse_pitch(args[0]), args[1].parse().unwrap())
            .map(pitch_or_dash),
        "ranked" => scale
            .derive_ranked(&pitch_list(args[0]), args[1].parse().unwrap())
            .map(|r| {
                r.iter()
                    .map(|(w, p)| format!("{w}:{}", pitch_name(p)))
                    .collect::<Vec<_>>()
                    .join(" ")
            }),
        "derive_all" => scale
            .derive_all(&pitch_list(args[0]))
            .map(|r| r.iter().map(pitch_name).collect::<Vec<_>>().join(" ")),
        other => panic!("op {other}"),
    };
    result.unwrap_or_else(|_| "!".to_string())
}

#[test]
fn scales_match_music21() {
    let oracle = include_str!("fixtures/music21_scales.tsv");
    let (mut rows, mut skipped) = (0, 0);
    let mut mismatches = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with("# music21")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let expected = fields[6];
        // music21 broke a tie between nodes at random.
        if expected == "?" {
            skipped += 1;
            continue;
        }
        let kind = ScaleKind::parse(fields[0]).expect("kind");
        let scale = ConcreteScale::new(kind, parse_pitch(fields[1]));
        let mut actual = answer(&scale, fields[2], &fields[3..6]);
        if actual == "!" && expected.starts_with('!') && expected != "!AttributeError" {
            actual = expected.to_string();
        }
        rows += 1;
        if actual != expected {
            mismatches.push(format!(
                "{}: music21 {expected:?}, Acorde {actual:?}",
                fields[..6].join(" ")
            ));
        }
    }
    assert!(rows > 19_000, "{rows} rows");
    assert!(skipped < 200, "{skipped} skipped");
    assert!(
        mismatches.is_empty(),
        "{} of {rows} rows differ:\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
