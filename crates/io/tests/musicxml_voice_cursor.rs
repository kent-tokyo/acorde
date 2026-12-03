#![cfg(feature = "musicxml")]

use acorde_io::{parse_musicxml_with_report, serialize_musicxml};

fn score(body: &str, divisions: u32) -> String {
    format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>{divisions}</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>{body}</measure></part></score-partwise>"#
    )
}

fn pitched(step: &str, duration: u32) -> String {
    format!(
        "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>{duration}</duration><voice>1</voice><type>quarter</type></note>"
    )
}

#[test]
fn one_tick_tuplet_rounding_keeps_both_notes_in_the_source_voice() {
    let xml = score(
        &format!(
            "{}<backup><duration>1</duration></backup>{}",
            pitched("C", 5280),
            pitched("D", 5280)
        ),
        5280,
    );
    let report = parse_musicxml_with_report(&xml).unwrap();
    let measure = &report.score.parts[0].staves[0].measures[0];
    assert_eq!(measure.voices[0].len(), 2);
    assert!(measure.voices[0].iter().all(|note| !note.is_rest));
    assert!(
        report
            .diagnostics
            .iter()
            .any(|item| item.code == "musicxml.rounded-voice-cursor")
    );
}

#[test]
fn overlaid_measure_rest_uses_a_separate_voice_and_roundtrips() {
    let xml = score(
        &format!(
            "{}<note><rest measure=\"yes\"/><duration>4</duration><voice>1</voice></note><backup><duration>4</duration></backup>{}",
            pitched("C", 1),
            pitched("D", 1)
        ),
        1,
    );
    let report = parse_musicxml_with_report(&xml).unwrap();
    let measure = &report.score.parts[0].staves[0].measures[0];
    assert_eq!(
        measure.voices[0]
            .iter()
            .filter(|note| !note.is_rest)
            .count(),
        2
    );
    assert_eq!(measure.voices[1].len(), 1);
    assert!(measure.voices[1][0].is_rest);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|item| item.code == "musicxml.recovered-overlaid-measure-rest")
    );

    let exported = serialize_musicxml(&report.score).unwrap();
    let restored = parse_musicxml_with_report(&exported).unwrap().score;
    let restored_measure = &restored.parts[0].staves[0].measures[0];
    assert_eq!(
        restored_measure.voices[0]
            .iter()
            .filter(|note| !note.is_rest)
            .count(),
        2
    );
    assert_eq!(restored_measure.voices[1].len(), 1);
    assert!(restored_measure.voices[1][0].is_rest);
}

#[test]
fn overlapping_note_keeps_its_time_in_a_spare_voice_and_roundtrips() {
    // Quarter C at beat 1, then <backup> into it: the eighth D overlaps C in voice 1.
    let xml = score(
        &format!(
            "{}<backup><duration>1</duration></backup>{}{}",
            pitched("C", 2),
            "<note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type></note>",
            pitched("E", 2)
        ),
        2,
    );
    let report = parse_musicxml_with_report(&xml).unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .any(|item| item.code == "musicxml.recovered-overlapping-voice")
    );
    let measure = &report.score.parts[0].staves[0].measures[0];
    let pitched_steps = |voice: &[acorde_core::Note]| {
        voice
            .iter()
            .filter(|note| !note.is_rest)
            .map(|note| format!("{:?}", note.pitches[0].step))
            .collect::<Vec<_>>()
    };
    assert_eq!(pitched_steps(&measure.voices[0]), ["C", "E"]);
    let spare = measure
        .voices
        .iter()
        .position(|voice| pitched_steps(voice) == ["D"])
        .expect("D moved to a spare voice");
    // D keeps its written onset half a beat in, after a rest.
    assert!(measure.voices[spare][0].is_rest);

    let exported = serialize_musicxml(&report.score).unwrap();
    let restored = parse_musicxml_with_report(&exported).unwrap().score;
    let restored_measure = &restored.parts[0].staves[0].measures[0];
    assert_eq!(pitched_steps(&restored_measure.voices[0]), ["C", "E"]);
    assert!(
        restored_measure
            .voices
            .iter()
            .any(|voice| pitched_steps(voice) == ["D"])
    );
}

#[test]
fn hidden_member_of_a_visible_chord_stays_hidden_in_a_spare_voice() {
    let xml = score(
        &format!(
            "{}<note print-object=\"no\"><chord/><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>{}",
            pitched("C", 1),
            pitched("D", 1)
        ),
        1,
    );
    let report = parse_musicxml_with_report(&xml).unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .any(|item| item.code == "musicxml.hidden-chord-member")
    );
    let measure = &report.score.parts[0].staves[0].measures[0];
    let visible: Vec<_> = measure.voices[0]
        .iter()
        .filter(|note| !note.is_rest)
        .map(|note| (note.pitches.len(), note.hidden))
        .collect();
    // C stays a one-note visible chord and D still follows it.
    assert_eq!(visible, [(1, false), (1, false)]);
    let hidden: Vec<_> = measure.voices[1..]
        .iter()
        .flatten()
        .filter(|note| !note.is_rest)
        .collect();
    assert_eq!(hidden.len(), 1);
    assert!(hidden[0].hidden);
    assert_eq!(format!("{:?}", hidden[0].pitches[0].step), "E");
}

