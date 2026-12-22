#[test]
fn localized_piano_names_get_the_implicit_brace() {
    for name in ["Piano", "Πιάνο", "Klavier", "ピアノ", "Harpsichord"] {
        let mut score = acorde_core::Score::template(acorde_core::ScoreTemplate::Piano);
        score.parts[0].name = name.to_owned();
        assert!(super::implicit_piano_brace(&score.parts[0]), "{name}");
    }
    let mut score = acorde_core::Score::template(acorde_core::ScoreTemplate::Piano);
    score.parts[0].name = "Organ".to_owned();
    assert!(!super::implicit_piano_brace(&score.parts[0]));
}

#[test]
fn lyrics_over_high_notes_below_widen_the_staff_gap() {
    use acorde_core::{Duration, Lyric, Note, Pitch, Step};
    let mut score = acorde_core::Score::template(acorde_core::ScoreTemplate::Piano);
    let mut sung = Note::new(Pitch::new(Step::G, 4), Duration::Whole);
    sung.lyric = Some(Lyric {
        placement_above: None,
        text: "Lied".to_owned(),
        syllabic: "single".to_owned(),
        extend: false,
    });
    score.parts[0].staves[0].measures[0].voices[0] = vec![sung];
    assert_eq!(super::required_lyric_staff_gaps(&score, 6.0), vec![6.0]);
    let high = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
    score.parts[0].staves[1].measures[0].voices[0] = vec![high];
    let unrelated_staff = score.parts[0].staves[1].clone();
    score.parts[0].staves.push(unrelated_staff);
    let gaps = super::required_lyric_staff_gaps(&score, 6.0);
    assert!(gaps[0] > 8.0);
    assert_eq!(gaps[1], 6.0);
    score.parts[0].staves[1].measures[0].voices[0][0].pitches[0].alter = -1;
    let altered_gaps = super::required_lyric_staff_gaps(&score, 6.0);
    assert!(altered_gaps[0] >= gaps[0] + 0.7);
    assert_eq!(altered_gaps[1], 6.0);
}
