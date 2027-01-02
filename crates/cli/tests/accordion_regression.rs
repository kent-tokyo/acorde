//! Accordion solos of real pieces at every level and bass count, and of changing meters.

use acorde_core::{
    AccordionSoloLevel, AccordionSoloOptions, BellowsProposalOptions, Score,
    arrange_accordion_solo, propose_bellows_marks,
};

const PIECES: [&str; 10] = [
    "chorale_excerpt.krn",
    "sample.abc",
    "arrangement_plan_eight_bars.abc",
    "freilachs_no_17.mscz",
    "jenny-linds-polka.mscz",
    "issue_339_handel_allemande.mscz",
    "openscore_lieder_webern_so_ich_traurig_bin.mxl",
    "openscore_lieder_just_for_today.mxl",
    "openscore_lieder_schubert_greisengesang.mxl",
    "openscore_gossec_quartet_rh189.mxl",
];

fn piece(name: &str) -> Score {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let text = || String::from_utf8(data.clone()).unwrap();
    let parsed = match name.rsplit('.').next().unwrap() {
        "abc" => acorde_io::parse_abc(&text()),
        "krn" => acorde_io::parse_kern(&text()),
        "mscz" => acorde_io::parse_mscz(&data),
        "mxl" => acorde_io::parse_mxl(&data),
        other => panic!("{other}"),
    };
    parsed.unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn failures(name: &str, score: &Score) -> Vec<String> {
    let mut failures = Vec::new();
    for level in [
        AccordionSoloLevel::Easy,
        AccordionSoloLevel::Standard,
        AccordionSoloLevel::Full,
    ] {
        for bass_buttons in [72, 96, 120] {
            let options = AccordionSoloOptions {
                level,
                bass_buttons,
                ..Default::default()
            };
            let result = arrange_accordion_solo(score, &options);
            let Some(arranged) = result.edition.score else {
                failures.push(format!(
                    "{name} {level:?} {bass_buttons}: {:?}",
                    result.edition.diagnostics
                ));
                continue;
            };
            // Every solo can be given bellows strokes that fit the air of one direction.
            let bellows = propose_bellows_marks(&arranged, 0, &BellowsProposalOptions::default())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            if !bellows.overlong_measures.is_empty() {
                failures.push(format!(
                    "{name} {level:?} {bass_buttons}: no reversal fits in {:?}",
                    bellows.overlong_measures
                ));
            }
        }
    }
    failures
}

#[test]
fn ten_pieces_arrange_at_every_level_and_bass_count() {
    let all: Vec<String> = PIECES
        .iter()
        .flat_map(|name| failures(name, &piece(name)))
        .collect();
    assert!(all.is_empty(), "{}", all.join("\n"));
}

#[test]
fn changing_and_irregular_meters_arrange() {
    let abc = "X:1\nT:Meters\nM:2/8\nL:1/16\nK:C\n\"C\" CDEF |\
        [M:4/8] \"F\" FGAB c2A2 |[M:5/8] \"C\" CDEFGABcde |\
        [M:7/8] \"G\" GABcdefgfedcBA |[M:3/16] \"C\" CEG |\
        [M:7/4] \"F\" F4A4c4f4e4c4A4 |[M:1/4] \"G\" G4 |\
        [M:6/16] \"C\" CEGcGE |[M:3/4] \"C\" C4E4G4 |]\n";
    let score = acorde_io::parse_abc(abc).unwrap();
    let all = failures("meters", &score);
    assert!(all.is_empty(), "{}", all.join("\n"));
}

#[test]
fn a_five_eight_melody_chooses_where_the_second_bass_falls() {
    let second_bass = |bar: &str| {
        let abc = format!("X:1\nM:5/8\nL:1/8\nK:C\n\"C\" {bar} |]\n");
        let score = acorde_io::parse_abc(&abc).unwrap();
        let options = AccordionSoloOptions {
            pattern: Some("bass-pulse".into()),
            ..Default::default()
        };
        let arranged = arrange_accordion_solo(&score, &options)
            .edition
            .score
            .unwrap();
        let left = &arranged.parts[0].staves[1].measures[0].voices[0];
        let mut beats = 0.0;
        let mut basses = Vec::new();
        for note in left {
            // Bass buttons sound one note, chord buttons several.
            if !note.is_rest && note.pitches.len() == 1 {
                basses.push(beats);
            }
            beats += note.beats();
        }
        basses[1]
    };
    assert_eq!(second_bass("CD E2 F"), 1.0);
    assert_eq!(second_bass("C2 D E2"), 1.5);
}
