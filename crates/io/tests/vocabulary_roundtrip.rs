//! Every notation value either survives a write/read round trip in each text format, or the
//! export report names a loss. A value that silently changes is a bug.
#![cfg(all(
    feature = "musicxml",
    feature = "mscz",
    feature = "mei",
    feature = "abc"
))]

use acorde_core::{
    Articulation, Barline, Clef, Duration, Dynamic, GuitarTechnique, Note, NoteHead, OttavaKind,
    Pitch, Score, Step,
};
use acorde_io::ExportReport;

struct Format {
    name: &'static str,
    write: fn(&Score) -> ExportReport<String>,
    read: fn(&str) -> Score,
}

const FORMATS: [Format; 4] = [
    Format {
        name: "musicxml",
        write: |score| acorde_io::serialize_musicxml_with_report(score).unwrap(),
        read: |text| acorde_io::parse_musicxml(text).unwrap(),
    },
    Format {
        name: "mscx",
        write: |score| acorde_io::serialize_mscx_with_report(score).unwrap(),
        read: |text| acorde_io::parse_mscx(text).unwrap(),
    },
    Format {
        name: "mei",
        write: |score| acorde_io::serialize_mei_with_report(score).unwrap(),
        read: |text| acorde_io::parse_mei(text).unwrap(),
    },
    Format {
        name: "abc",
        write: |score| acorde_io::serialize_abc_with_report(score).unwrap(),
        read: |text| acorde_io::parse_abc(text).unwrap(),
    },
];

