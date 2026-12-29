//! NoteWorthy Composer text import: staves, signs, flow marks, voices and lyrics.
#![cfg(feature = "nwc")]

use acorde_core::{Articulation, Barline, Clef, Dynamic, TimeSymbol, TupletBoundary};
use acorde_io::{ImportReport, parse_nwctxt, parse_nwctxt_with_report};

fn read(lines: &[&str]) -> ImportReport {
    let text = format!(
        "!NoteWorthyComposer(2.0)\r\n{}\r\n!NoteWorthyComposer-End\r\n",
        lines.join("\r\n")
    );
    parse_nwctxt_with_report(text.as_bytes()).expect("parses")
}

#[test]
fn reads_staff_settings_bars_and_flow() {
    let mut lines = vec![
        "|SongInfo|Title:x",
        "|AddStaff|Name:\"Clarinet\"|Label:\"Cl.\"",
        "|StaffInstrument|Patch:71|Trans:-2",
        "|Clef|Type:Alto|OctaveShift:Octave Down",
        "|Clef|Type:Tenor|OctaveShift:Octave Up",
        "|Clef|Type:Percussion",
        "|Clef|Type:Bass",
        "|Key|Signature:Bb,Eb",
        "|TimeSig|Signature:Common",
        "|Tempo|Tempo:60|Base:Half",
        "|Dynamic|Style:mf",
        "|TempoVariance|Style:Fermata",
        "|Note|Dur:4th,Staccato,Accent,Tenuto|Pos:0",
        "|Note|Dur:4th,Grace|Pos:1",
        "|Note|Dur:8th,Slur,Triplet=First|Pos:x2",
        "|Note|Dur:8th,Slur,Triplet|Pos:v2",
        "|Note|Dur:8th,Triplet=End|Pos:b3",
        "|Rest|Dur:4th",
        "|Ending|Endings:1,2",
        "|Flow|Style:Segno",
        "|Bar|Style:Double",
    ];
    for (bar, flow) in [
        ("SectionOpen", "Coda"),
        ("SectionClose", "Fine"),
        ("BrokenSingle", "ToCoda"),
        ("LocalRepeatOpen", "DaCapo"),
        ("LocalRepeatClose", "DCalFine"),
        ("Single", "DCalCoda"),
        ("Single", "DalSegno"),
        ("Single", "DSalFine"),
        ("Single", "DSalCoda"),
        ("Single", "Nothing"),
    ] {
        lines.push(Box::leak(format!("|Flow|Style:{flow}").into_boxed_str()));
        lines.push("|Note|Dur:Whole|Pos:0");
        lines.push(Box::leak(format!("|Bar|Style:{bar}").into_boxed_str()));
    }
    lines.extend([
        "|TimeSig|Signature:AllaBreve",
        "|Note|Dur:16th,DblDotted|Pos:0",
        "|Note|Dur:32nd|Pos:0",
        "|Note|Dur:64th|Pos:0",
        "|Bar",
        "|TimeSig|Signature:6/8",
    ]);
    for dynamic in ["ppp", "pp", "p", "mp", "f", "ff", "fff", "x"] {
        lines.push(Box::leak(
            format!("|Dynamic|Style:{dynamic}").into_boxed_str(),
        ));
        lines.push("|Note|Dur:8th|Pos:0");
    }
    let report = read(&lines);
    let part = &report.score.parts[0];
    assert_eq!(part.name, "Clarinet");
    assert_eq!(part.short_name, "Cl.");
    assert_eq!(part.midi_program, 71);
    let staff = &part.staves[0];
    assert_eq!(staff.transpose_semitones, -2);
    assert_eq!(staff.clef, Clef::Bass);
    let measures = &staff.measures;
    assert_eq!(measures[0].time_symbol, Some(TimeSymbol::Common));
    assert_eq!(measures[0].tempo, Some(120));
    assert_eq!(measures[0].barline_right, Barline::Double);
    let notes: Vec<_> = measures.iter().flat_map(|m| &m.voices[0]).collect();
    assert_eq!(notes[0].dynamic, Some(Dynamic::Mf));
    assert!(notes[0].articulations.contains(&Articulation::Fermata));
    assert!(notes[1].is_grace);
    assert!(notes[2].slur_start);
    assert_eq!(notes[2].tuplet_boundary, Some(TupletBoundary::Start));
    assert_eq!(notes[4].tuplet_boundary, Some(TupletBoundary::Stop));
    assert!(notes[4].slur_end);
    let navigation: Vec<_> = measures
        .iter()
        .filter_map(|m| m.navigation.as_deref())
        .collect();
    for wanted in [
        "Coda",
        "Fine",
        "ToCoda",
        "DaCapo",
        "DaCapoAlFine",
        "DaCapoAlCoda",
        "DalSegno",
        "DalSegnoAlFine",
        "DalSegnoAlCoda",
    ] {
        assert!(navigation.contains(&wanted), "{wanted} in {navigation:?}");
    }
    for wanted in [Barline::Final, Barline::Dashed, Barline::RepeatEnd] {
        assert!(
            measures.iter().any(|m| m.barline_right == wanted),
            "{wanted:?}"
        );
    }
    assert!(
        measures
            .iter()
            .any(|m| m.barline_left == Barline::RepeatStart)
    );
    assert!(measures.iter().any(|m| m.volta.is_some()));
    assert!(
        measures
            .iter()
            .any(|m| m.time_symbol == Some(TimeSymbol::Cut))
    );
}

