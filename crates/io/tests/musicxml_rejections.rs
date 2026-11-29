//! MusicXML that cannot describe a score is rejected with a reason naming the defect, rather
//! than read into a score that differs from the file.
#![cfg(feature = "musicxml")]

fn part(attributes: &str, body: &str) -> String {
    format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes>{attributes}</attributes>{body}</measure></part></score-partwise>"#
    )
}

const C4: &str = "<pitch><step>C</step><octave>4</octave></pitch>";

#[test]
fn malformed_musicxml_is_rejected_with_its_defect() {
    let time = "<divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>";
    let note =
        |extra: &str| format!("<note>{extra}<duration>1</duration><type>quarter</type></note>");
    let cases = [
        (
            part(
                time,
                r#"<direction><direction-type><pedal type="stop"/></direction-type></direction>"#,
            ),
            "pedal stop has no preceding note",
        ),
        (
            part(
                time,
                r#"<direction><direction-type><octave-shift type="stop"/></direction-type></direction>"#,
            ),
            "octave-shift stop has no preceding note",
        ),
        (
            part(time, &note(&format!("<chord/>{C4}"))),
            "chord has no preceding note",
        ),
        (
            part(time, &format!("{}{}", note(C4), note("<chord/><rest/>"))),
            "chord cannot contain a rest",
        ),
        (
            part(time, &format!("<note>{C4}<type>quarter</type></note>")),
            "missing duration",
        ),
        (
            part(
                time,
                &format!(
                    "{}{}<backup><duration>2</duration></backup>{}",
                    note(C4),
                    note(C4),
                    note(C4)
                ),
            ),
            "voice cursor moves backward",
        ),
        (
            part(
                &format!("{time}<staves>2</staves><part-symbol>zigzag</part-symbol>"),
                &note(C4),
            ),
            "invalid part-symbol value",
        ),
        (
            part(
                &format!(
                    r#"{time}<staves>2</staves><part-symbol top-staff="first">brace</part-symbol>"#
                ),
                &note(C4),
            ),
            "invalid part-symbol staff number",
        ),
        (
            part(
                "<divisions>1</divisions><time><beats>3</beats><beat-type>8</beat-type></time>",
                &note(C4),
            ),
            "not representable by divisions",
        ),
    ];
    for (xml, reason) in cases {
        let error = acorde_io::parse_musicxml(&xml)
            .err()
            .unwrap_or_else(|| panic!("{reason}: accepted"));
        assert!(error.to_string().contains(reason), "{reason}: {error}");
    }
}
