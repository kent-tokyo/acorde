//! A MIDI file's system-exclusive events and note-ons that never end are reported at the event
//! that holds them.
#![cfg(feature = "midi")]

#[test]
fn sysex_and_unended_notes_are_reported_at_their_events() {
    let track: &[u8] = &[
        0x00, 0xF0, 0x05, 0x7E, 0x7F, 0x09, 0x01, 0xF7, // GM system on
        0x00, 0x90, 0x3C, 0x64, // note on C4, never released
        0x83, 0x60, 0xFF, 0x2F, 0x00, // end of track one quarter later
    ];
    let mut data = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk".to_vec();
    data.extend_from_slice(&(track.len() as u32).to_be_bytes());
    data.extend_from_slice(track);
    let report = acorde_io::parse_midi_with_report(&data).unwrap();
    let located: Vec<_> = report
        .diagnostics
        .iter()
        .map(|d| (d.code.as_str(), d.source_location.as_deref().unwrap_or("")))
        .collect();
    assert!(
        located.contains(&("midi.unsupported-system-event", "/tracks/0/events/0@tick=0")),
        "{located:?}"
    );
    assert!(
        located.contains(&(
            "midi.unmatched-note-on",
            "/tracks/0/events/1@tick=0@channel=0@key=60"
        )),
        "{located:?}"
    );
}

/// A timecode (SMPTE) division has no beat, so its ticks are read at 480 per quarter note.
#[test]
fn timecode_division_reads_ticks_at_480_per_quarter() {
    let track: &[u8] = &[
        0x00, 0x90, 0x3C, 0x64, // note on C4
        0x83, 0x60, 0x80, 0x3C, 0x00, // note off 480 ticks later
        0x00, 0xFF, 0x2F, 0x00,
    ];
    // Division 0xE728: -25 frames per second, 40 ticks per frame.
    let mut data = b"MThd\0\0\0\x06\0\0\0\x01\xE7\x28MTrk".to_vec();
    data.extend_from_slice(&(track.len() as u32).to_be_bytes());
    data.extend_from_slice(track);
    let score = acorde_io::parse_midi(&data).unwrap();
    let first = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(first.pitches[0].to_midi(), 60);
    assert_eq!(first.beats(), 1.0);
}
