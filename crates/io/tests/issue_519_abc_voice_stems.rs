#![cfg(feature = "abc")]

use acorde_core::{Note, Score};
use acorde_io::parse_abc;

const SHARED_BASS_STAFF: &str = "X:1\nM:2/4\nL:1/8\n%%score (upper lower)\nK:C\n\
V:upper clef=bass stem=up\n[E,G,C] z [F,A,C] z | E,F,G,A, |]\n\
V:lower clef=bass stem=down\nC, z G,, z | C,D,E,F, |]\n";

fn notes(score: &Score) -> Vec<(usize, &Note)> {
    score.parts[0].staves[0]
        .measures
        .iter()
        .flat_map(|measure| measure.voices.iter().enumerate())
        .flat_map(|(voice, notes)| notes.iter().map(move |note| (voice, note)))
        .collect()
}

#[test]
fn voice_stem_attribute_sets_each_pitched_note_in_its_own_voice() {
    let score = parse_abc(SHARED_BASS_STAFF).expect("ABC parses");
    assert_eq!(
        score.parts.len(),
        1,
        "%%score (upper lower) shares one staff"
    );
    let all = notes(&score);
    assert!(all.iter().any(|(voice, _)| *voice == 1), "two voices");
    for (voice, note) in all {
        let expected = if note.is_rest {
            None
        } else if voice == 0 {
            Some(true)
        } else {
            Some(false)
        };
        assert_eq!(note.stem_up, expected, "voice {voice}: {note:?}");
    }
}

#[test]
fn stem_attribute_keeps_pitches_durations_and_onsets() {
    let without = SHARED_BASS_STAFF
        .replace(" stem=up", "")
        .replace(" stem=down", "");
    let auto = parse_abc(&without).expect("auto ABC parses");
    let fixed = parse_abc(SHARED_BASS_STAFF).expect("ABC parses");
    let key = |score: &Score| {
        notes(score)
            .into_iter()
            .map(|(voice, note)| {
                (
                    voice,
                    note.is_rest,
                    note.duration.clone(),
                    note.dot_count,
                    note.pitches.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(key(&auto), key(&fixed));
    assert!(notes(&auto).iter().all(|(_, note)| note.stem_up.is_none()));
}

#[test]
fn omitted_or_auto_stem_does_not_leak_between_voices() {
    let abc = "X:1\nM:2/4\nL:1/4\nK:C\nV:1 stem=up\nC D|\nV:2\nE F|\nV:3 stem=auto\nG A|\n";
    let score = parse_abc(abc).expect("ABC parses");
    assert_eq!(score.parts.len(), 3);
    let stems = |part: usize| {
        score.parts[part].staves[0]
            .measures
            .iter()
            .flat_map(|measure| measure.voices.iter().flatten())
            .map(|note| note.stem_up)
            .collect::<Vec<_>>()
    };
    assert_eq!(stems(0), [Some(true), Some(true)]);
    assert_eq!(stems(1), [None, None]);
    assert_eq!(stems(2), [None, None]);
}
