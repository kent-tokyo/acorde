//! Regressions for input that used to panic or inject markup.
#![cfg(all(feature = "musicxml", feature = "midi", feature = "abc"))]

fn musicxml(attributes: &str, extra: &str) -> String {
    format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>A</part-name></score-part>\
         </part-list><part id=\"P1\"><measure number=\"4294967295\"><attributes><divisions>1</divisions>\
         {attributes}<time><beats>4</beats><beat-type>4</beat-type></time></attributes>\
         <note{extra}><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration>\
         <type>whole</type></note></measure><measure><note><rest/><duration>4</duration></note>\
         </measure></part></score-partwise>"
    )
}

#[test]
fn key_mode_is_escaped_on_export() {
    let xml = musicxml(
        "<key><fifths>0</fifths><mode>a&lt;/mode&gt;&lt;x/&gt;</mode></key>",
        "",
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let out = acorde_io::serialize_musicxml(&score).unwrap();
    assert!(!out.contains("<x/>"), "{out}");
}

#[test]
fn out_of_range_part_values_export_without_overflow() {
    let mut score = acorde_io::parse_musicxml(&musicxml("", "")).unwrap();
    score.parts[0].midi_channel = u8::MAX;
    score.parts[0].midi_program = u8::MAX;
    score.settings.key_signature.fifths = i8::MIN;
    let out = acorde_io::serialize_musicxml(&score).unwrap();
    assert!(out.contains("<midi-channel>16</midi-channel>"));
    assert!(out.contains("<midi-program>128</midi-program>"));
    acorde_io::serialize_abc(&score).unwrap();
}

#[test]
fn extreme_abc_octave_exports_without_overflow() {
    let mut score = acorde_io::parse_abc("X:1\nM:4/4\nL:1/4\nK:C\nC D E F|\n").unwrap();
    score.parts[0].staves[0].measures[0].voices[0][0].pitches[0].octave = i8::MIN;
    let _ = acorde_io::serialize_abc(&score);
}

#[test]
fn midi_time_signature_with_huge_denominator_is_ignored() {
    // Format 0, one track: a time signature of 4 / 2^200, one note, end of track.
    let track: &[u8] = &[
        0, 0xFF, 0x58, 4, 4, 200, 24, 8, 0, 0x90, 60, 64, 0x60, 0x80, 60, 0, 0, 0xFF, 0x2F, 0,
    ];
    let mut data = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk".to_vec();
    data.extend_from_slice(&(track.len() as u32).to_be_bytes());
    data.extend_from_slice(track);
    let score = acorde_io::parse_midi(&data).unwrap();
    assert_eq!(score.settings.time_signature.denominator, 4);
}

#[test]
#[cfg(feature = "mei")]
fn non_ascii_mei_key_signature_does_not_panic() {
    let mei = "<mei><music><body><mdiv><score><scoreDef keysig=\"é\"><staffGrp><staffDef n=\"1\" \
               lines=\"5\"/></staffGrp></scoreDef><section><measure n=\"1\"><staff n=\"1\"><layer n=\"1\">\
               <note pname=\"c\" oct=\"4\" dur=\"1\"/></layer></staff></measure></section></score>\
               </mdiv></body></music></mei>";
    let _ = acorde_io::parse_mei(mei);
}
