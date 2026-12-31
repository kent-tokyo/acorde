//! RomanText files that cannot be read, the less common things a file may say, and writing an
//! analysis back.

use acorde_analysis::{RomanTextAnalysis, parse_romantext, write_romantext};

fn refused(text: &str, line: usize, message: &str) {
    let error = parse_romantext(text).expect_err(text);
    assert_eq!(error.line, line, "{text}: {error}");
    assert!(error.message.contains(message), "{text}: {error}");
}

fn reads_back(text: &str) -> RomanTextAnalysis {
    let analysis = parse_romantext(text).unwrap_or_else(|error| panic!("{text}: {error}"));
    let written = write_romantext(&analysis);
    parse_romantext(&written).unwrap_or_else(|error| panic!("{written}: {error}"));
    analysis
}

#[test]
fn unreadable_files_say_which_line_and_why() {
    refused("Composer: Nobody\n", 0, "no measure line");
    refused("m1 C: I\nm2-3-4 = m1\n", 2, "cannot read measure");
    refused("m1 b1.2.3.4 I\n", 1, "cannot read beat");
    refused("m1 b1. I\n", 1, "cannot read beat");
    refused("m1 b1.5. I\n", 1, "cannot read beat");
    refused("m1 b.5 I\n", 1, "cannot read beat");
    refused("m1 b2 I b2 V\n", 1, "");
    refused("m1 I b3 V b2 IV\n", 1, "too many chords");
    refused("m1\n", 1, "before any chord");
    refused("m1 C: I\nm2-3 = m1\n", 2, "cannot copy");
    refused("m1 C: I\nm2 = m1-2\n", 2, "cannot copy several");
    refused("m1 C: I\nm2 = m9\n", 2, "no measure 9");
    refused("m1 C: I\nm3-4 = m1-3\n", 2, "must match");
    refused("Sixth Minor: loud\nm1 I\n", 1, "cannot read Sixth Minor");
}

#[test]
fn minor_degree_rules_are_read_from_the_header() {
    for rule in [
        "flat",
        "sharp",
        "quality",
        "courtesy",
        "cautionary",
        "harmonic",
    ] {
        for tag in ["Sixth Minor", "Seventh Minor", "SixthMinor", "SeventhMinor"] {
            let analysis = reads_back(&format!("{tag}: {rule}\nm1 a: vi b3 vii\n"));
            assert_eq!(analysis.measures.len(), 1, "{tag} {rule}");
        }
    }
}

#[test]
fn meters_group_their_beats() {
    for written in [
        "4/4", "3/8", "6/8", "fast 3/4", "slow 6/8", "2+3/8", "x/4", "4/0",
    ] {
        let analysis = reads_back(&format!(
            "Time Signature: {written}\nm1 C: I\nm2 I b1.5 V\n"
        ));
        assert_eq!(analysis.measures.len(), 2, "{written}");
    }
}

#[test]
fn copies_gaps_pivots_pickups_and_marks_are_read() {
    let analysis = reads_back(
        "Composer: Nobody\nA note without a tag\n\nm0 b4 C: V\nm1 I G: IV\nm2 b2 V || b3 NC\n\
         m3var1 ignored\nm3 ||: KS-2 ?( nc b3 ?) ( I ) V/V :||\nm4 = m1\nm7 V7/V\n\
         m8-9 = m3-4\nm10a a: i b2 = V\nm11\nTime Signature: 3/4\nm12 b: iv b2 V65 b3 i\n\
         m13-14 = m11-12\n",
    );
    let numbers: Vec<i64> = analysis.measures.iter().map(|m| m.number).collect();
    assert_eq!(numbers, (0..=14).collect::<Vec<_>>());
    assert!(
        analysis.measures[1].events[0]
            .chord
            .as_ref()
            .unwrap()
            .pivot
            .is_some()
    );
    assert!(
        analysis.measures[3]
            .events
            .iter()
            .any(|e| e.chord.is_none())
    );
}

#[test]
fn an_unreadable_figure_keeps_its_place_without_a_chord() {
    let analysis = parse_romantext("m1 C: I b2 Qz b3 V\nm2 NotAFigure\n").unwrap();
    let chord = analysis.measures[0].events[1].chord.as_ref().unwrap();
    assert!(chord.figure.is_empty());
    assert!(chord.pitch_names().is_empty());
    assert!(chord.key_name().is_none());
    assert!(!write_romantext(&analysis).is_empty());
}