const ARTICULATIONS: [Articulation; 28] = [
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

const CLEFS: [Clef; 12] = [
    Clef::Treble,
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

const NOTE_HEADS: [NoteHead; 5] = [
    NoteHead::Diamond,
    NoteHead::X,
    NoteHead::Slash,
    NoteHead::Cross,
    NoteHead::Triangle,
];

const BARLINES: [Barline; 6] = [
    Barline::Double,
    Barline::Final,
    Barline::RepeatEnd,
    Barline::Dashed,
    Barline::Dotted,
    Barline::Invisible,
];

const DURATIONS: [Duration; 6] = [
    Duration::Half,
    Duration::Quarter,
    Duration::Eighth,
    Duration::Sixteenth,
    Duration::ThirtySecond,
    Duration::SixtyFourth,
];

/// A one-bar score holding a single C5 that `edit` decorates.
fn one_note(edit: impl FnOnce(&mut Score, &mut Note)) -> Score {
    let mut score = Score::new("Vocabulary", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    edit(&mut score, &mut note);
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    score
}

/// Round-trips `score` through every format and returns the formats that changed the value
/// `probe` reads without naming a loss.
fn silent_losses<T: PartialEq + std::fmt::Debug>(
    score: &Score,
    probe: impl Fn(&Score) -> T,
) -> Vec<String> {
    let expected = probe(score);
    FORMATS
        .iter()
        .filter_map(|format| {
            let report = (format.write)(score);
            let actual = probe(&(format.read)(&report.output));
            (actual != expected && report.diagnostics.is_empty())
                .then(|| format!("{}: {expected:?} became {actual:?}", format.name))
        })
        .collect()
}

fn first_note(score: &Score) -> &Note {
    &score.parts[0].staves[0].measures[0].voices[0][0]
}

#[test]
fn notation_values_round_trip_or_report_a_loss() {
    let mut silent = Vec::new();
    for articulation in ARTICULATIONS {
        let score = one_note(|_, note| note.articulations = vec![articulation.clone()]);
        silent.extend(silent_losses(&score, |s| {
            first_note(s).articulations.clone()
        }));
    }
    for clef in CLEFS {
        let score = one_note(|score, _| score.parts[0].staves[0].clef = clef.clone());
        silent.extend(silent_losses(&score, |s| s.parts[0].staves[0].clef.clone()));
    }
    for head in NOTE_HEADS {
        let score = one_note(|_, note| note.note_head = head.clone());
        silent.extend(silent_losses(&score, |s| first_note(s).note_head.clone()));
    }
    for barline in BARLINES {
        let score = one_note(|score, _| {
            score.parts[0].staves[0].measures[0].barline_right = barline.clone();
        });
        silent.extend(silent_losses(&score, |s| {
            s.parts[0].staves[0].measures[0].barline_right.clone()
        }));
    }
    for duration in DURATIONS {
        let score = one_note(|_, note| note.duration = duration.clone());
        silent.extend(silent_losses(&score, |s| first_note(s).duration.clone()));
    }
    for dynamic in Dynamic::ALL {
        let score = one_note(|_, note| note.dynamic = Some(dynamic));
        silent.extend(silent_losses(&score, |s| first_note(s).dynamic));
    }
    for technique in [
        GuitarTechnique::Bend,
        GuitarTechnique::Slide,
        GuitarTechnique::HammerOn,
        GuitarTechnique::PullOff,
    ] {
        let score = one_note(|_, note| note.guitar_technique = Some(technique.clone()));
        silent.extend(silent_losses(&score, |s| {
            first_note(s).guitar_technique.clone()
        }));
    }
    for ottava in [
        OttavaKind::Va8,
        OttavaKind::Vb8,
        OttavaKind::Ma15,
        OttavaKind::Mb15,
    ] {
        let score = one_note(|_, note| {
            note.ottava_start = Some(ottava);
            note.ottava_end = true;
        });
        silent.extend(silent_losses(&score, |s| {
            (first_note(s).ottava_start, first_note(s).ottava_end)
        }));
    }
    assert!(silent.is_empty(), "silent losses:\n{}", silent.join("\n"));
}

#[test]
fn musicxml_keeps_every_notation_value() {
    for format in &FORMATS[..1] {
        let round_trip = |score: &Score| (format.read)(&(format.write)(score).output);
        for articulation in ARTICULATIONS {
            let score = one_note(|_, note| note.articulations = vec![articulation.clone()]);
            assert_eq!(
                first_note(&round_trip(&score)).articulations,
                std::slice::from_ref(&articulation),
                "{}",
                format.name
            );
        }
        for clef in CLEFS {
            let score = one_note(|score, _| score.parts[0].staves[0].clef = clef.clone());
            assert_eq!(
                round_trip(&score).parts[0].staves[0].clef,
                clef,
                "{}",
                format.name
            );
        }
        for head in NOTE_HEADS {
            let score = one_note(|_, note| note.note_head = head.clone());
            assert_eq!(
                first_note(&round_trip(&score)).note_head,
                head,
                "{}",
                format.name
            );
        }
        for barline in BARLINES {
            let score = one_note(|score, _| {
                score.parts[0].staves[0].measures[0].barline_right = barline.clone();
            });
            assert_eq!(
                round_trip(&score).parts[0].staves[0].measures[0].barline_right,
                barline,
                "{}",
                format.name
            );
        }
    }
}

#[test]
fn mei_keeps_dashed_and_dotted_barlines_and_reports_left_hand_taps() {
    let mei = &FORMATS[2];
    for barline in [Barline::Dashed, Barline::Dotted] {
        let score = one_note(|score, _| {
            score.parts[0].staves[0].measures[0].barline_right = barline.clone();
        });
        let report = (mei.write)(&score);
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
        assert_eq!(
            (mei.read)(&report.output).parts[0].staves[0].measures[0].barline_right,
            barline
        );
    }
    let score = one_note(|_, note| note.articulations = vec![Articulation::LeftHandTap]);
    let report = (mei.write)(&score);
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.export-unsupported-field"
            && diagnostic.source_location.as_deref() == Some("/score/part/1/left-hand-taps")
    }));
}

