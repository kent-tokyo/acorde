//! MEI navigation words, barline forms, untyped directions and figured-bass texts keep their
//! meaning through import and export.
#![cfg(feature = "mei")]

use acorde_core::{Barline, Duration, Note, Pitch, Score, Step, TextStyle};

fn mei(measures: &str) -> String {
    format!(
        r#"<mei xmlns="http://www.music-encoding.org/ns/mei" meiversion="5.1"><music><body><mdiv><score>
      <scoreDef meter.count="4" meter.unit="4"><staffGrp>
        <staffDef n="1" lines="5" clef.shape="G" clef.line="2"/>
      </staffGrp></scoreDef>
      <section>{measures}</section></score></mdiv></body></music></mei>"#
    )
}

fn whole_note_bar(n: usize, extra: &str) -> String {
    format!(
        r#"<measure n="{n}"><staff n="1"><layer n="1"><note pname="c" oct="4" dur="1"/></layer></staff>{extra}</measure>"#
    )
}

fn one_bar_score(bars: usize) -> Score {
    let mut score = Score::new("marks", 100, 4, 4, 0, bars as _);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    }
    score
}

#[test]
fn every_navigation_mark_round_trips_through_mei_words() {
    let marks = [
        "Segno",
        "Coda",
        "Fine",
        "DaCapo",
        "DaCapoAlFine",
        "DaCapoAlCoda",
        "DalSegno",
        "DalSegnoAlFine",
        "DalSegnoAlCoda",
        "ToCoda",
    ];
    let mut score = one_bar_score(marks.len());
    for (measure, mark) in score.parts[0].staves[0].measures.iter_mut().zip(marks) {
        measure.navigation = Some(mark.to_string());
    }
    let exported = acorde_io::serialize_mei(&score).unwrap();
    for words in ["D.C. al Coda", "D.S. al Fine", "To Coda"] {
        assert!(exported.contains(words), "{words} in {exported}");
    }
    let restored = acorde_io::parse_mei(&exported).unwrap();
    let navigation: Vec<_> = restored.parts[0].staves[0]
        .measures
        .iter()
        .map(|measure| measure.navigation.as_deref())
        .collect();
    assert_eq!(navigation, marks.map(Some));
}

#[test]
fn barline_forms_accept_short_and_long_names() {
    let forms = [
        ("rptstart", Barline::RepeatStart, Barline::Normal),
        ("repeatend", Barline::Normal, Barline::RepeatEnd),
        ("repeatboth", Barline::RepeatBoth, Barline::RepeatBoth),
        ("double", Barline::Normal, Barline::Double),
        ("final", Barline::Normal, Barline::Final),
        ("invisible", Barline::Normal, Barline::Invisible),
        ("dashed", Barline::Normal, Barline::Dashed),
        ("dotted", Barline::Normal, Barline::Dotted),
        ("zigzag", Barline::Normal, Barline::Normal),
    ];
    let bars: String = forms
        .iter()
        .enumerate()
        .map(|(index, (form, ..))| {
            whole_note_bar(index + 1, &format!(r#"<barLine form="{form}"/>"#))
        })
        .collect();
    let score = acorde_io::parse_mei(&mei(&bars)).unwrap();
    for (measure, (form, left, right)) in score.parts[0].staves[0].measures.iter().zip(forms) {
        assert_eq!(
            (&measure.barline_left, &measure.barline_right),
            (&left, &right),
            "{form}"
        );
    }
}

#[test]
fn a_second_untyped_direction_becomes_an_expression_text() {
    let bar = whole_note_bar(
        1,
        r#"<dir staff="1" tstamp="1">dolce</dir><dir staff="1" tstamp="1" place="below">poco rit.</dir><dir staff="1" tstamp="1">D.S.</dir>"#,
    );
    let score = acorde_io::parse_mei(&mei(&bar)).unwrap();
    let measure = &score.parts[0].staves[0].measures[0];
    assert_eq!(measure.expression_text.as_deref(), Some("dolce"));
    assert_eq!(measure.navigation.as_deref(), Some("DalSegno"));
    let texts: Vec<_> = measure
        .texts
        .iter()
        .map(|text| (text.style, text.text.as_str(), text.placement.as_deref()))
        .collect();
    assert_eq!(texts, [(TextStyle::Expression, "poco rit.", Some("below"))]);
}

#[test]
fn figured_bass_texts_export_as_figures() {
    let mut score = one_bar_score(1);
    let figure: acorde_core::StyledText =
        serde_json::from_value(serde_json::json!({"style": "FiguredBass", "text": "6<4"})).unwrap();
    score.parts[0].staves[0].measures[0].texts.push(figure);
    let exported = acorde_io::serialize_mei(&score).unwrap();
    assert!(exported.contains("<fb><f>6&lt;4</f></fb>"), "{exported}");
}

/// MEI keeps only one unextended figured-bass group at the start of a bar; any other group
/// layout is reported once per bar under the part.
#[test]
fn figured_bass_groups_mei_cannot_place_are_reported_per_bar() {
    let group = |position: f64, voice: usize, extend: Option<&str>| {
        serde_json::from_value::<acorde_core::FiguredBassGroup>(serde_json::json!({
            "voice": voice,
            "position_beats": position,
            "duration_beats": null,
            "figures": [{"number": "6", "alter": null, "prefix": null, "suffix": null, "extender": false}],
            "extend_types": [extend],
        }))
        .unwrap()
    };
    let report_for = |groups: Vec<Vec<acorde_core::FiguredBassGroup>>| {
        let mut score = one_bar_score(groups.len());
        for (measure, groups) in score.parts[0].staves[0].measures.iter_mut().zip(groups) {
            measure.figured_bass = groups
                .last()
                .map(|group| group.figures.clone())
                .unwrap_or_default();
            measure.figured_bass_groups = groups;
        }
        acorde_io::serialize_mei_with_report(&score)
            .unwrap()
            .diagnostics
            .into_iter()
            .find(|d| d.source_location.as_deref() == Some("/score/part/1/figured-bass-groups"))
            .and_then(|d| d.preserved_value)
    };
    assert_eq!(report_for(vec![vec![group(0.0, 0, Some("start"))]]), None);
    assert_eq!(
        report_for(vec![
            vec![group(0.0, 0, None)],
            vec![group(2.0, 0, None)],
            vec![group(0.0, 1, None)],
            vec![group(0.0, 0, Some("stop"))],
            vec![group(0.0, 0, None), group(2.0, 0, None)],
        ])
        .as_deref(),
        Some("4")
    );
}

#[test]
fn tempo_words_without_a_metronome_value_export_and_read_back_as_words() {
    let mut score = one_bar_score(3);
    score.parts[0].staves[0].measures[1].tempo_text = Some("Andante".into());
    score.parts[0].staves[0].measures[2].tempo = Some(90);
    let exported = acorde_io::serialize_mei(&score).unwrap();
    assert!(
        exported.contains(r#"<tempo staff="1" tstamp="1">Andante</tempo>"#),
        "{exported}"
    );
    assert!(exported.contains(r#"<tempo mm="90"/>"#), "{exported}");
    let reread = acorde_io::parse_mei(&exported).unwrap();
    let bars = &reread.parts[0].staves[0].measures;
    assert_eq!(bars[1].tempo_text.as_deref(), Some("Andante"));
    assert_eq!(bars[1].tempo, None);
    assert_eq!(bars[2].tempo, Some(90));
}
