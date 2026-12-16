#![cfg(all(feature = "musicxml", feature = "abc"))]

use acorde_core::{KeySignature, TimeSignature};
use acorde_io::{parse_abc, parse_musicxml, serialize_abc};

/// Opens in 3/4 with one sharp and changes to 4/4 with one flat in bar 2.
const METER_AND_KEY_CHANGE: &str = r#"<score-partwise version="4.0">
<part-list><score-part id="P1"><part-name>Melody</part-name></score-part></part-list>
<part id="P1">
<measure number="1"><attributes><divisions>1</divisions><key><fifths>1</fifths><mode>major</mode></key><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
<note><pitch><step>G</step><octave>4</octave></pitch><duration>3</duration><type>half</type><dot/></note></measure>
<measure number="2"><attributes><key><fifths>-1</fifths><mode>major</mode></key><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
<note><pitch><step>F</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure>
</part>
</score-partwise>"#;

fn time(numerator: u8, denominator: u8) -> TimeSignature {
    TimeSignature {
        numerator,
        denominator,
    }
}

fn key(fifths: i8) -> KeySignature {
    KeySignature {
        fifths,
        mode: "major".into(),
    }
}

#[test]
fn score_settings_hold_the_opening_signatures() {
    let score = parse_musicxml(METER_AND_KEY_CHANGE).expect("MusicXML parses");
    assert_eq!(score.settings.time_signature, time(3, 4));
    assert_eq!(score.settings.key_signature, key(1));
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(measures[0].time_sig, Some(time(3, 4)));
    assert_eq!(measures[1].time_sig, Some(time(4, 4)));
    assert_eq!(measures[1].key_sig, Some(key(-1)));
}

#[test]
fn abc_export_opens_in_the_first_meter_and_changes_inline() {
    let score = parse_musicxml(METER_AND_KEY_CHANGE).expect("MusicXML parses");
    let abc = serialize_abc(&score).expect("ABC serializes");
    assert!(abc.lines().any(|line| line == "M:3/4"), "{abc}");
    assert!(abc.lines().any(|line| line == "K:G"), "{abc}");
    assert!(abc.contains("|[M:4/4][K:F]"), "{abc}");

    let reread = parse_abc(&abc).expect("exported ABC parses");
    assert_eq!(reread.settings.time_signature, time(3, 4));
    let measures = &reread.parts[0].staves[0].measures;
    assert_eq!(measures[1].time_sig, Some(time(4, 4)));
}
