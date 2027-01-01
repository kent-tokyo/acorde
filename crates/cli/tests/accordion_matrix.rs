//! 30 scores x 3 levels x 9 instrument sizes (810 conditions, 54 of them expected rejections). Slow, so it is ignored by
//! default; run it in release and read the per-size table it prints:
//! `cargo test --release -p acorde-cli --test accordion_matrix -- --ignored --nocapture`

use acorde_core::{
    AccordionSoloLevel, AccordionSoloOptions, BellowsProposalOptions, Score,
    arrange_accordion_solo, propose_bellows_marks,
};
use std::collections::BTreeMap;

const SIZES: [u16; 9] = [12, 24, 32, 48, 60, 72, 80, 96, 120];
const PIECES: [&str; 30] = [
    "chorale_excerpt.krn",
    "sample.abc",
    "arrangement_plan_eight_bars.abc",
    "freilachs_no_17.mscz",
    "freilachs_no_17_accordion.mscz",
    "jenny-linds-polka.mscz",
    "issue_339_handel_allemande.mscz",
    "ordway-dreaming-of-home-and-mother.mscz",
    "openscore_lieder_webern_so_ich_traurig_bin.mxl",
    "openscore_lieder_just_for_today.mxl",
    "openscore_lieder_schubert_greisengesang.mxl",
    "openscore_lieder_aloha_oe.mxl",
    "openscore_lieder_brahms_gestillte_sehnsucht.mxl",
    "openscore_lieder_brahms_heimweh_iii.mxl",
    "openscore_lieder_chaminade_aupres_de_ma_mie.mxl",
    "openscore_lieder_chaminade_chanson_de_neige.mxl",
    "openscore_lieder_quilter_prelude.mxl",
    "openscore_gossec_quartet_rh189.mxl",
    "openscore_omr_score_1003.mscz",
    "openscore_omr_score_1016.mscz",
    "openscore_omr_score_1033.mscz",
    "openscore_omr_score_1035.mscz",
    "openscore_omr_score_1036.mscz",
    "multivoice.musicxml",
    "multipart.musicxml",
    "harmony_written.musicxml",
    "issue_476_harmony.musicxml",
    "issue_476_musescore475_lesson.musicxml",
    "section_breaks.musicxml",
    "simple.musicxml",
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
        "musicxml" => acorde_io::parse_musicxml(&text()),
        other => panic!("{other}"),
    };
    parsed.unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Inputs that are rejected at every level and size, with the reason.
const REJECTED: [(&str, &str); 2] = [
    // A chord symbol that holds an analysis label ("|PAC") instead of a chord.
    ("harmony_written.musicxml", "unsupported-chord"),
    // A bar with more beats than its meter.
    ("issue_476_musescore475_lesson.musicxml", "invalid-source"),
];

#[test]
#[ignore = "810 arrangements; run in release"]
fn thirty_pieces_at_every_level_and_size() {
    let mut table: BTreeMap<u16, [usize; 4]> = BTreeMap::new();
    let mut failures = Vec::new();
    for name in PIECES {
        let score = piece(name);
        for level in [
            AccordionSoloLevel::Easy,
            AccordionSoloLevel::Standard,
            AccordionSoloLevel::Full,
        ] {
            for bass_buttons in SIZES {
                let options = AccordionSoloOptions {
                    level,
                    bass_buttons,
                    ..Default::default()
                };
                let result = arrange_accordion_solo(&score, &options);
                let row = table.entry(bass_buttons).or_default();
                row[0] += 1;
                let expected = REJECTED.iter().find(|(file, _)| *file == name);
                if let Some((_, code)) = expected {
                    assert!(
                        result.edition.diagnostics.iter().any(|d| d.code == *code),
                        "{name} is no longer rejected with {code}"
                    );
                    continue;
                }
                let Some(arranged) = result.edition.score else {
                    let codes: Vec<_> = result
                        .edition
                        .diagnostics
                        .iter()
                        .map(|d| format!("{}: {}", d.code, d.message))
                        .collect();
                    failures.push(format!("{name} {level:?} {bass_buttons}: {codes:?}"));
                    continue;
                };
                row[1] += 1;
                row[2] += usize::from(result.transposed_semitones != 0);
                row[3] += usize::from(result.inversions_dropped);
                let bellows =
                    propose_bellows_marks(&arranged, 0, &BellowsProposalOptions::default())
                        .unwrap_or_else(|e| panic!("{name}: {e}"));
                if !bellows.overlong_measures.is_empty() {
                    failures.push(format!(
                        "{name} {level:?} {bass_buttons}: no reversal fits in {:?}",
                        bellows.overlong_measures
                    ));
                }
            }
        }
    }
    println!("| Buttons | Conditions | Arranged | Transposed | Inversions dropped |");
    println!("| ---: | ---: | ---: | ---: | ---: |");
    for (size, [all, ok, moved, dropped]) in &table {
        println!("| {size} | {all} | {ok} | {moved} | {dropped} |");
    }
    println!("{} failures", failures.len());
    for failure in &failures {
        println!("{failure}");
    }
    assert!(failures.is_empty());
}
