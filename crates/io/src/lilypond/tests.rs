use super::*;
use acorde_core::{Duration, Note, Pitch, Step, TupletInfo};

fn score_with(notes: Vec<Note>) -> Score {
    let mut score = Score::default();
    score.parts.clear();
    let mut part = Part::new("Flute", "Fl.");
    let mut staff = Staff::new(Clef::Treble);
    let mut measure = Measure::empty(4, 4);
    measure.voices[0] = notes;
    staff.measures.push(measure);
    part.staves.push(staff);
    score.parts.push(part);
    score
}

fn note(step: Step, alter: i8, duration: Duration) -> Note {
    Note::new(Pitch::with_alter(step, 4, alter), duration)
}

#[test]
fn writes_absolute_pitches_and_durations() {
    let text = serialize_lilypond(&score_with(vec![
        note(Step::C, 0, Duration::Quarter),
        note(Step::F, 1, Duration::Quarter),
        note(Step::B, -1, Duration::Half),
    ]))
    .expect("writes");
    assert!(text.contains("c'4 fis'4 bes'2"), "{text}");
    assert!(text.contains("\\time 4/4"));
    assert!(text.contains("\\key c \\major"));
    assert!(text.contains("instrumentName = \"Flute\""));
}

#[test]
fn groups_tuplets_and_pads_short_bars() {
    let mut triplet = note(Step::C, 0, Duration::Eighth);
    triplet.tuplet = Some(TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    });
    let text = serialize_lilypond(&score_with(vec![triplet; 3])).expect("writes");
    assert!(
        text.contains("\\tuplet 3/2 { c'8 c'8 c'8 } s1*3/4"),
        "{text}"
    );
}

#[test]
fn a_whole_rest_lasts_the_bar_in_any_meter() {
    let mut score = score_with(vec![Note::rest(Duration::Whole)]);
    score.parts[0].staves[0].measures[0].time_sig = Some(TimeSignature {
        numerator: 2,
        denominator: 4,
    });
    let text = serialize_lilypond(&score).expect("writes");
    assert!(text.contains("R1*1/2"), "{text}");
}

#[test]
fn key_names_follow_the_mode() {
    let key = |fifths, mode: &str| {
        key_command(&KeySignature {
            fifths,
            mode: mode.to_string(),
        })
    };
    assert_eq!(key(0, "major"), "\\key c \\major");
    assert_eq!(key(0, "minor"), "\\key a \\minor");
    assert_eq!(key(-1, "major"), "\\key f \\major");
    assert_eq!(key(4, "minor"), "\\key cis \\minor");
    assert_eq!(key(-5, "major"), "\\key des \\major");
    assert_eq!(key(1, "mixolydian"), "\\key d \\mixolydian");
}

#[test]
fn reports_what_it_cannot_write() {
    let mut cue = note(Step::C, 0, Duration::Quarter);
    cue.is_cue = true;
    let (_, diagnostics) = write_score(&score_with(vec![cue])).expect("writes");
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "lilypond.export-unsupported-cue")
    );
}
