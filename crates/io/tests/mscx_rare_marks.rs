//! MuseScore marks that are written rarely: rehearsal marks inside a bar, every navigation
//! marker and jump, tempo symbols, clefs and stem directions.
#![cfg(feature = "mscz")]

use acorde_io::{parse_mscx, serialize_mscx};

fn mscx(voice: &str, extra_measures: &str) -> String {
    format!(
        r#"<museScore version="4.20"><Score><Division>480</Division>
<Part><Staff id="1"/><trackName>P</trackName></Part>
<Staff id="1"><Measure><voice>{voice}</voice></Measure>{extra_measures}</Staff></Score></museScore>"#
    )
}

fn chord(extra: &str) -> String {
    format!(
        "<Chord>{extra}<durationType>quarter</durationType><Note><pitch>60</pitch>\
         <tpc>14</tpc></Note></Chord>"
    )
}

#[test]
fn every_jump_and_marker_becomes_a_navigation_mark() {
    let markers = [
        "segno",
        "varsegno",
        "codab",
        "varcoda",
        "codetta",
        "fine",
        "coda",
        "tocoda",
        "tocodasym",
        "unknown",
    ];
    let jumps = [
        ("start", "fine", ""),
        ("start", "coda", "codab"),
        ("start", "end", ""),
        ("segno", "fine", ""),
        ("segno", "coda", "codab"),
        ("segno", "end", ""),
    ];
    let mut measures = String::new();
    for marker in markers {
        measures += &format!(
            "<Measure><Marker><label>{marker}</label></Marker><voice>{}</voice></Measure>",
            chord("")
        );
    }
    for (to, until, continue_at) in jumps {
        measures += &format!(
            "<Measure><voice>{}</voice><Jump><jumpTo>{to}</jumpTo><playUntil>{until}</playUntil>\
             <continueAt>{continue_at}</continueAt></Jump></Measure>",
            chord("")
        );
    }
    // A marker and a jump in one bar keep the jump as words.
    measures += &format!(
        "<Measure><Marker><label>segno</label></Marker><voice>{}</voice>\
         <Jump><jumpTo>start</jumpTo><playUntil>end</playUntil></Jump></Measure>",
        chord("")
    );
    let score = parse_mscx(&mscx(&chord(""), &measures)).unwrap();
    let written = serialize_mscx(&score).unwrap();
    assert!(written.contains("Jump"));
    assert!(written.contains("Marker"));
}

#[test]
fn tempo_symbols_rehearsal_marks_clefs_and_stems_are_read() {
    let mut voice = String::from(
        "<Clef><concertClefType>TAB</concertClefType></Clef>\
         <Tempo><tempo>1.5</tempo><visible>0</visible>\
         <text><sym>metNoteQuarterUp</sym><sym>metAugmentationDot</sym> = 90</text></Tempo>\
         <Tempo><tempo>2</tempo><text>(<sym>metNoteHalfUp</sym> = 60)</text></Tempo>\
         <Tempo><tempo>2</tempo><text><sym>metNoteWhole</sym> = 30</text></Tempo>\
         <Tempo><tempo>2</tempo><text><sym>metNote8thUp</sym> = 120</text></Tempo>\
         <Tempo><tempo>2</tempo><text><sym>metNote16thUp</sym> = 200</text></Tempo>",
    );
    for name in [
        "m", "7", "maj7", "maj", "min7", "min", "m7", "dim", "dim7", "aug", "sus2", "sus4", "m7b5",
        "add9", "madd9", "6", "m6", "69",
    ] {
        voice += &format!("<Harmony><root>14</root><name>{name}</name></Harmony>");
        voice += &chord("");
    }
    voice += &chord("<stemDirection>up</stemDirection><BeamMode>begin</BeamMode>");
    voice += "<RehearsalMark><text>B</text></RehearsalMark>";
    voice += &chord("<stemDirection>down</stemDirection><BeamMode>mid</BeamMode>");
    voice += &chord("<stemDirection>auto</stemDirection><BeamMode>no</BeamMode>");
    voice += "<Breath><symbol>caesura</symbol></Breath><Breath><symbol>breathMarkComma</symbol></Breath>";
    voice += "<Beam><StemDirection>down</StemDirection></Beam>";
    voice += &chord("<BeamMode>end</BeamMode>");
    for style in [
        "chord symbol",
        "rehearsal mark",
        "technique",
        "lyric",
        "other",
    ] {
        voice += &format!("<StaffText><style>{style}</style><text>{style}</text></StaffText>");
    }
    let score = parse_mscx(&mscx(&voice, "")).unwrap();
    let written = serialize_mscx(&score).unwrap();
    assert!(parse_mscx(&written).is_ok());
}
