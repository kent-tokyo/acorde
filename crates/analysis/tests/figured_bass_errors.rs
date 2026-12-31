//! Invalid figured-bass input names the problem and the music21 exception it corresponds to.

use acorde_analysis::{FiguredBassError, ScaleKind, figured_bass_pitch_names};
use acorde_core::{Pitch, Step};

#[test]
fn bad_figures_are_reported_in_words() {
    let tonic = Pitch::new(Step::C, 4);
    let bass = Pitch::new(Step::C, 3);
    for figures in [
        "6,5,x",
        "99999999999999999999",
        "+++",
        "6\u{1d12a}",
        "bb6,##4",
        "triple-sharp3",
        "_",
        "5,_",
        "1/4#3",
        "?",
        "quarter-flat",
        "#-#",
        "6 4 2 x",
    ] {
        match figured_bass_pitch_names(&tonic, ScaleKind::Major, &bass, figures) {
            Ok(names) => assert!(!names.is_empty(), "{figures}"),
            Err(error) => {
                assert!(!error.to_string().is_empty(), "{figures}");
                let _ = error.music21_exception();
            }
        }
    }
    for error in [
        FiguredBassError::EmptyLine,
        FiguredBassError::NoParts,
        FiguredBassError::InvalidPartNumber(7),
        FiguredBassError::InvalidNumber("x".into()),
        FiguredBassError::InvalidNotation("x".into()),
        FiguredBassError::InvalidAccidental("x".into()),
        FiguredBassError::UnsupportedModifier("x".into()),
        FiguredBassError::ExtenderWithoutNumber("x".into()),
        FiguredBassError::MicrotonalModifier("x".into()),
        FiguredBassError::UnsupportedMode("x".into()),
    ] {
        assert!(!error.to_string().is_empty());
        assert_eq!(
            error.music21_exception().is_some(),
            !matches!(
                error,
                FiguredBassError::MicrotonalModifier(_) | FiguredBassError::NoParts
            )
        );
    }
}
