//! MusicXML round trip of marks that needed new model fields (#834).

use acorde_io::{parse_musicxml, serialize_musicxml};

fn score(measure: &str) -> String {
    format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>{measure}</measure></part></score-partwise>"#
    )
}

fn note(extra: &str, chord: bool, step: &str) -> String {
    let chord = if chord { "<chord/>" } else { "" };
    format!(
        "<note>{chord}<pitch><step>{step}</step><octave>4</octave></pitch><duration>4</duration><type>whole</type>{extra}</note>"
    )
}

#[test]
fn several_chord_symbols_on_one_note_survive() {
    let harmony = |step| {
        format!("<harmony><root><root-step>{step}</root-step></root><kind>major</kind></harmony>")
    };
    let xml = score(&(harmony("C") + &harmony("D") + &note("", false, "C")));
    let first = parse_musicxml(&xml).unwrap();
    let again = parse_musicxml(&serialize_musicxml(&first).unwrap()).unwrap();
    for score in [&first, &again] {
        let note = &score.parts[0].staves[0].measures[0].voices[0][0];
        assert_eq!(note.chord_symbol.as_ref().unwrap().root, "C");
        assert_eq!(note.additional_chord_symbols.len(), 1);
        assert_eq!(note.additional_chord_symbols[0].root, "D");
    }
    let up = acorde_core::transpose(&first, 2);
    let note = &up.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.additional_chord_symbols[0].root, "E");
}

#[test]
fn chord_members_keep_their_own_noteheads() {
    let head = |name| format!("<notehead>{name}</notehead>");
    let xml = score(
        &(note(&head("triangle"), false, "C")
            + &note(&head("square"), true, "E")
            + &note("", true, "G")),
    );
    let first = parse_musicxml(&xml).unwrap();
    let out = serialize_musicxml(&first).unwrap();
    for name in ["triangle", "square", "normal"] {
        assert!(
            out.contains(&format!("<notehead>{name}</notehead>")),
            "{name}\n{out}"
        );
    }
    let again = parse_musicxml(&out).unwrap();
    assert_eq!(
        again.parts[0].staves[0].measures[0].voices[0][0].pitch_note_heads,
        ["triangle", "square", "normal"]
    );
}