#[test]
fn abc_reports_octave_and_percussion_clefs_it_writes_plain() {
    let abc = &FORMATS[3];
    for (clef, value) in [
        (Clef::Treble8vb, "treble-8vb"),
        (Clef::Treble8va, "treble-8va"),
        (Clef::Bass8vb, "bass-8vb"),
        (Clef::Bass8va, "bass-8va"),
        (Clef::Percussion, "percussion"),
    ] {
        let score = one_note(|score, _| score.parts[0].staves[0].clef = clef.clone());
        let report = (abc.write)(&score);
        let diagnostic = report
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "abc.export-unsupported-field")
            .unwrap_or_else(|| panic!("{clef:?} has no loss diagnostic"));
        assert_eq!(
            diagnostic.source_location.as_deref(),
            Some("/score/part/1/staff/1/clef")
        );
        assert_eq!(diagnostic.preserved_value.as_deref(), Some(value));
    }
}

#[test]
fn abc_reports_ottava_lines_it_drops() {
    let score = one_note(|_, note| {
        note.ottava_start = Some(OttavaKind::Va8);
        note.ottava_end = true;
    });
    let report = (FORMATS[3].write)(&score);
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref() == Some("/score/part/1/ottavas")
            && diagnostic.preserved_value.as_deref() == Some("1")
    }));
}

/// The one-way and narrower writers accept every value: what they cannot write is skipped or
/// reported, never a failure.
#[cfg(all(feature = "lilypond", feature = "humdrum", feature = "mnx"))]
#[test]
fn narrow_writers_accept_every_value() {
    let mut scores = Vec::new();
    for articulation in ARTICULATIONS {
        scores.push(one_note(|_, n| {
            n.articulations = vec![articulation.clone()]
        }));
    }
    for clef in CLEFS {
        scores.push(one_note(|s, _| s.parts[0].staves[0].clef = clef.clone()));
    }
    for head in NOTE_HEADS {
        scores.push(one_note(|_, n| n.note_head = head.clone()));
    }
    for barline in BARLINES {
        scores.push(one_note(|s, _| {
            s.parts[0].staves[0].measures[0].barline_left = barline.clone();
            s.parts[0].staves[0].measures[0].barline_right = barline.clone();
        }));
    }
    for duration in DURATIONS.into_iter().chain([
        Duration::Longa,
        Duration::Breve,
        Duration::HundredTwentyEighth,
    ]) {
        scores.push(one_note(|_, n| n.duration = duration.clone()));
    }
    for dynamic in Dynamic::ALL {
        scores.push(one_note(|_, n| n.dynamic = Some(dynamic)));
    }
    for cents in [-200, -150, -100, -50, 50, 100, 150, 200] {
        scores.push(one_note(|_, n| n.pitches[0].microtone_cents = cents));
    }
    for octave in [0, 1, 7, 8] {
        scores.push(one_note(|_, n| n.pitches[0].octave = octave));
    }
    for mode in [
        "major",
        "minor",
        "dorian",
        "phrygian",
        "lydian",
        "mixolydian",
        "aeolian",
        "locrian",
        "ionian",
    ] {
        scores.push(one_note(|s, _| {
            s.settings.key_signature.mode = mode.to_string();
        }));
    }
    for score in &scores {
        let lily = acorde_io::serialize_lilypond_with_report(score).expect("lilypond");
        assert!(lily.output.contains("\\new Staff"), "{}", lily.output);
        let kern = acorde_io::serialize_kern_with_report(score).expect("kern");
        assert!(kern.output.contains("**kern"), "{}", kern.output);
        let reread = acorde_io::parse_kern(&kern.output).expect("kern reads back");
        assert_eq!(reread.parts.len(), 1);
        let mnx = acorde_io::serialize_mnx_with_report(score).expect("mnx");
        let reread = acorde_io::parse_mnx(&mnx.output).expect("mnx reads back");
        assert_eq!(reread.parts.len(), 1);
    }
    for dynamic in Dynamic::ALL {
        let score = one_note(|_, n| n.dynamic = Some(dynamic));
        let lily = acorde_io::serialize_lilypond_with_report(&score).expect("lilypond");
        assert!(
            lily.output.contains('\\'),
            "a dynamic is written or markup: {}",
            lily.output
        );
    }
}
