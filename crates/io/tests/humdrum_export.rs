//! `**kern` export: spines, splits, barlines, signatures, tokens and loss reports.
#![cfg(feature = "humdrum")]

use acorde_core::{
    Articulation, Barline, BeamState, Clef, Duration, Dynamic, KeySignature, Lyric, Measure, Note,
    Part, Pitch, Score, Staff, Step, TimeSymbol, TupletInfo, VoltaBracket,
};
use acorde_io::{serialize_kern, serialize_kern_with_report};

fn note(step: Step, octave: i8, duration: Duration) -> Note {
    Note::new(Pitch::new(step, octave), duration)
}

fn score_of(staves: Vec<Vec<Staff>>) -> Score {
    let mut score = Score::default();
    score.parts.clear();
    for (index, parts_staves) in staves.into_iter().enumerate() {
        let mut part = Part::new(&format!("P{index}"), "");
        part.staves = parts_staves;
        score.parts.push(part);
    }
    score
}

fn staff(clef: Clef, measures: Vec<Measure>) -> Staff {
    let mut staff = Staff::new(clef);
    staff.measures = measures;
    staff
}

#[test]
fn writes_spines_signatures_barlines_and_tokens() {
    let mut first = Measure::empty(4, 4);
    first.time_symbol = Some(TimeSymbol::Common);
    let mut grace = note(Step::D, 5, Duration::Eighth);
    grace.is_grace = true;
    grace.grace_slash = true;
    let mut grace2 = note(Step::E, 5, Duration::Eighth);
    grace2.is_grace = true;
    let mut loud = note(Step::C, 5, Duration::Quarter);
    loud.pitches.push(Pitch::with_alter(Step::F, 3, -2));
    loud.pitch_tie_starts = vec![true, false];
    loud.slur_start = true;
    loud.beam = BeamState::Begin;
    loud.articulations = vec![
        Articulation::Staccato,
        Articulation::Accent,
        Articulation::Tenuto,
        Articulation::Fermata,
        Articulation::Trill,
        Articulation::UpBow,
    ];
    loud.dynamic = Some(Dynamic::F);
    loud.lyric = Some(Lyric {
        placement_above: None,
        text: "la".into(),
        syllabic: "single".into(),
        extend: false,
    });
    let mut tied = note(Step::C, 5, Duration::Quarter);
    tied.tie_start = true;
    tied.tie_end = true;
    tied.slur_end = true;
    tied.beam = BeamState::End;
    tied.pitches[0].microtone_cents = 30;
    let mut triplet = note(Step::G, 4, Duration::Eighth);
    triplet.tuplet = Some(TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    });
    let mut odd = note(Step::A, 4, Duration::Quarter);
    odd.tuplet = Some(TupletInfo {
        actual_notes: 7,
        normal_notes: 3,
    });
    let mut cue = note(Step::B, 4, Duration::Quarter);
    cue.is_cue = true;
    first.voices[0] = vec![grace, grace2, loud, tied, triplet, odd, cue];
    let mut hidden = Note::rest(Duration::Quarter);
    hidden.hidden = true;
    hidden.articulations.push(Articulation::Fermata);
    first.voices[1] = vec![hidden];
    first.barline_right = Barline::RepeatEnd;

    let mut second = Measure::empty(4, 4);
    second.barline_left = Barline::RepeatStart;
    second.barline_right = Barline::Double;
    second.clef = Some(Clef::Alto);
    second.key_sig = Some(KeySignature {
        fifths: -3,
        mode: "minor".into(),
    });
    second.tempo = Some(90);
    second.voices[0] = vec![note(Step::C, 2, Duration::Breve)];
    second.volta = Some(VoltaBracket {
        number: 1,
        kind: "begin_end".into(),
        numbers: Vec::new(),
    });
    let mut third = Measure::empty(4, 4);
    third.barline_left = Barline::RepeatStart;
    third.barline_right = Barline::Invisible;
    third.key_sig = Some(KeySignature {
        fifths: 2,
        mode: "dorian".into(),
    });
    third.voices[0] = vec![note(Step::C, 4, Duration::Longa)];
    let mut fourth = Measure::empty(4, 4);
    fourth.barline_right = Barline::Final;
    fourth.voices[0] = vec![Note::rest(Duration::Whole)];
    let mut fifth = Measure::empty(2, 4);
    fifth.time_sig = Some(acorde_core::TimeSignature {
        numerator: 2,
        denominator: 4,
    });
    fifth.time_symbol = Some(TimeSymbol::Cut);
    fifth.barline_right = Barline::RepeatEnd;
    fifth.voices[0] = vec![Note::rest(Duration::Whole)];

    let low = vec![first, second, third, fourth, fifth];
    let mut upper_bar = Measure::empty(4, 4);
    upper_bar.voices[0] = vec![note(Step::E, 5, Duration::Whole)];
    upper_bar.voices[1] = vec![note(Step::C, 5, Duration::Half)];
    let mut score = score_of(vec![
        vec![
            staff(Clef::Treble, vec![upper_bar]),
            staff(Clef::Bass, low),
        ],
    ]);
    score.metadata.composer = "Me".into();
    score.metadata.lyricist = "You".into();
    score.metadata.title = "T\nU".into();
    let report = serialize_kern_with_report(&score).expect("writes");
    let text = report.output;
    for wanted in [
        "!!!COM: Me",
        "!!!LYR: You",
        "!!!OTL: T U",
        "*I\"P0",
        "*clefF4",
        "*clefC3",
        "*k[b-e-a-]",
        "*c:",
        "*k[f#c#]",
        "*met(c)",
        "*met(c|)",
        "*M2/4",
        "*MM90",
        "*^",
        "*v",
        "=2:|!|:",
        "=3!|:",
        "=4-",
        "=:|!",
        "8ddq",
        "8eeQ",
        "[4cc'^~;TL",
        "4F--",
        "4ccJ_)",
        "12g",
        "0",
        "00",
        "ryy;",
    ] {
        assert!(text.contains(wanted), "{wanted} missing:\n{text}");
    }
    let got: Vec<_> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
    for wanted in [
        "humdrum.export-split-part",
        "humdrum.export-unsupported-cue",
        "humdrum.export-unsupported-duration",
        "humdrum.export-unsupported-articulation",
        "humdrum.export-unsupported-lyric",
        "humdrum.export-unsupported-dynamic",
        "humdrum.export-microtone",
        "humdrum.export-unsupported-volta",
    ] {
        assert!(got.contains(&wanted), "{wanted} in {got:?}");
    }
}

#[test]
fn names_every_clef_and_refuses_an_empty_score() {
    let clefs = [
        (Clef::Tenor, "C4"),
        (Clef::Percussion, "X"),
        (Clef::Treble8vb, "Gv2"),
        (Clef::Treble8va, "G^2"),
        (Clef::Bass8vb, "Fv4"),
        (Clef::Soprano, "C1"),
        (Clef::MezzoSoprano, "C2"),
        (Clef::Baritone, "C5"),
    ];
    for (clef, code) in clefs {
        let score = score_of(vec![vec![staff(clef, vec![Measure::empty(4, 4)])]]);
        let text = serialize_kern(&score).expect("writes");
        assert!(text.contains(&format!("*clef{code}")), "{code}: {text}");
    }
    assert!(serialize_kern(&score_of(Vec::new())).is_err());
}