#[test]
fn unnumbered_endings_stay_unnumbered() {
    let xml = score(
        &(r#"<barline location="left"><ending number="" type="start"/></barline>"#.to_string()
            + &note("", false, "C")
            + r#"<barline location="right"><ending number="" type="stop"/></barline>"#),
    );
    let out = serialize_musicxml(&parse_musicxml(&xml).unwrap()).unwrap();
    assert_eq!(out.matches(r#"<ending number="" "#).count(), 2, "{out}");
}

#[test]
fn marks_without_a_model_variant_are_kept_by_name() {
    let notations = "<notations><ornaments><schleifer/><vertical-turn/></ornaments><articulations><spiccato/></articulations><technical><thumb-position/></technical></notations>";
    let out =
        serialize_musicxml(&parse_musicxml(&score(&note(notations, false, "C"))).unwrap()).unwrap();
    for mark in ["schleifer", "vertical-turn", "spiccato", "thumb-position"] {
        assert!(out.contains(&format!("<{mark}/>")), "{mark}\n{out}");
    }
}

#[test]
fn keys_that_differ_between_staves_survive() {
    let attributes = r#"<attributes><key number="1"><fifths>0</fifths></key><key number="2"><fifths>2</fifths></key><staves>2</staves></attributes>"#;
    let xml = score(
        &(attributes.to_string()
            + &note("<staff>1</staff>", false, "C")
            + "<backup><duration>4</duration></backup>"
            + &note("<staff>2</staff>", false, "C")),
    );
    let first = parse_musicxml(&xml).unwrap();
    let again = parse_musicxml(&serialize_musicxml(&first).unwrap()).unwrap();
    for score in [&first, &again] {
        let fifths: Vec<i8> = score.parts[0]
            .staves
            .iter()
            .map(|staff| staff.measures[0].key_sig.as_ref().unwrap().fifths)
            .collect();
        assert_eq!(fifths, [0, 2]);
    }
}

#[test]
fn non_traditional_keys_and_metronome_equations_survive() {
    let xml = score(
        r#"<attributes><key><key-step>F</key-step><key-alter>1</key-alter></key></attributes><direction><direction-type><metronome><beat-unit>quarter</beat-unit><beat-unit-dot/><beat-unit>half</beat-unit></metronome></direction-type></direction>"#,
    );
    let out = serialize_musicxml(&parse_musicxml(&xml).unwrap()).unwrap();
    assert!(
        out.contains("<key-step>F</key-step><key-alter>1</key-alter>"),
        "{out}"
    );
    assert!(
        out.contains("<beat-unit>quarter</beat-unit><beat-unit-dot/><beat-unit>half</beat-unit>"),
        "{out}"
    );
}

#[test]
fn harmonic_children_survive() {
    let notations = "<notations><technical><harmonic><natural/><touching-pitch/></harmonic><double-tongue/></technical></notations>";
    let out =
        serialize_musicxml(&parse_musicxml(&score(&note(notations, false, "C"))).unwrap()).unwrap();
    assert!(
        out.contains("<harmonic><natural/><touching-pitch/></harmonic>"),
        "{out}"
    );
    assert!(out.contains("<double-tongue/>"), "{out}");
}

#[test]
fn accidental_marks_and_pluck_letters_survive_a_round_trip() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>A</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type><notations><ornaments><trill-mark/><accidental-mark>sharp</accidental-mark></ornaments><technical><pluck>a</pluck></technical><accidental-mark>natural</accidental-mark></notations></note></measure></part></score-partwise>"#;
    let marks = |xml: &str| {
        let score = acorde_io::parse_musicxml(xml).unwrap();
        let mut marks = score.parts[0].staves[0].measures[0].voices[0][0]
            .extra_notations
            .clone();
        marks.sort();
        marks
    };
    let expected = [
        "notations/accidental-mark=natural",
        "ornaments/accidental-mark=sharp",
        "technical/pluck=a",
    ];
    assert_eq!(marks(xml), expected);
    let score = acorde_io::parse_musicxml(xml).unwrap();
    let written = acorde_io::serialize_musicxml(&score).unwrap();
    assert_eq!(marks(&written), expected);
}

#[test]
fn mid_bar_keys_rehearsal_parts_and_extreme_dynamics_survive_a_round_trip() {
    let note = r#"<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><type>quarter</type></note>"#;
    let key = |fifths: i8| format!("<attributes><key><fifths>{fifths}</fifths></key></attributes>");
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>A</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>2</fifths></key></attributes><direction><direction-type><rehearsal>12</rehearsal><rehearsal>bis</rehearsal></direction-type></direction><direction><direction-type><dynamics><ppppp/></dynamics></direction-type></direction>{note}{note}{}{note}{note}</measure><measure number="2">{note}{}{note}{note}{note}</measure></part></score-partwise>"#,
        key(-1),
        key(3)
    );
    let check = |score: &acorde_core::Score| {
        let bars = &score.parts[0].staves[0].measures;
        let keys = |i: usize| {
            bars[i]
                .mid_keys
                .iter()
                .map(|change| (change.position_beats, change.key.fifths))
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(0), [(0.0, 2), (2.0, -1)]);
        assert_eq!(keys(1), [(1.0, 3)]);
        assert_eq!(bars[0].key_sig.as_ref().unwrap().fifths, -1);
        assert_eq!(bars[1].key_sig.as_ref().unwrap().fifths, 3);
        assert_eq!(bars[0].rehearsal_parts, ["12", "bis"]);
        assert_eq!(
            bars[0].timed_dynamics[0].components,
            [acorde_core::DynamicDirectionComponent::Written(
                "ppppp".into()
            )]
        );
    };
    let score = acorde_io::parse_musicxml(&xml).unwrap();
    check(&score);
    let written = acorde_io::serialize_musicxml(&score).unwrap();
    check(&acorde_io::parse_musicxml(&written).unwrap());
}