/// A chord whose first note is hidden (print-object="no") but whose next
/// member is visible keeps that member visible, as in the v12 C. P. E. Bach
/// sonata Wq 55/4.
#[test]
fn visible_member_of_a_hidden_chord_stays_visible_in_a_spare_voice() {
    let xml = score(
        &format!(
            "<note print-object=\"no\"><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><note><chord/><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>{}",
            pitched("D", 1)
        ),
        1,
    );
    let report = parse_musicxml_with_report(&xml).unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .any(|item| item.code == "musicxml.visible-chord-member")
    );
    let measure = &report.score.parts[0].staves[0].measures[0];
    let notes: Vec<_> = measure
        .voices
        .iter()
        .flatten()
        .filter(|note| !note.is_rest)
        .map(|note| (format!("{:?}", note.pitches[0].step), note.hidden))
        .collect();
    assert!(notes.contains(&("C".to_string(), true)));
    assert!(notes.contains(&("E".to_string(), false)));
    assert!(notes.contains(&("D".to_string(), false)));
}

#[test]
fn cue_member_of_a_full_size_chord_keeps_its_cue_size_and_written_voice() {
    let xml = score(
        &format!(
            "{}<note><cue/><chord/><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>{}",
            pitched("C", 1),
            pitched("D", 1)
        ),
        1,
    );
    let report = parse_musicxml_with_report(&xml).unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .any(|item| item.code == "musicxml.cue-chord-member")
    );
    let measure = &report.score.parts[0].staves[0].measures[0];
    let full: Vec<_> = measure.voices[0]
        .iter()
        .filter(|note| !note.is_rest)
        .map(|note| (note.pitches.len(), note.is_cue))
        .collect();
    // C4 stays a one-note full-size chord and D4 still follows it.
    assert_eq!(full, [(1, false), (1, false)]);
    let (slot, cue) = measure
        .voices
        .iter()
        .enumerate()
        .skip(1)
        .find_map(|(slot, voice)| voice.iter().find(|n| !n.is_rest).map(|n| (slot, n)))
        .expect("cue member in a spare voice");
    assert!(cue.is_cue);
    assert_eq!(cue.pitches[0].octave, 5);
    // It is still written in voice 1.
    assert_eq!(measure.source_voice_numbers[slot], Some(1));
}

#[test]
fn a_fifth_voice_takes_the_slot_of_hidden_rests_moved_out_of_an_overlapping_voice() {
    // Debussy, Préludes I "Danseuses de Delphes" bar 9: voice 5 writes a hidden whole rest
    // and then backs up over it with a hidden quarter rest, and voices 6-8 follow on the
    // same staff. The overlapping rest took the fourth slot that voice 8 needed.
    let hidden_rest = |duration: u32, voice: u32| {
        format!(
            "<note print-object=\"no\"><rest/><duration>{duration}</duration><voice>{voice}</voice></note>"
        )
    };
    let voice = |step: &str, voice: u32| {
        format!(
            "<backup><duration>4</duration></backup><note><pitch><step>{step}</step><octave>4</octave></pitch><duration>4</duration><voice>{voice}</voice><type>whole</type></note>"
        )
    };
    let xml = score(
        &format!(
            "{}<backup><duration>1</duration></backup>{}{}{}{}",
            hidden_rest(4, 5),
            hidden_rest(1, 5),
            voice("C", 6),
            voice("E", 7),
            voice("G", 8)
        ),
        1,
    );
    let report = parse_musicxml_with_report(&xml).unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .any(|item| item.code == "musicxml.dropped-hidden-voice")
    );
    let measure = &report.score.parts[0].staves[0].measures[0];
    let pitched: Vec<_> = measure
        .voices
        .iter()
        .flatten()
        .filter(|note| !note.is_rest)
        .map(|note| note.pitches[0].step.clone())
        .collect();
    assert_eq!(pitched.len(), 3);
    assert_eq!(
        measure.source_voice_numbers.iter().flatten().count(),
        4,
        "{:?}",
        measure.source_voice_numbers
    );
}

#[test]
fn a_note_without_head_or_stem_is_hidden_and_moved_notes_keep_their_voice_number() {
    // Wolf (OpenScore Lieder lc5846184): sustained piano tones written as notes with
    // `<notehead>none</notehead>` and `<stem>none</stem>`, tied for sound only, were drawn as
    // ordinary heads. Such a note sounds but is not drawn.
    let xml = score(
        &format!(
            "<note><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration><tie type=\"start\"/><voice>1</voice><type>half</type><stem>none</stem><notehead>none</notehead></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration><tie type=\"stop\"/><voice>1</voice><type>half</type><stem>none</stem><notehead>none</notehead></note><backup><duration>3</duration></backup>{}",
            pitched("C", 1)
        ),
        1,
    );
    let report = parse_musicxml_with_report(&xml).unwrap();
    let measure = &report.score.parts[0].staves[0].measures[0];
    let undrawn: Vec<_> = measure.voices[0].iter().filter(|n| !n.is_rest).collect();
    assert_eq!(undrawn.len(), 2);
    assert!(undrawn.iter().all(|note| note.hidden));
    // C4 starts before voice 1's cursor and moves to another slot, still as voice 1.
    let (slot, _) = measure
        .voices
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, voice)| voice.iter().any(|n| !n.is_rest))
        .expect("C4 in a spare slot");
    assert_eq!(measure.source_voice_numbers[slot], Some(1));
}
