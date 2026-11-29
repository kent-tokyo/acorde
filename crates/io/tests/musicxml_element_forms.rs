//! MusicXML elements read the same whether written self-closing or with an end tag, and the
//! less common values of unpitched steps, beam hooks and pedal changes keep their meaning;
//! figured bass beyond display text is reported in either form.
#![cfg(feature = "musicxml")]

use acorde_core::{BeamState, Step};

fn document(part_list_extra: &str, measures: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list>
<part-group type="start" number="1"><group-symbol>bracket</group-symbol></part-group>
<score-part id="P1"><part-name>A</part-name></score-part>
<score-part id="P2"><part-name>B</part-name></score-part>{part_list_extra}
</part-list>
<part id="P1">{measures}</part><part id="P2">{measures}</part></score-partwise>"#
    )
}

fn bar(notes: &str) -> String {
    format!(
        r#"<measure number="1"><attributes><divisions>2</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>{notes}</measure>"#
    )
}

/// The parsed score as JSON without its generated ids.
fn json(xml: &str) -> serde_json::Value {
    fn strip_ids(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.remove("id");
                map.values_mut().for_each(strip_ids);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip_ids),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(acorde_io::parse_musicxml(xml).unwrap()).unwrap();
    strip_ids(&mut value);
    value
}

#[test]
fn end_tagged_empty_elements_read_like_self_closing_ones() {
    let note = |tie: &str| {
        format!(
            r#"<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration>{tie}<type>half</type><notations><tied type="start"/></notations></note><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><tie type="stop"/><type>half</type></note>"#
        )
    };
    let closed = document(
        r#"<part-group type="stop" number="1"/>"#,
        &bar(&note(r#"<tie type="start"/>"#)),
    );
    let tagged = document(
        r#"<part-group type="stop" number="1"></part-group>"#,
        &bar(&note(r#"<tie type="start"></tie>"#)),
    );
    let score = acorde_io::parse_musicxml(&tagged).unwrap();
    assert_eq!(score.part_groups.len(), 1);
    assert_eq!(
        (
            score.part_groups[0].first_part,
            score.part_groups[0].last_part
        ),
        (0, 1)
    );
    assert!(score.parts[0].staves[0].measures[0].voices[0][0].tie_start);
    assert_eq!(json(&tagged), json(&closed));
}

#[test]
fn unpitched_display_steps_and_beam_hooks_keep_their_values() {
    let unpitched: String = ["A", "B", "Q"]
        .iter()
        .map(|step| {
            format!(
                r#"<note><unpitched><display-step>{step}</display-step><display-octave>4</display-octave></unpitched><duration>1</duration><type>eighth</type></note>"#
            )
        })
        .collect();
    let hooks = r#"<note><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><type>eighth</type><beam number="1">forward hook</beam></note><note><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><type>eighth</type><beam number="1">backward hook</beam></note><note><rest/><duration>3</duration><type>quarter</type><dot/></note>"#;
    let score =
        acorde_io::parse_musicxml(&document("", &bar(&format!("{unpitched}{hooks}")))).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    let steps: Vec<_> = voice[..3]
        .iter()
        .map(|n| n.pitches[0].step.clone())
        .collect();
    // An unknown display step falls back to C.
    assert_eq!(steps, [Step::A, Step::B, Step::C]);
    assert_eq!(
        [voice[3].beam, voice[4].beam],
        [BeamState::ForwardHook, BeamState::BackwardHook]
    );
}

#[test]
fn a_pedal_change_releases_and_presses_again_at_the_same_time() {
    let direction = r#"<direction><direction-type><pedal type="change" line="no"/></direction-type><offset>2</offset></direction><note><pitch><step>C</step><octave>3</octave></pitch><duration>8</duration><type>whole</type></note>"#;
    let score = acorde_io::parse_musicxml(&document("", &bar(direction))).unwrap();
    let pedals: Vec<_> = score.parts[0].staves[0].measures[0]
        .timed_pedals
        .iter()
        .map(|pedal| (pedal.position_beats, pedal.down))
        .collect();
    assert_eq!(pedals, [(1.0, false), (1.0, true)]);
}

/// Figured bass made only of numbers, alterations, prefixes and suffixes reads as display text;
/// any other child, in either element form, or a figure with no number is reported.
#[test]
fn figured_bass_outside_the_display_subset_is_reported_in_either_form() {
    let note = r#"<note><pitch><step>C</step><octave>3</octave></pitch><duration>8</duration><type>whole</type></note>"#;
    let reported = |figure: &str| {
        let xml = document(
            "",
            &bar(&format!("<figured-bass>{figure}</figured-bass>{note}")),
        );
        acorde_io::parse_musicxml_with_report(&xml)
            .unwrap()
            .diagnostics
            .iter()
            .any(|d| d.code == "musicxml.unsupported-detail.figured-bass")
    };
    assert!(!reported(
        "<figure><prefix>sharp</prefix><figure-number>6</figure-number></figure>"
    ));
    assert!(!reported("<figure><figure-number/></figure>"));
    assert!(reported(
        r#"<figure><figure-number>6</figure-number><extend type="start"/></figure>"#
    ));
    assert!(reported(
        "<figure><figure-number>6</figure-number><footnote>a</footnote></figure>"
    ));
    assert!(reported("<figure><suffix>slash</suffix></figure>"));
}
