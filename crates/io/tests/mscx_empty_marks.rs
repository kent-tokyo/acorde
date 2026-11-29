//! MuseScore chord marks written as empty elements read like their full forms.
#![cfg(feature = "mscz")]

use acorde_core::{Articulation, Duration, Note, Pitch, Score};
use acorde_io::{parse_mscx, serialize_mscx};

#[test]
fn empty_appoggiatura_arpeggio_and_tremolo_elements_mark_their_chord() {
    let mut score = Score::new("marks", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::from_midi(62, false), Duration::Quarter),
        Note::new(Pitch::from_midi(60, false), Duration::Quarter),
        Note::new(Pitch::from_midi(64, false), Duration::Quarter),
        Note::new(Pitch::from_midi(67, false), Duration::Quarter),
    ];
    let xml = serialize_mscx(&score).unwrap();
    let chord = "<Chord><durationType>";
    let mut chords = xml
        .match_indices(chord)
        .map(|(at, _)| at)
        .collect::<Vec<_>>();
    assert_eq!(chords.len(), 4, "{xml}");
    // Insert from the back so earlier offsets stay valid.
    chords.reverse();
    let mut edited = xml.clone();
    for (at, mark) in chords
        .into_iter()
        .zip(["<Tremolo/>", "<Arpeggio/>", "", "<appoggiatura/>"])
    {
        edited.insert_str(at + "<Chord>".len(), mark);
    }
    let restored = parse_mscx(&edited).unwrap();
    let voice = &restored.parts[0].staves[0].measures[0].voices[0];
    assert!(voice[0].is_grace && !voice[0].grace_slash, "{edited}");
    assert!(!voice[1].is_grace);
    assert_eq!(voice[2].arpeggiate, Some(true));
    assert!(voice[3].articulations.contains(&Articulation::Tremolo(1)));
}
