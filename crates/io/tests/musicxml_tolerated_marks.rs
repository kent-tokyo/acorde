//! MusicXML marks acorde reads only in part are imported with a warning naming what is lost,
//! and marks written with child elements read like their empty forms.
#![cfg(feature = "musicxml")]

fn part(attributes: &str, body: &str) -> String {
    format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>{attributes}</attributes>{body}</measure></part></score-partwise>"#
    )
}

fn note(step: &str, extra: &str) -> String {
    format!(
        "<note>{extra}<pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>"
    )
}

fn codes(xml: &str) -> Vec<String> {
    acorde_io::parse_musicxml_with_report(xml)
        .unwrap()
        .diagnostics
        .into_iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn partly_supported_marks_are_imported_with_a_warning() {
    // `sfffz` is outside the MusicXML and acorde dynamic sets.
    let cases = [
        (
            part(
                "",
                &format!(
                    "<direction><direction-type><dynamics><sfffz/></dynamics></direction-type></direction>{}",
                    note("C", "")
                ),
            ),
            "musicxml.unsupported-dynamic",
        ),
        (
            part(
                "",
                &format!(
                    "{}{}",
                    note("C", ""),
                    "<note><chord/><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type><notations><articulations><accent/></articulations></notations></note>"
                ),
            ),
            "musicxml.chord-member-articulation",
        ),
        (
            part(
                r##"<staves>2</staves><part-symbol color="#FF0000">brace</part-symbol>"##,
                &note("C", ""),
            ),
            "musicxml.part-symbol-formatting-not-preserved",
        ),
    ];
    for (xml, code) in cases {
        let found = codes(&xml);
        assert!(found.iter().any(|c| c == code), "{code}: {found:?}");
    }
}

#[test]
fn a_tuplet_with_its_numbers_written_out_reads_as_a_tuplet() {
    let triplet = |extra: &str| {
        format!(
            "<note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>eighth</type>\
             <time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>{extra}</note>"
        )
    };
    let body = [
        triplet(
            r#"<notations><tuplet type="start" bracket="yes"><tuplet-actual><tuplet-number>3</tuplet-number></tuplet-actual></tuplet></notations>"#,
        ),
        triplet(""),
        triplet(r#"<notations><tuplet type="stop"> </tuplet></notations>"#),
    ]
    .concat();
    let xml = part(
        "",
        &format!("{body}<note><rest/><duration>3</duration><type>half</type><dot/></note>"),
    );
    let xml = xml.replace("<divisions>1</divisions>", "<divisions>3</divisions>");
    let xml = xml.replace("<duration>1</duration>", "<duration>2</duration>");
    let xml = xml.replace("<duration>3</duration>", "<duration>6</duration>");
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    for note in &notes[..3] {
        let tuplet = note.tuplet.as_ref().expect("triplet note");
        assert_eq!((tuplet.actual_notes, tuplet.normal_notes), (3, 2));
    }
}

#[test]
fn a_part_group_spans_the_parts_listed_between_its_start_and_stop() {
    let score_part =
        |id: &str| format!(r#"<score-part id="{id}"><part-name>{id}</part-name></score-part>"#);
    let body = |id: &str| {
        format!(
            r#"<part id="{id}"><measure number="1"><attributes><divisions>1</divisions></attributes>{}</measure></part>"#,
            note("C", "")
        )
    };
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><part-group type="start" number="1"><group-symbol>bracket</group-symbol><group-barline>yes</group-barline></part-group>{}{}<part-group type="stop" number="1"/>{}</part-list>{}{}{}</score-partwise>"#,
        score_part("P1"),
        score_part("P2"),
        score_part("P3"),
        body("P1"),
        body("P2"),
        body("P3"),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    assert_eq!(score.part_groups.len(), 1);
    assert_eq!(
        (
            score.part_groups[0].first_part,
            score.part_groups[0].last_part
        ),
        (0, 1)
    );
    assert!(score.part_groups[0].barlines_connect);
}

#[test]
fn each_chord_member_keeps_its_string_and_fret() {
    let member = |chord: &str, step: &str, string: u8, fret: u8| {
        format!(
            "<note>{chord}<pitch><step>{step}</step><octave>3</octave></pitch><duration>4</duration><type>whole</type>\
             <notations><technical><string>{string}</string><fret>{fret}</fret></technical></notations></note>"
        )
    };
    let xml = part(
        "",
        &format!("{}{}", member("", "C", 5, 3), member("<chord/>", "E", 4, 2)),
    );
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    let chord = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(chord.pitches.len(), 2);
    assert_eq!(chord.tab_positions.len(), 2, "{:?}", chord.tab_positions);
    assert_eq!(
        chord
            .tab_positions
            .iter()
            .map(|p| p.fret)
            .collect::<Vec<_>>(),
        [3, 2]
    );
}

/// Figured bass is read as display text. An empty one, or one with structure beyond figure
/// numbers, prefixes and suffixes, is reported; a plain figure is not.
#[test]
fn figured_bass_beyond_display_text_is_reported() {
    let code = "musicxml.unsupported-detail.figured-bass";
    let with = |figured: &str| codes(&part("", &format!("{figured}{}", note("C", ""))));
    for figured in [
        "<figured-bass/>",
        "<figured-bass><figure><prefix>sharp</prefix></figure></figured-bass>",
        "<figured-bass><figure><figure-number>6</figure-number><extend type=\"start\"/></figure></figured-bass>",
    ] {
        assert!(with(figured).iter().any(|c| c == code), "{figured}");
    }
    let plain = "<figured-bass><figure><prefix>flat</prefix><figure-number>6</figure-number></figure></figured-bass>";
    assert!(!with(plain).iter().any(|c| c == code), "{plain}");
}
