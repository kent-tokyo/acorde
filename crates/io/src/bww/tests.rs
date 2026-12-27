use super::*;
use acorde_core::Barline;

#[test]
fn notes_graces_dots_ties_and_endings() {
    let text = br#""Tune",(T,C,0,0,Times New Roman,14)
TuneTempo,90
& sharpf sharpc 2_4
I!'' gg LA_8 'la Br_16 ^ts C_4 !
C_4 ^te ^3s LAl_8 Br_8 Cl_8 ^3e !t
& sharpf sharpc
'1 dblg LG_2 _' ''!I
'2 LA_2 _' !I
"#;
    let report = parse_bww_with_report(text).unwrap();
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    assert_eq!(report.score.metadata.title, "Tune");
    let measures = &report.score.parts[0].staves[0].measures;
    assert_eq!(measures.len(), 4);
    let first = &measures[0].voices[0];
    assert!(first[0].is_grace);
    assert_eq!(first[0].pitches[0], Pitch::new(Step::G, 5));
    assert_eq!(first[1].dot_count, 1);
    assert_eq!(first[3].pitches[0], Pitch::with_alter(Step::C, 5, 1));
    assert!(first[3].tie_start && measures[1].voices[0][0].tie_end);
    assert_eq!(
        measures[1].voices[0][3].tuplet_boundary,
        Some(TupletBoundary::Stop)
    );
    assert_eq!(measures[0].barline_left, Barline::RepeatStart);
    assert_eq!(measures[2].barline_right, Barline::RepeatEnd);
    assert_eq!(measures[2].voices[0].len(), 4);
    assert_eq!(measures[3].volta.as_ref().unwrap().number, 2);
    assert!(parse_bww(b"nothing here").is_err());
}
