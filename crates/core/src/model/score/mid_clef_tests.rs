use super::*;
use crate::{Command, JoinMeasuresCmd, ScoreEngine, SetMidMeasureClefsCmd, SplitMeasureCmd};

fn quarter_notes() -> Vec<Note> {
    [Step::C, Step::D, Step::E, Step::F]
        .into_iter()
        .map(|step| Note::new(Pitch::new(step, 4), Duration::Quarter))
        .collect()
}

fn change(beats: f64, clef: Clef) -> MidMeasureClef {
    MidMeasureClef {
        offset: MeasureLength::from_beats(beats).unwrap(),
        clef,
    }
}

#[test]
fn measure_length_from_beats_is_exact_for_tuplet_subdivisions() {
    let third = MeasureLength::from_beats(1.0 / 3.0).unwrap();
    assert_eq!((third.numerator, third.denominator), (1, 12));
    let two = MeasureLength::from_beats(2.0).unwrap();
    assert_eq!((two.numerator, two.denominator), (1, 2));
    assert!(MeasureLength::from_beats(0.0).is_none());
}

#[test]
fn clef_at_follows_mid_bar_changes_and_json_omits_an_empty_list() {
    let mut measure = Measure::empty(4, 4);
    let json = serde_json::to_string(&measure).unwrap();
    assert!(!json.contains("mid_clefs"));
    measure.mid_clefs = vec![change(2.0, Clef::Bass)];
    assert_eq!(measure.clef_at(&Clef::Treble, 1.0), Clef::Treble);
    assert_eq!(measure.clef_at(&Clef::Treble, 2.0), Clef::Bass);
    let restored: Measure =
        serde_json::from_str(&serde_json::to_string(&measure).unwrap()).unwrap();
    assert_eq!(restored.mid_clefs, measure.mid_clefs);
}

#[test]
fn validation_rejects_mid_bar_clefs_outside_the_bar_or_out_of_order() {
    let mut score = Score::new("clefs", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = quarter_notes();
    score.parts[0].staves[0].measures[0].mid_clefs =
        vec![change(2.0, Clef::Bass), change(1.0, Clef::Treble)];
    let errors = crate::validate(&score).errors;
    assert!(errors.iter().any(|error| matches!(
        error,
        crate::ValidationError::InvalidMidMeasureClef { index: 1, .. }
    )));
    score.parts[0].staves[0].measures[0].mid_clefs = vec![change(4.0, Clef::Bass)];
    assert!(!crate::validate(&score).errors.is_empty());
}

#[test]
fn command_split_join_diff_and_patch_keep_mid_bar_clefs() {
    let mut engine = ScoreEngine::new();
    engine.score.parts[0].staves[0].measures[0].voices[0] = quarter_notes();
    engine
        .apply(Command::SetMidMeasureClefs(SetMidMeasureClefsCmd {
            part_index: 0,
            staff_index: 0,
            measure_index: 0,
            clefs: vec![change(1.0, Clef::Bass), change(3.0, Clef::Alto)],
        }))
        .unwrap();
    let with_clefs = engine.score.clone();
    let plain = {
        let mut score = with_clefs.clone();
        score.parts[0].staves[0].measures[0].mid_clefs.clear();
        score
    };
    assert!(diff(&plain, &with_clefs).iter().any(|change| matches!(
        change,
        ScoreChange::MidMeasureClefsChanged { measure: 0, .. }
    )));
    let patched = apply_patch(&plain, &score_patch(&plain, &with_clefs)).unwrap();
    assert_eq!(
        patched.parts[0].staves[0].measures[0].mid_clefs,
        with_clefs.parts[0].staves[0].measures[0].mid_clefs
    );

    engine
        .apply(Command::SplitMeasure(SplitMeasureCmd {
            measure_index: 0,
            split_at_beats: 1.0,
        }))
        .unwrap();
    let measures = &engine.score.parts[0].staves[0].measures;
    assert!(measures[0].mid_clefs.is_empty());
    assert_eq!(measures[1].clef, Some(Clef::Bass));
    assert_eq!(measures[1].mid_clefs, vec![change(2.0, Clef::Alto)]);

    engine
        .apply(Command::JoinMeasures(JoinMeasuresCmd { measure_index: 0 }))
        .unwrap();
    let measure = &engine.score.parts[0].staves[0].measures[0];
    assert_eq!(
        measure.mid_clefs,
        vec![change(1.0, Clef::Bass), change(3.0, Clef::Alto)]
    );

    let invalid = engine.apply(Command::SetMidMeasureClefs(SetMidMeasureClefsCmd {
        part_index: 0,
        staff_index: 0,
        measure_index: 0,
        clefs: vec![change(0.0 + 5.0, Clef::Bass)],
    }));
    assert!(invalid.is_err());
}
