//! Figured-bass lines realize as music21 10.5.2's
//! `figuredBass.realizer.FiguredBassLine(key).realize(rules, numParts,
//! maxPitch)` realizes them
//! (`scripts/generate_music21_figured_bass_oracle.py`): the same pitch
//! names per segment, the same number of solutions and, where music21 lists
//! them, the same progressions in the same order, and the same refusals.

use acorde_analysis::{
    FiguredBassNote, FiguredBassRules, ScaleKind, parse_pitch_name, realize_figured_bass,
};
use acorde_core::Pitch;

fn rules(text: &str) -> FiguredBassRules {
    let mut rules = FiguredBassRules::default();
    if text == "default" {
        return rules;
    }
    for setting in text.split(';') {
        let (key, value) = setting.split_once('=').unwrap();
        let on = value == "1";
        match key {
            "ic" => rules.forbid_incomplete_possibilities = on,
            "vc" => rules.forbid_voice_crossing = on,
            "p5" => rules.forbid_parallel_fifths = on,
            "p8" => rules.forbid_parallel_octaves = on,
            "h5" => rules.forbid_hidden_fifths = on,
            "h8" => rules.forbid_hidden_octaves = on,
            "vo" => rules.forbid_voice_overlap = on,
            "r7" => rules.resolve_dominant_seventh_properly = on,
            "rd7" => rules.resolve_diminished_seventh_properly = on,
            "ra6" => rules.resolve_augmented_sixth_properly = on,
            "rit" => rules.restrict_doublings_in_italian_a6_resolution = on,
            "dr" => rules.doubled_root_in_dim7 = on,
            "as" => rules.apply_single_possib_rules_to_resolution = on,
            "ups" => rules.upper_parts_remain_same = on,
            "sep" => {
                rules.upper_parts_max_semitone_separation = value.parse().ok();
            }
            "ml" => {
                rules.part_movement_limits = value
                    .split(',')
                    .map(|pair| {
                        let (part, limit) = pair.split_once(':').unwrap();
                        (part.parse().unwrap(), limit.parse().unwrap())
                    })
                    .collect();
            }
            other => panic!("unknown rule {other}"),
        }
    }
    rules
}

fn pitch_text(p: &Pitch) -> String {
    format!("{}{}", acorde_analysis::pitch_name(p), p.octave)
}

fn progression_text(progression: &[Vec<Pitch>]) -> String {
    progression
        .iter()
        .map(|possib| possib.iter().map(pitch_text).collect::<Vec<_>>().join("."))
        .collect::<Vec<_>>()
        .join(" ")
}

fn fnv1a64(text: &str) -> String {
    let mut value: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        value = (value ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{value:016x}")
}

#[test]
fn figured_bass_lines_realize_as_music21_does() {
    let oracle = include_str!("fixtures/music21_figured_bass.tsv");
    let mut rows = 0;
    let mut solved = 0;
    let mut mismatches = Vec::new();
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let tonic = parse_pitch_name(fields[1]).unwrap();
        let mode = ScaleKind::parse(fields[2]).unwrap();
        let parts: usize = fields[3].parse().unwrap();
        let max = parse_pitch_name(fields[4]).unwrap();
        let notes: Vec<FiguredBassNote> = fields[6]
            .split(' ')
            .map(|note| {
                let (bass, figures) = note.split_once('|').unwrap();
                FiguredBassNote::new(parse_pitch_name(bass).unwrap(), figures)
            })
            .collect();
        let expected = fields[7..].join("\t");
        let listed = fields[12] != "-";
        let actual =
            match realize_figured_bass(&tonic, mode, &notes, &rules(fields[5]), parts, &max) {
                Err(error) => format!(
                    "error\t{}\t-\t-\t-\t-",
                    error.music21_exception().unwrap_or("unsupported")
                ),
                Ok(realization) => {
                    let names = realization
                        .pitch_names()
                        .iter()
                        .map(|n| n.join(","))
                        .collect::<Vec<_>>()
                        .join(";");
                    let count = realization.solution_count();
                    if count > 0 {
                        solved += 1;
                    }
                    let mut row = vec!["ok".to_string(), names, count.to_string()];
                    if listed {
                        let all = realization.progressions(None);
                        let texts: Vec<String> = all.iter().map(|p| progression_text(p)).collect();
                        row.push(texts.first().cloned().unwrap_or_else(|| "-".into()));
                        row.push(texts.last().cloned().unwrap_or_else(|| "-".into()));
                        row.push(fnv1a64(&texts.join("\n")));
                    } else {
                        row.extend(["-".to_string(), "-".to_string(), "-".to_string()]);
                    }
                    row.join("\t")
                }
            };
        rows += 1;
        if actual != expected {
            mismatches.push(format!(
                "row {} ({} {} parts={} max={} rules={} line={}):\n  music21 {expected:?}\n  Acorde  {actual:?}",
                fields[0], fields[1], fields[2], fields[3], fields[4], fields[5], fields[6]
            ));
        }
    }
    assert!(rows >= 1_500);
    assert!(solved >= 700);
    assert!(
        mismatches.is_empty(),
        "{} of {rows} lines differ:\n{}",
        mismatches.len(),
        mismatches[..mismatches.len().min(20)].join("\n")
    );
}
