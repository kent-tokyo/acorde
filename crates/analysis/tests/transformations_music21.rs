//! Neo-Riemannian and twelve-tone results agree with music21 10.5.2.
//! Oracles: `tests/fixtures/music21_neo_riemannian.tsv` (all 24 triads) and
//! `tests/fixtures/music21_tone_rows.tsv` (historical and seeded random rows).

use acorde_analysis::{
    ChromaticMediant, HexatonicSystem, NeoRiemannianOp, RowForm, ToneRow, Triad,
};

fn triad(text: &str) -> Triad {
    let (root, quality) = text.split_at(text.len() - 3);
    let root: u8 = root.parse().unwrap();
    if quality == "maj" {
        Triad::major(root)
    } else {
        Triad::minor(root)
    }
}

fn label(t: Triad) -> String {
    let q = if t == Triad::major(t.root) {
        "maj"
    } else {
        "min"
    };
    format!("{}{q}", t.root)
}

#[test]
fn neo_riemannian_matches_music21() {
    let oracle = include_str!("fixtures/music21_neo_riemannian.tsv");
    let mut rows = 0;
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<_> = line.split('\t').collect();
        let t = triad(f[0]);
        use NeoRiemannianOp::*;
        let ops = [P, L, R, N, S].map(|op| label(t.apply(op)));
        assert_eq!(&ops[..], &f[1..6], "{line}");
        let mediants = [
            ChromaticMediant::UpperFlat,
            ChromaticMediant::UpperSharp,
            ChromaticMediant::LowerFlat,
            ChromaticMediant::LowerSharp,
        ]
        .map(|k| label(t.chromatic_mediant(k)));
        assert_eq!(&mediants[..], &f[6..10], "{line}");
        assert_eq!(label(t.disjunct_mediant(true)), f[10]);
        assert_eq!(label(t.disjunct_mediant(false)), f[11]);
        let system = match t.hexatonic_system() {
            HexatonicSystem::Northern => "northern",
            HexatonicSystem::Eastern => "eastern",
            HexatonicSystem::Southern => "southern",
            HexatonicSystem::Western => "western",
        };
        assert_eq!(system, f[12]);
        let cycle: Vec<_> = t.hexatonic_cycle().into_iter().map(label).collect();
        assert_eq!(cycle.join(","), f[13]);
        assert_eq!(label(t.transform("LPRPL").unwrap()), f[14]);
        // Round trip through pitch classes and a shortest PLR path.
        assert_eq!(Triad::from_pitch_classes(t.pitch_classes()), Some(t));
        rows += 1;
    }
    assert_eq!(rows, 24);
    let c = Triad::major(0);
    for other in (0..12).flat_map(|r| [Triad::major(r), Triad::minor(r)]) {
        let path: String = c
            .shortest_plr_path(other)
            .iter()
            .map(|op| op.as_char())
            .collect();
        assert_eq!(c.transform(&path), Some(other));
        assert!(path.len() <= 5);
    }
}

fn forms(list: &[(RowForm, u8)]) -> String {
    list.iter()
        .map(|(f, n)| format!("{}{n}", f.label()))
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn tone_rows_match_music21() {
    let oracle = include_str!("fixtures/music21_tone_rows.tsv");
    let mut rows = 0;
    for line in oracle.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<_> = line.split('\t').collect();
        let pcs: Vec<u8> = f[0].split(',').map(|v| v.parse().unwrap()).collect();
        let row = ToneRow::new(pcs.try_into().unwrap()).unwrap();
        assert_eq!(row.is_all_interval(), f[1] == "1", "{line}");
        let matrix: Vec<String> = row
            .matrix()
            .iter()
            .map(|r| r.iter().map(u8::to_string).collect::<Vec<_>>().join(","))
            .collect();
        assert_eq!(matrix.join(";"), f[2], "{line}");
        let combinatorial: Vec<_> = RowForm::ALL
            .into_iter()
            .flat_map(|form| (0..12).map(move |n| (form, n)))
            .filter(|&b| row.are_combinatorial((RowForm::P, 0), b))
            .collect();
        assert_eq!(forms(&combinatorial), f[3], "{line}");
        let ri5 = row.transform(RowForm::RI, 5);
        assert_eq!(forms(&row.find_transformations(&ri5)), f[4], "{line}");
        let i7 = row.transform_from_original(RowForm::I, 7);
        assert_eq!(
            forms(&row.find_transformations_from_original(&i7)),
            f[5],
            "{line}"
        );
        rows += 1;
    }
    assert_eq!(rows, 151);
    assert!(ToneRow::new([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 10]).is_none());
}
