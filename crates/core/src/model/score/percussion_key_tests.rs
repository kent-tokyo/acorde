use super::*;

#[test]
fn unpitched_chord_members_sound_their_kit_keys_by_display_position() {
    let mut part = Part::new("Drums", "Dr.");
    part.midi_channel = 9;
    let kit = |id: &str, key: u8, display: Pitch| PercussionInstrument {
        id: id.into(),
        name: None,
        midi_unpitched: Some(key),
        staff_position: Some(PercussionInstrument::display_position(&display)),
        notehead: None,
        preferred_voice: None,
        techniques: Vec::new(),
        midi_program: None,
    };
    part.percussion_instruments = vec![
        kit("kick", 35, Pitch::new(Step::F, 4)),
        kit("snare", 38, Pitch::new(Step::C, 5)),
    ];
    let mut note = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
    note.pitches.push(Pitch::new(Step::F, 4));
    note.is_unpitched = true;
    note.instrument_id = Some("snare".into());
    assert_eq!(part.percussion_key(&note, 0), Some(38));
    assert_eq!(part.percussion_key(&note, 1), Some(35));
    note.is_unpitched = false;
    assert_eq!(part.percussion_key(&note, 0), None);
    assert_eq!(
        PercussionInstrument::display_position(&Pitch::new(Step::B, 4)),
        0
    );
}
