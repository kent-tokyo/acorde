use super::*;
use acorde_core::Barline;

#[test]
fn positions_keys_ties_and_lyrics() {
    let text = b"!NoteWorthyComposer(2.0)\r\n\
|AddStaff|Name:\"Voice\"\r\n\
|StaffInstrument|Patch:52|Trans:0\r\n\
|Lyric1|Text:\"Hal-le lu\"\r\n\
|Clef|Type:Treble\r\n\
|Key|Signature:F#\r\n\
|TimeSig|Signature:3/4\r\n\
|Note|Dur:Half|Pos:-3\r\n\
|Note|Dur:4th|Pos:#-4^\r\n\
|Bar\r\n\
|Note|Dur:4th|Pos:-4\r\n\
|Chord|Dur:4th,Dotted|Pos:-6,n-3\r\n\
|Note|Dur:8th|Pos:1\r\n\
|Bar|Style:MasterRepeatClose\r\n\
|Rest|Dur:Whole\r\n\
!NoteWorthyComposer-End\r\n";
    let report = parse_nwctxt_with_report(text).unwrap();
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let measures = &report.score.parts[0].staves[0].measures;
    assert_eq!(measures.len(), 3);
    let first = &measures[0].voices[0];
    // Third space below the middle line of the treble clef is F, sharp by the key.
    assert_eq!(first[0].pitches[0], Pitch::with_alter(Step::F, 4, 1));
    assert!(first[1].tie_start);
    let second = &measures[1].voices[0];
    // The tie keeps the sharp across the bar line.
    assert_eq!(second[0].pitches[0], Pitch::with_alter(Step::E, 4, 1));
    assert!(second[0].tie_end && second[0].lyric.is_none());
    assert_eq!(second[1].pitches[1], Pitch::new(Step::F, 4));
    assert_eq!(first[0].lyric.as_ref().unwrap().syllabic, "begin");
    assert_eq!(first[1].lyric.as_ref().unwrap().syllabic, "end");
    assert_eq!(measures[1].barline_right, Barline::RepeatEnd);
    assert!(measures[2].actual_length.is_none());
}

#[test]
fn binary_and_foreign_files_are_refused() {
    assert!(parse_nwctxt(b"[NWZ]\0xx").is_err());
    assert!(parse_nwctxt(b"hello").is_err());
}
