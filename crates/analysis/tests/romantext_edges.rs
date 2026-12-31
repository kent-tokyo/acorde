//! Malformed RomanText is refused with its line, and the less common constructs are read and
//! written back.

use acorde_analysis::{parse_romantext, write_romantext};

fn refused(text: &str, expected: &str) {
    let error = parse_romantext(text).expect_err(expected).to_string();
    assert!(error.contains(expected), "{text:?}: {error}");
}

#[test]
fn malformed_lines_name_what_could_not_be_read() {
    refused("m1 C: I b2.5.5.5 V", "cannot read beat");
    refused("m1 C: I b2. V", "cannot read beat");
    refused("m1 C: I b2.5. V", "cannot read beat");
    refused("m1 C: I\nm2-3 = m1", "cannot copy one measure");
    refused("m1 C: I\nm2 = m1-1", "cannot copy several");
    refused("m1 C: I\nm2 = m9", "no measure 9 to copy");
    refused("m1 C: I\nm2 V\nm3-5 = m1-2", "must match and not overlap");
    refused("m1 C: I\nSixthMinor: maybe\nm2 V", "cannot read");
}

#[test]
fn every_minor_rule_and_the_less_common_tokens_are_accepted() {
    for rule in [
        "flat",
        "sharp",
        "quality",
        "courtesy",
        "cautionary",
        "harmonic",
    ] {
        for tag in ["SixthMinor", "Seventh Minor"] {
            let text = format!("{tag}: {rule}\nm1 a: i b2 vi b3 vii");
            let analysis = parse_romantext(&text).expect("rule");
            assert_eq!(analysis.measures.len(), 1, "{text}");
        }
    }
    let analysis = parse_romantext(
        "Composer: Someone\nTime Signature: 3/4\nm1 G: I ( b2 V ) || b3 ?(x I\n\
         m2var1 G: IV\nm2 ||: KS1 ii b2.33 V b3.67 I :||\nm4 NC\nm5 = m2\nm6-7 = m1-2\n",
    )
    .expect("analysis");
    let numbers: Vec<i64> = analysis.measures.iter().map(|m| m.number).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 7]);
    let written = write_romantext(&analysis);
    assert!(written.starts_with("Composer: Someone\n"), "{written}");
    assert!(written.contains("Time Signature: 3/4"), "{written}");
    let reread = parse_romantext(&written).expect("round trip");
    assert_eq!(reread.measures.len(), analysis.measures.len());
}

#[test]
fn beats_in_thirds_and_sixths_are_written_as_they_are_read() {
    let analysis = parse_romantext(
        "Time Signature: 2/4\nm1 C: I b1.17 V b1.33 I b1.67 V b1.83 I b2 V b2.25 I",
    )
    .expect("analysis");
    let written = write_romantext(&analysis);
    for label in ["b1.17", "b1.33", "b1.67", "b1.83", "b2.25"] {
        assert!(written.contains(label), "{label}: {written}");
    }
}

#[test]
fn headers_copies_and_meter_changes_round_trip() {
    let text = "Composer: A\nTitle: B\nAnalyst: C\nProofreader: D\n\
Time Signature: 3/4\nm1 C: I b2 ii6 b3 V65\n\
m2 b1 I b2.25 IV b2.5 V b2.75 vi\n\
Time Signature: 6/8\nm3 G: I b1.33 ii b1.66 V7\n\
m4 b1 NC b2 I\n\
Time Signature: 4/4\nm5 || f#: i b2 iv b3 V b4 i :||\n\
m6-7 = m1-2\nm8 = m5\nm9var1 V\nm10a I\nNote: a comment\n\
Form: A\nPedal: G b1 b4\nm11 Bb: ?(c: ii) b2 V/V b3 viio7/vi b4 It6\n";
    let analysis = parse_romantext(text).unwrap();
    let written = write_romantext(&analysis);
    let again = parse_romantext(&written).unwrap();
    assert!(!again.measures.is_empty());
    for measure in &again.measures {
        assert!(measure.number > 0, "{written}");
    }
}

#[test]
fn unreadable_keys_and_measure_numbers_are_refused() {
    refused("m1-2-3 C: I", "cannot read measure");
}
