use super::*;
use acorde_core::Barline;

/// A record with the note value, stem and marks in their columns.
fn line(pitch: &str, duration: u32, tie: &str, kind: &str, marks: &str) -> String {
    format!("{pitch:<5}{duration:>3}{tie:<8}{kind:<15}{marks}")
}

#[test]
fn columns_voices_chords_and_transposition() {
    let text = [
        "WK#:1       MV#:1".to_string(),
        "source".to_string(),
        "Quintet".to_string(),
        "Trio".to_string(),
        "Clarinet in A".to_string(),
        "$  K:-1   Q:2   T:3/4   X:-11   C:4".to_string(),
        line("C5", 2, "-", "q", "("),
        line(" E5", 2, "", "q", ""),
        line("C5", 4, "", "h", ")"),
        "back   6".to_string(),
        line("Bf3", 6, "", "h.", ""),
        "mheavy2            :|".to_string(),
        line("rest", 6, "", "", ""),
        "/END".to_string(),
    ]
    .join("\n");
    let report = parse_musedata_with_report(text.as_bytes()).unwrap();
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    assert_eq!(report.score.metadata.title, "Quintet, Trio");
    let part = &report.score.parts[0];
    assert_eq!(part.name, "Clarinet in A");
    let staff = &part.staves[0];
    assert_eq!(staff.transpose_semitones, -3);
    let first = &staff.measures[0];
    assert_eq!(first.voices[0].len(), 2);
    assert_eq!(first.voices[0][0].pitches.len(), 2);
    assert!(first.voices[0][0].tie_start && first.voices[0][1].tie_end);
    assert_eq!(
        first.voices[1][0].pitches[0],
        Pitch::with_alter(Step::B, 3, -1)
    );
    assert_eq!(first.voices[1][0].dot_count, 1);
    assert_eq!(first.barline_right, Barline::RepeatEnd);
    assert_eq!(staff.measures[1].voices[0][0].duration, Duration::Whole);
    assert!(staff.measures[1].actual_length.is_none());
}

#[test]
fn codes() {
    assert_eq!(base40_semitones(-11), Some(-3));
    assert_eq!(base40_semitones(23), Some(7));
    assert_eq!(base40_semitones(-6), Some(-2));
    assert_eq!(read_clef(22), Some(Clef::Bass));
    assert_eq!(read_clef(13), Some(Clef::Alto));
    assert!(parse_musedata(b"hello").is_err());
}