#[test]
fn reads_second_stems_and_hyphenated_lyrics() {
    let report = read(&[
        "|AddStaff|Name:\"S\"",
        "|Lyric1|Text:\"a-b-c d_ \\\"e\\\"\"",
        "|Note|Dur:4th|Pos:0",
        "|Note|Dur:4th|Pos:0",
        "|Note|Dur:4th|Pos:0",
        "|Chord|Dur:4th|Pos:1|Dur2:4th|Pos2:-4",
        "|Note|Dur:4th|Pos:0",
        "|Note|Dur:4th|Pos:0",
        "|Bar",
        "|Chord|Dur:Half|Pos:1|Dur2:4th|Pos2:-4",
        "|RestChord|Dur:4th|Dur2:4th|Pos2:-5",
        "|Bar",
        "|Chord|Dur:8th|Pos:1|Dur2:Half|Pos2:-4",
        "|Chord|Dur:8th|Pos:1|Dur2:8th|Pos2:-4",
        "|Bar",
        "|AddStaff|Name:\"T\"",
        "|Note|Dur:Whole|Pos:0",
    ]);
    assert_eq!(report.score.parts.len(), 2);
    let first = &report.score.parts[0].staves[0].measures[0];
    let text: Vec<_> = first.voices[0]
        .iter()
        .filter_map(|n| {
            n.lyric
                .as_ref()
                .map(|l| (l.text.clone(), l.syllabic.clone(), l.extend))
        })
        .collect();
    assert_eq!(text[0], ("a".into(), "begin".into(), false));
    assert_eq!(text[1], ("b".into(), "middle".into(), false));
    assert_eq!(text[2], ("c".into(), "end".into(), false));
    assert_eq!(text[3], ("d".into(), "single".into(), true));
    assert_eq!(text[4].0, "\"e\"");
    assert!(first.voices[1].iter().any(|n| !n.is_rest));
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "nwc.overlapping-voice"),
        "{:?}",
        report.diagnostics
    );
}

#[test]
fn reports_what_it_leaves_out() {
    let report = read(&[
        "|AddStaff",
        "|Text|Text:\"x\"",
        "|TimeSig|Signature:4/3",
        "|Note|Dur:128th|Pos:0",
        "|Note|Dur:4th|Pos:zz",
        "|Note|Dur:4th|Pos:0",
        "no pipe",
    ]);
    let got: Vec<_> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
    for wanted in [
        "nwc.unsupported-object",
        "nwc.unsupported-time",
        "nwc.unsupported-duration",
    ] {
        assert!(got.contains(&wanted), "{wanted} in {got:?}");
    }
}

#[test]
fn refuses_files_without_notes_or_header() {
    assert!(parse_nwctxt(b"!NoteWorthyComposer(2.0)\n|AddStaff\n").is_err());
    assert!(parse_nwctxt(b"[NoteWorthy ArtWare]").is_err());
    assert!(parse_nwctxt(b"\xef\xbb\xbf!NoteWorthyComposer\n|Note|Dur:4th|Pos:0\n").is_err());
}
