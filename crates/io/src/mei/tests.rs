use super::*;
use acorde_core::ChordDegree;

const FIXTURE: &str = r#"<mei><meiHead><fileDesc><titleStmt><title>MEI demo</title></titleStmt></fileDesc></meiHead><music><body><mdiv><score><section><measure n="7"><staff n="1"><layer n="1"><note pname="c" oct="4" dur="4" accid="s" dots="1"/><rest dur="2"/></layer></staff></measure></section></score></mdiv></body></music></mei>"#;

#[test]
fn parses_supported_subset() {
    let score = parse_mei(FIXTURE).expect("MEI parses");
    assert_eq!(score.metadata.title, "MEI demo");
    assert_eq!(score.parts[0].staves[0].measures[0].number, 7);
    assert_eq!(score.parts[0].staves[0].measures[0].voices[0].len(), 2);
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].pitches[0].alter,
        1
    );
}

#[test]
fn measure_harm_text_round_trips_as_chord_label() {
    let xml = FIXTURE.replace("<measure n=\"7\">", "<measure n=\"7\"><harm>Cmaj7</harm>");
    let report = parse_mei_with_report(&xml).expect("MEI harm parses");
    let measure = &report.score.parts[0].staves[0].measures[0];
    assert_eq!(report.diagnostics.len(), 0);
    assert_eq!(measure.texts.len(), 1);
    assert_eq!(measure.texts[0].style, TextStyle::ChordSymbol);
    assert_eq!(measure.texts[0].text, "Cmaj7");
    let serialized = serialize_mei(&report.score).expect("MEI harm serializes");
    assert!(serialized.contains("<harm>Cmaj7</harm>"));
    let restored = parse_mei(&serialized).expect("serialized MEI harm parses");
    assert_eq!(restored.parts[0].staves[0].measures[0].texts, measure.texts);
}

#[test]
fn editorial_measure_text_round_trips_without_loss() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><reh>A</reh><dir>dolce</dir><dir>D.C. al Fine</dir>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI editorial text parses");
    let measure = &report.score.parts[0].staves[0].measures[0];
    assert!(report.diagnostics.is_empty());
    assert_eq!(measure.rehearsal.as_deref(), Some("A"));
    assert_eq!(measure.expression_text.as_deref(), Some("dolce"));
    assert_eq!(measure.navigation.as_deref(), Some("DaCapoAlFine"));
    let serialized = serialize_mei(&report.score).expect("MEI editorial text serializes");
    assert!(serialized.contains("<reh>A</reh>"));
    assert!(serialized.contains("<dir>dolce</dir>"));
    assert!(serialized.contains("<dir>D.C. al Fine</dir>"));
    let restored = parse_mei(&serialized).expect("serialized MEI editorial text parses");
    let restored_measure = &restored.parts[0].staves[0].measures[0];
    assert_eq!(restored_measure.rehearsal.as_deref(), Some("A"));
    assert_eq!(restored_measure.expression_text.as_deref(), Some("dolce"));
    assert_eq!(restored_measure.navigation.as_deref(), Some("DaCapoAlFine"));
}

#[test]
fn editorial_and_facsimile_attributes_are_source_diagnosed() {
    let xml = FIXTURE.replace(
        "<note pname=\"c\"",
        "<note facs=\"#surface1\" resp=\"#editor\" cert=\"high\" evidence=\"internal\" pname=\"c\"",
    );
    let report = parse_mei_with_report(&xml).expect("MEI editorial attributes parse");
    for attribute in ["facs", "resp", "cert", "evidence"] {
        let diagnostic = report
            .diagnostics
            .iter()
            .find(|diagnostic| {
                diagnostic.code == format!("mei.unsupported-editorial-attribute.{attribute}")
            })
            .expect("editorial attribute diagnostic exists");
        assert_eq!(
            diagnostic.preserved_value.as_deref(),
            Some(match attribute {
                "facs" => "#surface1",
                "resp" => "#editor",
                "cert" => "high",
                "evidence" => "internal",
                _ => unreachable!(),
            })
        );
        assert!(
            diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with(&format!("/@{attribute}")))
        );
    }
}

#[test]
fn facsimile_structure_elements_are_source_diagnosed() {
    let xml = FIXTURE.replace(
            "<music>",
            "<facsimile><surface><zone xml:id=\"zone1\"/><graphic target=\"scan.png\"/></surface></facsimile><music>",
        );
    let report = parse_mei_with_report(&xml).expect("MEI facsimile structure parses");
    for element in ["facsimile", "surface", "zone", "graphic"] {
        assert!(report.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == format!("mei.unsupported-element.{element}")
                && diagnostic
                    .source_location
                    .as_deref()
                    .is_some_and(|path| path.ends_with(&format!("/{element}")))
        }));
    }
}

#[test]
fn valid_harm_timestamp_is_not_reported_when_label_is_invalid() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><harm startid=\"#n1\" tstamp=\"1\">Cfoo</harm>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI harm parses");
    assert!(
        !report
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "mei.unsupported-attribute.harm.tstamp")
    );
    assert!(
        report
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "mei.unsupported-detail.harm")
    );
}

#[test]
fn harm_timestamp_attaches_to_note_at_meter_beat() {
    let xml = r##"<mei><music><body><mdiv><score><section><measure n="1">
            <harm tstamp="2">G7</harm>
            <staff n="1"><layer n="1"><note pname="c" oct="4" dur="4"/>
            <note pname="d" oct="4" dur="4"/></layer></staff>
        </measure></section></score></mdiv></body></music></mei>"##;
    let score = parse_mei(xml).expect("MEI timestamp harm parses");
    assert!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .is_none()
    );
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][1]
            .chord_symbol
            .as_ref()
            .map(|chord| chord.display_text()),
        Some("G7".to_string())
    );
}

#[test]
fn invalid_harm_timestamp_is_source_diagnosed() {
    let xml = r##"<mei><music><body><mdiv><score><section><measure n="1">
            <harm tstamp="zero">G7</harm>
            <staff n="1"><layer n="1"><note pname="c" oct="4" dur="4"/></layer></staff>
        </measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("invalid timestamp remains importable");
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.invalid-value.harm.tstamp"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/@tstamp"))
    }));
}

#[test]
fn harm_timestamp_end_round_trips_to_a_typed_note_address() {
    let xml = r##"<mei><music><body><mdiv><score><section><measure n="1">
            <harm tstamp="1" tstamp2="1m+1">G7</harm>
            <staff n="1"><layer n="1"><note pname="c" oct="4" dur="4"/>
            <note pname="d" oct="4" dur="4"/></layer></staff>
        </measure><measure n="2"><staff n="1"><layer n="1"><note pname="e" oct="4" dur="4"/>
        </layer></staff></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("MEI range harmony remains importable");
    assert!(report.diagnostics.is_empty());
    let chord = report.score.parts[0].staves[0].measures[0].voices[0][0]
        .chord_symbol
        .as_ref()
        .expect("timestamp harmony attaches to its start note");
    assert_eq!(
        chord.range_end,
        Some(NoteAddr {
            part: 0,
            staff: 0,
            measure: 1,
            voice: 0,
            note: 0,
        })
    );
    let serialized = serialize_mei(&report.score).expect("MEI harmony range serializes");
    assert!(serialized.contains("endid=\"#n2_1_1_1\""));
    let restored = parse_mei(&serialized).expect("serialized MEI harmony range parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .as_ref()
            .and_then(|chord| chord.range_end.clone()),
        chord.range_end
    );
}

#[test]
fn unresolved_harm_timestamp_end_is_source_diagnosed() {
    let xml = r##"<mei><music><body><mdiv><score><section><measure n="1">
            <harm tstamp="1" tstamp2="1m+9">G7</harm>
            <staff n="1"><layer n="1"><note pname="c" oct="4" dur="4"/></layer></staff>
        </measure><measure n="2"><staff n="1"><layer n="1"><note pname="e" oct="4" dur="4"/>
        </layer></staff></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("unresolved range remains importable");
    let diagnostic = report
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "mei.unresolved-reference.harm.tstamp2")
        .expect("unresolved tstamp2 is diagnosed");
    assert_eq!(diagnostic.preserved_value.as_deref(), Some("1m+9"));
    assert!(
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("harm@tstamp2"))
    );
}

#[test]
fn unmodeled_harm_attributes_are_source_located() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><harm extender=\"true\" rendgrid=\"gridtext\">Cmaj7</harm>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI harm parses");
    assert_eq!(
        report
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == "mei.unsupported-attribute.harm.rendgrid")
            .count(),
        1
    );
    assert!(
        report.score.parts[0].staves[0].measures[0]
            .texts
            .iter()
            .any(|text| { text.style == TextStyle::ChordSymbol && text.text == "Cmaj7" })
    );
}

#[test]
fn unattached_harm_function_is_source_located() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><harm func=\"D\">Cmaj7</harm>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI unattached function parses");
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.unsupported-attribute.harm.func"
            && diagnostic.preserved_value.as_deref() == Some("D")
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/harm@func"))
    }));
}

#[test]
fn empty_harm_is_source_located() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><harm startid=\"#n1\" func=\"D\"></harm>",
    );
    let report = parse_mei_with_report(&xml).expect("empty MEI harm parses");
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.unsupported-detail.harm"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/harm"))
    }));
}

#[test]
fn self_closing_empty_harm_is_source_located() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><harm startid=\"#n1\" func=\"D\"/>",
    );
    let report = parse_mei_with_report(&xml).expect("self-closing MEI harm parses");
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.unsupported-detail.harm"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/harm"))
    }));
}

#[test]
fn structured_harm_attachment_roundtrips_to_note() {
    let xml = FIXTURE
            .replace(
                "<measure n=\"7\">",
                "<measure n=\"7\"><chordTable><chordDef xml:id=\"harmonychordA\"/></chordTable><harm startid=\"#n1\" place=\"above\" deg=\"V7\" func=\"D\" type=\"roman\" chordref=\"#harmonychordA\">C7add#9b5no3/E</harm>",
            )
            .replace("<note pname=\"c\"", "<note xml:id=\"n1\" pname=\"c\"");
    let report = parse_mei_with_report(&xml).expect("MEI structured harm parses");
    assert!(report.diagnostics.is_empty());
    let note = &report.score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(
        note.chord_symbol,
        Some({
            let mut value = ChordSymbol::default();
            value.root = "C".to_string();
            value.kind = "dominant".to_string();
            value.bass = Some("E".to_string());
            value.placement = Some("above".to_string());
            value.harmonic_degree = Some("V7".to_string());
            value.harmony_function = Some("D".to_string());
            value.harmony_type = Some("roman".to_string());
            value.chord_ref = Some("#harmonychordA".to_string());
            value.degrees = vec![
                ChordDegree {
                    value: 9,
                    alter: 1,
                    kind: "add".to_string(),
                },
                ChordDegree {
                    value: 5,
                    alter: -1,
                    kind: "alter".to_string(),
                },
                ChordDegree {
                    value: 3,
                    alter: 0,
                    kind: "subtract".to_string(),
                },
            ];
            value
        })
    );
    let serialized = serialize_mei(&report.score).expect("MEI structured harm serializes");
    assert!(serialized.contains(
            "<harm startid=\"#n7_1_1_1\" place=\"above\" deg=\"V7\" func=\"D\" type=\"roman\" chordref=\"#harmonychordA\">C7add#9b5no3/E</harm>"
        ));
    let restored = parse_mei_with_report(&serialized).expect("serialized MEI harm parses");
    assert_eq!(
        restored.score.parts[0].staves[0].measures[0].voices[0][0].chord_symbol,
        note.chord_symbol
    );
}

#[test]
fn unresolved_local_harm_chordref_is_source_diagnosed() {
    let xml = FIXTURE
        .replace(
            "<measure n=\"7\">",
            "<measure n=\"7\"><harm startid=\"#n1\" chordref=\"#missing-chord\">C7</harm>",
        )
        .replace("<note pname=\"c\"", "<note xml:id=\"n1\" pname=\"c\"");
    let report = parse_mei_with_report(&xml).expect("MEI unresolved chordref parses");
    let diagnostic = report
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "mei.unresolved-reference.chordref")
        .expect("unresolved local chordref is diagnosed");
    assert!(
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/harm/@chordref"))
    );
    assert_eq!(
        diagnostic.preserved_value.as_deref(),
        Some("#missing-chord")
    );
}

#[test]
fn structured_harm_extender_roundtrips_to_note() {
    let xml = FIXTURE
        .replace(
            "<measure n=\"7\">",
            "<measure n=\"7\"><harm startid=\"#n1\" extender=\"true\">Cmaj7</harm>",
        )
        .replace("<note pname=\"c\"", "<note xml:id=\"n1\" pname=\"c\"");
    let report = parse_mei_with_report(&xml).expect("MEI harm extender parses");
    assert!(report.diagnostics.is_empty());
    let note = &report.score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(
        note.chord_symbol
            .as_ref()
            .is_some_and(|chord| chord.extender)
    );
    let serialized = serialize_mei(&report.score).expect("MEI harm extender serializes");
    assert!(serialized.contains("<harm startid=\"#n7_1_1_1\" extender=\"true\">Cmaj7</harm>"));
    let restored = parse_mei(&serialized).expect("serialized MEI harm extender parses");
    assert!(
        restored.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .as_ref()
            .is_some_and(|chord| chord.extender)
    );
}

#[test]
fn unresolved_structured_harm_is_reported() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><harm startid=\"#missing\">Cmaj7</harm>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI harm parses");
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].texts[0].text,
        "Cmaj7"
    );
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.unsupported-detail.harm"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/harm"))
    }));
}

#[test]
fn cross_measure_pedal_is_applied_and_round_trips() {
    let xml = r##"<mei><music><body><mdiv><score><section><measure n="1"><pedal dir="down" startid="#n1" endid="#n2"/><staff n="1"><layer n="1"><note xml:id="n1" pname="c" oct="4" dur="4"/></layer></staff></measure><measure n="2"><staff n="1"><layer n="1"><note xml:id="n2" pname="d" oct="4" dur="4"/></layer></staff></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("MEI pedal parses");
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let check = |score: &Score| {
        assert!(score.parts[0].staves[0].measures[0].voices[0][0].pedal_start);
        assert!(score.parts[0].staves[0].measures[1].voices[0][0].pedal_end);
    };
    check(&report.score);
    let export = crate::serialize_mei_with_report(&report.score).expect("pedal exports");
    assert!(export.diagnostics.is_empty(), "{:?}", export.diagnostics);
    check(&parse_mei(&export.output).expect("pedal reparses"));
}

#[test]
fn cross_layer_pedal_is_reported_and_not_applied() {
    let xml = r##"<mei><music><body><mdiv><score><section><measure n="1"><pedal dir="down" startid="#n1" endid="#n2"/><staff n="1"><layer n="1"><note xml:id="n1" pname="c" oct="4" dur="4"/></layer></staff></measure><measure n="2"><staff n="1"><layer n="2"><note xml:id="n2" pname="d" oct="4" dur="4"/></layer></staff></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("MEI pedal parses");
    let first = &report.score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(!first.pedal_start);
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.unsupported-detail.pedal"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/pedal"))
    }));
}

#[test]
fn subset_round_trips() {
    let score = parse_mei(FIXTURE).expect("MEI parses");
    let xml = serialize_mei(&score).expect("MEI serializes");
    let restored = parse_mei(&xml).expect("serialized MEI parses");
    assert_eq!(restored.metadata.title, score.metadata.title);
    assert_eq!(restored.parts[0].staves[0].measures[0].voices[0].len(), 2);
}

#[test]
fn tempo_words_and_dynam_words_are_kept() {
    let xml = FIXTURE.replace(
            "</staff></measure>",
            r#"</staff><tempo staff="1" tstamp="1" midi.bpm="132"><rend fontweight="bold">Allegro</rend> con brio</tempo><dynam staff="1" tstamp="1" place="below"><rend fontstyle="italic">cresc.</rend></dynam></measure>"#,
        );
    let report = parse_mei_with_report(&xml).expect("parses");
    let measure = &report.score.parts[0].staves[0].measures[0];
    assert_eq!(measure.tempo, Some(132));
    assert_eq!(measure.tempo_text.as_deref(), Some("Allegro con brio"));
    assert!(
        measure
            .texts
            .iter()
            .any(|text| text.style == TextStyle::Expression && text.text == "cresc.")
    );
    let written = serialize_mei(&report.score).expect("serializes");
    assert!(written.contains(">Allegro con brio</tempo>"));
    let back = parse_mei(&written).expect("reparses");
    let measure = &back.parts[0].staves[0].measures[0];
    assert_eq!(measure.tempo, Some(132));
    assert_eq!(measure.tempo_text.as_deref(), Some("Allegro con brio"));
}

#[test]
fn measure_tempo_round_trips_without_loss() {
    let xml = FIXTURE.replace("<measure n=\"7\">", "<measure n=\"7\"><tempo mm=\"96\"/>");
    let report = parse_mei_with_report(&xml).expect("MEI tempo parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.score.parts[0].staves[0].measures[0].tempo, Some(96));
    let serialized = serialize_mei(&report.score).expect("MEI tempo serializes");
    assert!(serialized.contains("<tempo mm=\"96\"/>"));
    let restored = parse_mei(&serialized).expect("serialized MEI tempo parses");
    assert_eq!(restored.parts[0].staves[0].measures[0].tempo, Some(96));
}

#[test]
fn multiple_mei_layers_round_trip_as_score_voices() {
    let xml = FIXTURE.replace(
        "</layer></staff>",
        "</layer><layer n=\"2\"><note pname=\"g\" oct=\"3\" dur=\"2\"/></layer></staff>",
    );
    let score = parse_mei(&xml).expect("MEI layers parse");
    assert_eq!(score.parts[0].staves[0].measures[0].voices[1].len(), 1);
    let serialized = serialize_mei(&score).expect("MEI layers serialize");
    assert!(serialized.contains("<layer n=\"2\">"));
    let restored = parse_mei(&serialized).expect("serialized MEI layers parse");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[1][0].pitches[0].step,
        Step::G
    );
}

#[test]
fn tuplets_round_trip_without_loss() {
    let xml = FIXTURE
        .replace(
            "<note pname=\"c\"",
            "<tuplet num=\"3\" numbase=\"2\"><note pname=\"c\"",
        )
        .replace("dots=\"1\"/>", "dots=\"1\"/></tuplet>");
    let report = parse_mei_with_report(&xml).expect("MEI tuplet parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].voices[0][0].tuplet,
        Some(TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        })
    );
    let serialized = serialize_mei(&report.score).expect("MEI tuplet serializes");
    assert!(serialized.contains("<tuplet num=\"3\" numbase=\"2\">"));
    let restored = parse_mei(&serialized).expect("serialized MEI tuplet parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].tuplet,
        report.score.parts[0].staves[0].measures[0].voices[0][0].tuplet
    );
}

#[test]
fn grace_notes_round_trip_without_loss() {
    let xml = FIXTURE.replace(
        "<note pname=\"c\"",
        "<note grace=\"unacc\" stem.mod=\"1slash\" pname=\"c\"",
    );
    let report = parse_mei_with_report(&xml).expect("MEI grace parses");
    assert!(report.diagnostics.is_empty());
    let note = &report.score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(note.is_grace);
    assert!(note.grace_slash);
    let serialized = serialize_mei(&report.score).expect("MEI grace serializes");
    assert!(serialized.contains("grace=\"acc\""));
    assert!(serialized.contains("stem.mod=\"1slash\""));
    let restored = parse_mei(&serialized).expect("serialized MEI grace parses");
    assert!(restored.parts[0].staves[0].measures[0].voices[0][0].is_grace);
    assert!(restored.parts[0].staves[0].measures[0].voices[0][0].grace_slash);
}

#[test]
fn multiple_mei_staves_preserve_staff_numbers() {
    let xml = r#"<mei><music><body><mdiv><score><scoreDef><staffGrp><staffDef n="1" clef.shape="G" clef.line="2"/><staffDef n="2" clef.shape="F" clef.line="4"/></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><note pname="c" oct="4" dur="4"/></layer></staff><staff n="2"><layer n="1"><note pname="c" oct="3" dur="4"/></layer></staff></measure></section></score></mdiv></body></music></mei>"#;
    let report = parse_mei_with_report(xml).expect("MEI staves parse");
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.score.parts[0].staves.len(), 2);
    assert_eq!(report.score.parts[0].staves[1].clef, Clef::Bass);
    assert_eq!(
        report.score.parts[0].staves[1].measures[0].voices[0][0].pitches[0].octave,
        3
    );
}

#[test]
fn labelled_mei_staff_defs_import_as_parts_and_round_trip() {
    let xml = r##"<mei><music><body><mdiv><score><scoreDef meter.count="4" meter.unit="4"><staffGrp><staffGrp symbol="bracket" bar.thru="true"><staffDef n="1" clef.shape="G" clef.line="2" label="Flute"/><staffDef n="2" clef.shape="G" clef.line="2"><label>Oboe</label></staffDef></staffGrp><staffGrp symbol="brace"><label>Piano</label><staffDef n="3" clef.shape="G" clef.line="2"/><staffDef n="4" clef.shape="F" clef.line="4"/></staffGrp></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><note pname="c" oct="5" dur="1"/></layer></staff><staff n="2"><layer n="1"><note pname="e" oct="4" dur="1"/></layer></staff><staff n="3"><layer n="1"><note xml:id="rh" pname="g" oct="4" dur="1"/></layer></staff><staff n="4"><layer n="1"><note xml:id="lh" pname="c" oct="3" dur="1"/></layer></staff><harm startid="#rh" endid="#lh">C</harm></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("labelled MEI parses");
    let check = |score: &Score| {
        let names = score
            .parts
            .iter()
            .map(|part| (part.name.as_str(), part.staves.len()))
            .collect::<Vec<_>>();
        assert_eq!(names, vec![("Flute", 1), ("Oboe", 1), ("Piano", 2)]);
        assert_eq!(score.part_groups.len(), 1);
        let group = &score.part_groups[0];
        assert_eq!((group.first_part, group.last_part), (0, 1));
        assert_eq!(group.symbol, PartGroupSymbol::Bracket);
        assert!(group.barlines_connect);
        assert!(score.parts[0].staff_groups.is_empty());
        assert_eq!(score.parts[2].staff_groups.len(), 1);
        assert_eq!(
            score.parts[2].staff_groups[0].symbol,
            PartGroupSymbol::Brace
        );
        assert_eq!(score.parts[2].staves[1].clef, Clef::Bass);
        let rh = &score.parts[2].staves[0].measures[0].voices[0][0];
        let end = rh
            .chord_symbol
            .as_ref()
            .and_then(|chord| chord.range_end.as_ref())
            .expect("harmony range survives the part split");
        assert_eq!((end.part, end.staff, end.measure), (2, 1, 0));
    };
    check(&report.score);
    let serialized = serialize_mei(&report.score).expect("multi-part MEI serializes");
    assert!(serialized.contains("<label>Piano</label>"));
    assert!(serialized.contains("<staffDef n=\"4\""));
    let restored = parse_mei(&serialized).expect("multi-part MEI reparses");
    check(&restored);
}

#[test]
fn multi_part_score_exports_every_part_to_mei() {
    let mut score = Score::new("parts", 120, 4, 4, 0, 1);
    let mut second = score.parts[0].clone();
    second.name = String::new();
    second.short_name = String::new();
    second.staves[0].clef = Clef::Bass;
    score.parts[0].name = "Violin".into();
    score.parts[0].midi_channel = 3;
    score.parts[0].midi_program = 40;
    score.parts.push(second);
    let serialized = serialize_mei(&score).expect("two parts serialize");
    assert!(serialized.contains("<label>Violin</label>"));
    assert!(serialized.contains("<label>Part 2</label>"));
    assert!(serialized.contains("<staff n=\"2\">"));
    let restored = parse_mei(&serialized).expect("two parts reparse");
    assert_eq!(restored.parts.len(), 2);
    assert_eq!(
        (
            restored.parts[0].midi_channel,
            restored.parts[0].midi_program
        ),
        (3, 40)
    );
    assert_eq!(restored.parts[1].staves[0].clef, Clef::Bass);
}

#[test]
fn verovio_style_chords_accidentals_and_verses_import() {
    let xml = r##"<mei><music><body><mdiv><score><scoreDef meter.count="2" meter.unit="4" key.sig="1f"><staffGrp><staffDef n="1" clef.shape="G" clef.line="2"/></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><chord xml:id="c1" dur="4" dots="1" tie="i"><note xml:id="c1a" pname="c" oct="4"/><note pname="e" oct="4"><accid accid="f"/></note><note pname="b" oct="4" accid.ges="f"/><verse n="1"><syl wordpos="i" con="d">Hal</syl></verse><verse n="2"><syl>Sing</syl></verse></chord><note pname="d" oct="5" dur="8"><verse n="1"><syl wordpos="t">le</syl></verse></note></layer></staff><slur startid="#c1a" endid="#c1"/></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("Verovio-style chord parses");
    assert!(
        report
            .diagnostics
            .iter()
            .all(|diagnostic| !diagnostic.code.contains("unsupported")),
        "{:?}",
        report.diagnostics
    );
    let check = |score: &Score| {
        let voice = &score.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(voice.len(), 2);
        let chord = &voice[0];
        assert_eq!(chord.duration, Duration::Quarter);
        assert_eq!(chord.dot_count, 1);
        assert!(chord.tie_start);
        let alters = chord
            .pitches
            .iter()
            .map(|pitch| (pitch.step.clone(), pitch.alter))
            .collect::<Vec<_>>();
        assert_eq!(alters, vec![(Step::C, 0), (Step::E, -1), (Step::B, -1)]);
        let lyric = chord.lyric.as_ref().expect("verse 1 on the chord");
        assert_eq!(
            (lyric.text.as_str(), lyric.syllabic.as_str()),
            ("Hal", "begin")
        );
        assert_eq!(chord.additional_lyrics.len(), 1);
        assert_eq!(chord.additional_lyrics[0].verse, 2);
        assert_eq!(chord.additional_lyrics[0].lyric.text, "Sing");
        let end = voice[1].lyric.as_ref().expect("verse 1 on the second note");
        assert_eq!((end.text.as_str(), end.syllabic.as_str()), ("le", "end"));
    };
    check(&report.score);
    let serialized = serialize_mei(&report.score).expect("chord serializes");
    assert!(serialized.contains("<chord xml:id="));
    assert!(serialized.contains("<verse n=\"2\"><syl>Sing</syl></verse>"));
    let export = crate::serialize_mei_with_report(&report.score).expect("chord export report");
    assert!(export.diagnostics.is_empty(), "{:?}", export.diagnostics);
    let restored = parse_mei(&serialized).expect("chord reparses");
    check(&restored);
}

#[test]
fn measure_level_dynamics_hairpins_and_slurs_cross_barlines() {
    let xml = r##"<mei><music><body><mdiv><score><scoreDef meter.count="2" meter.unit="4"><staffGrp><staffDef n="1" clef.shape="G" clef.line="2"/></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><note xml:id="a" pname="c" oct="4" dur="4"/><note xml:id="b" pname="d" oct="4" dur="4"/></layer></staff><dynam staff="1" tstamp="2">p</dynam><hairpin form="cres" staff="1" startid="#a" endid="#c"/><slur staff="1" startid="#b" endid="#c"/></measure><measure n="2"><staff n="1"><layer n="1"><note xml:id="c" pname="e" oct="4" dur="2"/></layer></staff><dynam staff="1" startid="#c">f</dynam></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("control events parse");
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let check = |score: &Score| {
        let first = &score.parts[0].staves[0].measures[0].voices[0];
        let second = &score.parts[0].staves[0].measures[1].voices[0];
        assert_eq!(first[0].hairpin_start, Some(HairpinKind::Crescendo));
        assert_eq!(first[1].dynamic, Some(Dynamic::P));
        assert!(first[1].slur_start);
        assert!(second[0].hairpin_end);
        assert!(second[0].slur_end);
        assert_eq!(second[0].dynamic, Some(Dynamic::F));
    };
    check(&report.score);
    let export = crate::serialize_mei_with_report(&report.score).expect("control events export");
    assert!(export.diagnostics.is_empty(), "{:?}", export.diagnostics);
    assert!(export.output.contains(
        "<hairpin form=\"cres\" staff=\"1\" startid=\"#n1_1_1_1\" endid=\"#n2_1_1_1\"/>"
    ));
    check(&parse_mei(&export.output).expect("control events reparse"));
}

#[test]
fn mid_piece_meter_key_clef_and_breaks_round_trip() {
    let xml = r##"<mei><music><body><mdiv><score><scoreDef meter.count="4" meter.unit="4" key.sig="0"><staffGrp><staffDef n="1" clef.shape="G" clef.line="2"/><staffDef n="2" clef.shape="F" clef.line="4"/></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><note pname="c" oct="5" dur="1"/></layer></staff><staff n="2"><layer n="1"><note pname="c" oct="3" dur="1"/></layer></staff><tempo mm="90"/></measure><sb/><scoreDef meter.count="3" meter.unit="4" key.sig="2s"><staffGrp><staffDef n="2" clef.shape="G" clef.line="2"/></staffGrp></scoreDef><measure n="2"><staff n="1"><layer n="1"><note pname="d" oct="5" dur="2" dots="1"/></layer></staff><staff n="2"><layer n="1"><note pname="d" oct="4" dur="2" dots="1"/></layer></staff></measure><pb/></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("mid-piece changes parse");
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let check = |score: &Score| {
        assert_eq!(score.settings.time_signature.numerator, 4);
        assert_eq!(score.settings.key_signature.fifths, 0);
        let upper = &score.parts[0].staves[0].measures;
        let lower = &score.parts[0].staves[1].measures;
        assert_eq!(score.parts[0].staves[1].clef, Clef::Bass);
        assert_eq!(upper[0].tempo, Some(90));
        assert!(upper[0].system_break);
        assert!(upper[1].page_break);
        for measures in [upper, lower] {
            assert_eq!(
                measures[1].time_sig.as_ref().map(|time| time.numerator),
                Some(3)
            );
            assert_eq!(measures[1].key_sig.as_ref().map(|key| key.fifths), Some(2));
        }
        assert_eq!(lower[1].clef, Some(Clef::Treble));
        assert_eq!(upper[1].clef, None);
    };
    check(&report.score);
    let export = crate::serialize_mei_with_report(&report.score).expect("changes export");
    assert!(export.diagnostics.is_empty(), "{:?}", export.diagnostics);
    assert!(export.output.contains("<sb/>"));
    assert!(
        export
            .output
            .contains("<scoreDef meter.count=\"3\" meter.unit=\"4\" keysig=\"2s\"/>")
    );
    check(&parse_mei(&export.output).expect("changes reparse"));
}

#[test]
fn verovio_articulations_and_ornament_control_events_round_trip() {
    let xml = r##"<mei><music><body><mdiv><score><scoreDef meter.count="2" meter.unit="4"><staffGrp><staffDef n="1" clef.shape="G" clef.line="2"/></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><note xml:id="a" pname="c" oct="5" dur="4" artic="stacc acc"/><note xml:id="b" pname="d" oct="5" dur="8"><artic artic="ten"/></note><rest xml:id="r" dur="8"/></layer></staff><fermata staff="1" startid="#r"/><mordent staff="1" startid="#a" form="upper"/><turn staff="1" tstamp="2"/><breath staff="1" startid="#b"/></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("articulations parse");
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let check = |score: &Score| {
        let voice = &score.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(
            voice[0].articulations,
            vec![
                Articulation::Staccato,
                Articulation::Accent,
                Articulation::InvertedMordent
            ]
        );
        let mut second = voice[1].articulations.clone();
        second.sort_by_key(|articulation| format!("{articulation:?}"));
        assert_eq!(
            second,
            vec![
                Articulation::BreathMark,
                Articulation::Tenuto,
                Articulation::Turn
            ]
        );
        assert_eq!(voice[2].articulations, vec![Articulation::Fermata]);
    };
    check(&report.score);
    let export = crate::serialize_mei_with_report(&report.score).expect("articulations export");
    assert!(export.diagnostics.is_empty(), "{:?}", export.diagnostics);
    assert!(export.output.contains("artic=\"stacc acc\""));
    assert!(!export.output.contains("<artic "));
    check(&parse_mei(&export.output).expect("articulations reparse"));
}

#[test]
fn beams_and_tuplet_groups_round_trip() {
    let xml = r##"<mei><music><body><mdiv><score><scoreDef meter.count="2" meter.unit="4"><staffGrp><staffDef n="1" clef.shape="G" clef.line="2"/></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><beam><tuplet num="3" numbase="2"><note pname="c" oct="5" dur="8"/><note pname="d" oct="5" dur="8"/><note pname="e" oct="5" dur="8"/></tuplet></beam><beam><note pname="f" oct="5" dur="16"/><beam><note pname="g" oct="5" dur="32"/><note pname="a" oct="5" dur="32"/></beam><note pname="b" oct="5" dur="8"/></beam></layer></staff></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("beams parse");
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let check = |score: &Score| {
        let voice = &score.parts[0].staves[0].measures[0].voices[0];
        let beams = voice.iter().map(|note| note.beam).collect::<Vec<_>>();
        assert_eq!(
            beams,
            vec![
                BeamState::Begin,
                BeamState::Continue,
                BeamState::End,
                BeamState::Begin,
                BeamState::Continue,
                BeamState::Continue,
                BeamState::End,
            ]
        );
        assert!(voice[..3].iter().all(|note| note.tuplet.is_some()));
        assert!(voice[3..].iter().all(|note| note.tuplet.is_none()));
    };
    check(&report.score);
    let serialized = serialize_mei(&report.score).expect("beams serialize");
    assert_eq!(serialized.matches("<tuplet ").count(), 1, "{serialized}");
    assert_eq!(serialized.matches("<beam>").count(), 2);
    assert!(
        serialized.contains("<beam><tuplet num=\"3\" numbase=\"2\">")
            || serialized.contains("<tuplet num=\"3\" numbase=\"2\"><beam>")
    );
    check(&parse_mei(&serialized).expect("beams reparse"));
}

#[test]
fn cross_measure_ottava_round_trips_without_loss() {
    let xml = r##"<mei><music><body><mdiv><score><scoreDef meter.count="1" meter.unit="4"><staffGrp><staffDef n="1" clef.shape="G" clef.line="2"/></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><note xml:id="a" pname="c" oct="6" dur="4"/></layer></staff><octave staff="1" startid="#a" endid="#b" dis="8" dis.place="above"/></measure><measure n="2"><staff n="1"><layer n="1"><note xml:id="b" pname="d" oct="6" dur="4"/></layer></staff></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("ottava parses");
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let check = |score: &Score| {
        let staff = &score.parts[0].staves[0];
        assert!(staff.measures[0].voices[0][0].ottava_start.is_some());
        assert!(staff.measures[1].voices[0][0].ottava_end);
    };
    check(&report.score);
    let export = crate::serialize_mei_with_report(&report.score).expect("ottava exports");
    assert!(export.diagnostics.is_empty(), "{:?}", export.diagnostics);
    check(&parse_mei(&export.output).expect("ottava reparses"));
}

#[test]
fn verovio_output_forms_import_empty_title_tie_space_and_mrest() {
    // Shapes Verovio writes when it re-encodes MEI or converts MusicXML.
    let xml = r##"<mei meiversion="6.0-dev"><meiHead><fileDesc><titleStmt><title /></titleStmt></fileDesc></meiHead><music><body><mdiv><score><scoreDef keysig="0" meter.count="2" meter.unit="4"><staffGrp><staffDef n="1" clef.shape="G" clef.line="2"/></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><space dur="4"/><chord xml:id="c" dur="4"><note xml:id="c1" pname="c" oct="5"/><note xml:id="c2" pname="e" oct="5"/></chord></layer></staff><dynam staff="1" startid="#c">p</dynam><tie startid="#c1" endid="#d1"/></measure><measure n="2"><staff n="1"><layer n="1"><note xml:id="d1" pname="c" oct="5" dur="4"><verse n="1"><syl>la</syl></verse></note><rest dur="4"/></layer></staff></measure><measure n="3"><staff n="1"><layer n="1"><mRest xml:id="m3"/></layer></staff><fermata staff="1" startid="#m3"/></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("Verovio forms parse");
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let staff = &report.score.parts[0].staves[0];
    let first = &staff.measures[0].voices[0];
    assert!(first[0].is_rest);
    assert!(first[1].tie_start);
    // The <tie> starts on the chord's C only.
    assert_eq!(first[1].pitch_tie_starts, vec![true, false]);
    assert_eq!(first[1].dynamic, Some(Dynamic::P));
    let second = &staff.measures[1].voices[0][0];
    assert!(second.tie_end);
    assert_eq!(
        second.lyric.as_ref().map(|lyric| lyric.text.as_str()),
        Some("la")
    );
    let rest = &staff.measures[2].voices[0];
    assert_eq!(rest.len(), 1);
    assert!(rest[0].is_plain_whole_rest());
    assert_eq!(rest[0].articulations, vec![Articulation::Fermata]);
    assert_eq!(staff.measures[2].multi_rest_count, None);
    let serialized = serialize_mei(&report.score).expect("Verovio forms export");
    assert!(serialized.contains("<mRest xml:id="));
    let restored = parse_mei(&serialized).expect("Verovio forms reparse");
    let restored_rest = &restored.parts[0].staves[0].measures[2].voices[0];
    assert_eq!(restored_rest.len(), 1);
    assert!(restored_rest[0].is_plain_whole_rest());
    assert_eq!(restored_rest[0].articulations, vec![Articulation::Fermata]);
}

#[test]
fn typed_measure_texts_round_trip_as_dir() {
    let mut score = Score::new("texts", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].texts.push({
        let mut value = StyledText::new(TextStyle::Technique, "pizz. & sul tasto");
        value.placement = Some("above".into());
        value
    });
    let export = crate::serialize_mei_with_report(&score).expect("texts export");
    assert!(export.diagnostics.is_empty(), "{:?}", export.diagnostics);
    assert!(export.output.contains("<dir type=\"acorde-technique\" staff=\"1\" tstamp=\"1\" place=\"above\">pizz. &amp; sul tasto</dir>"));
    let restored = parse_mei(&export.output).expect("texts reparse");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].texts,
        score.parts[0].staves[0].measures[0].texts
    );
}

#[test]
fn mei5_score_def_children_and_ppq_tuplets_import() {
    let xml = r##"<mei meiversion="5.1"><music><body><mdiv><score><scoreDef><staffGrp><staffDef n="1" lines="5" ppq="480"><label>Cello</label><clef shape="F" line="4"/><keySig sig="2s"/><meterSig count="3" unit="4"/></staffDef></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><note dur="8" dur.ppq="160" pname="d" oct="3"/><note dur="8" dur.ppq="160" pname="e" oct="3"/><note dur="8" dur.ppq="160" pname="f" oct="3" accid.ges="s"/><note dur="2" dur.ppq="960" pname="g" oct="3"/></layer></staff></measure><scoreDef><staffGrp><staffDef n="1"><clef shape="C" line="3"/><keySig sig="1f"/><meterSig count="2" unit="4"/></staffDef></staffGrp></scoreDef><measure n="2"><staff n="1"><layer n="1"><note dur="2" pname="c" oct="4"/></layer></staff></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("MEI 5 scoreDef children parse");
    let score = &report.score;
    assert_eq!(score.parts[0].name, "Cello");
    assert_eq!(score.parts[0].staves[0].clef, Clef::Bass);
    assert_eq!(score.settings.key_signature.fifths, 2);
    assert_eq!(score.settings.time_signature.numerator, 3);
    let first = &score.parts[0].staves[0].measures[0].voices[0];
    let triplet = TupletInfo {
        actual_notes: 3,
        normal_notes: 2,
    };
    assert!(
        first[..3]
            .iter()
            .all(|note| note.tuplet.as_ref() == Some(&triplet))
    );
    assert!(first[3].tuplet.is_none());
    let second = &score.parts[0].staves[0].measures[1];
    assert_eq!(second.clef, Some(Clef::Alto));
    assert_eq!(second.key_sig.as_ref().map(|key| key.fifths), Some(-1));
    assert_eq!(second.time_sig.as_ref().map(|time| time.numerator), Some(2));
}

#[test]
fn named_single_part_keeps_name_and_brace_through_mei() {
    let mut score = Score::new("piano", 120, 4, 4, 0, 1);
    let mut lower = score.parts[0].staves[0].clone();
    lower.clef = Clef::Bass;
    score.parts[0].staves.push(lower);
    score.parts[0].name = "Piano".into();
    score.parts[0].staff_groups.push(StaffGroup {
        first_staff: 0,
        last_staff: 1,
        symbol: PartGroupSymbol::Brace,
        barlines_connect: true,
    });
    let serialized = serialize_mei(&score).expect("piano serializes");
    assert!(
        serialized.contains("<staffGrp symbol=\"brace\" bar.thru=\"true\"><label>Piano</label>")
    );
    let restored = parse_mei(&serialized).expect("piano reparses");
    assert_eq!(restored.parts.len(), 1);
    assert_eq!(restored.parts[0].name, "Piano");
    assert_eq!(restored.parts[0].staff_groups, score.parts[0].staff_groups);
    assert_eq!(restored.parts[0].staves[1].clef, Clef::Bass);
}

#[test]
fn tablature_tab_groups_import_pitch_from_tuning() {
    let xml = r##"<mei><music><body><mdiv><score><scoreDef><staffGrp><staffDef n="1" notationtype="tab.guitar" lines="6"><label>Guitar</label><clef shape="TAB" line="5"/><tuning><course n="6" oct="2" pname="e"/><course n="5" oct="2" pname="a"/><course n="4" oct="3" pname="d"/><course n="3" oct="3" pname="g"/><course n="2" oct="3" pname="b"/><course n="1" oct="4" pname="e"/></tuning><meterSig count="4" unit="4"/></staffDef></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><tabGrp dur="2"><tabDurSym/><note tab.fret="3" tab.course="6"/><note tab.fret="0" tab.course="1"/></tabGrp><tabGrp dur="2"><note tab.fret="2" tab.course="4"/></tabGrp></layer></staff></measure></section></score></mdiv></body></music></mei>"##;
    let score = parse_mei(xml).expect("tablature parses");
    let staff = &score.parts[0].staves[0];
    let tab = staff.tablature.as_ref().expect("tuning becomes tablature");
    assert_eq!(tab.lines, 6);
    assert_eq!(tab.tuning_midi, vec![40, 45, 50, 55, 59, 64]);
    let voice = &staff.measures[0].voices[0];
    assert_eq!(voice.len(), 2);
    let midis = voice[0]
        .pitches
        .iter()
        .map(Pitch::to_midi)
        .collect::<Vec<_>>();
    assert_eq!(midis, vec![43, 64]);
    // Course 6 (the low E) is acorde's string 1.
    assert_eq!(
        voice[0].tab_position,
        Some(acorde_core::TabPosition { string: 1, fret: 3 })
    );
    assert_eq!(voice[0].tab_positions.len(), 2);
    assert_eq!(voice[1].pitches[0].to_midi(), 52);
}

#[test]
fn tablature_round_trips_through_mei_tab_groups() {
    let xml = include_str!("../../../../tests/fixtures/external_tab.musicxml");
    let score = crate::parse_musicxml(xml).expect("tab MusicXML parses");
    let export = crate::serialize_mei_with_report(&score).expect("tab exports");
    assert!(export.diagnostics.is_empty(), "{:?}", export.diagnostics);
    assert!(export.output.contains("notationtype=\"tab.guitar\""));
    assert!(export.output.contains("<tabGrp "));
    // MusicXML <string>6</string> (the low E) is MEI course 6; course 1 is the high E.
    assert!(export.output.contains("tab.course=\"6\" tab.fret=\"3\""));
    assert!(
        export
            .output
            .contains("<course n=\"6\" pname=\"e\" oct=\"2\"/>")
    );
    let restored = parse_mei(&export.output).expect("tab reparses");
    let tab = |score: &Score| {
        let staff = &score.parts[0].staves[0];
        (
            staff.tablature.as_ref().map(|tab| tab.tuning_midi.clone()),
            staff.measures[0].voices[0]
                .iter()
                .map(|note| (note.pitches.clone(), note.tab_position.clone()))
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(tab(&restored), tab(&score));
}

#[test]
fn repeated_measure_numbers_keep_unique_ids() {
    let mut score = Score::new("dup", 120, 4, 4, 0, 2);
    for measure in &mut score.parts[0].staves[0].measures {
        measure.number = 1;
    }
    score.parts[0].staves[0].measures[1].voices[0][0]
        .articulations
        .push(Articulation::Fermata);
    let serialized = serialize_mei(&score).expect("serializes");
    let ids = serialized
        .match_indices("xml:id=\"")
        .map(|(index, _)| serialized[index + 8..].split('"').next().unwrap_or(""))
        .collect::<Vec<_>>();
    let unique = ids.iter().collect::<HashSet<_>>();
    assert_eq!(unique.len(), ids.len(), "{ids:?}");
    let restored = parse_mei(&serialized).expect("reparses");
    let staff = &restored.parts[0].staves[0];
    assert!(staff.measures[0].voices[0][0].articulations.is_empty());
    assert_eq!(
        staff.measures[1].voices[0][0].articulations,
        vec![Articulation::Fermata]
    );
}

#[test]
fn nested_mei_staff_group_round_trips_without_becoming_part_group() {
    let xml = r#"<mei><music><body><mdiv><score><scoreDef><staffGrp><staffGrp symbol="brace" bar.thru="true"><staffDef n="1" clef.shape="G" clef.line="2"/><staffDef n="2" clef.shape="F" clef.line="4"/></staffGrp><staffDef n="3" clef.shape="G" clef.line="2"/></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><note pname="c" oct="4" dur="4"/></layer></staff><staff n="2"><layer n="1"><note pname="c" oct="3" dur="4"/></layer></staff><staff n="3"><layer n="1"><note pname="g" oct="4" dur="4"/></layer></staff></measure></section></score></mdiv></body></music></mei>"#;
    let report = parse_mei_with_report(xml).expect("MEI staff group parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.score.parts.len(), 1);
    assert_eq!(report.score.part_groups.len(), 0);
    assert_eq!(report.score.parts[0].staff_groups.len(), 1);
    let group = &report.score.parts[0].staff_groups[0];
    assert_eq!((group.first_staff, group.last_staff), (0, 1));
    assert_eq!(group.symbol, PartGroupSymbol::Brace);
    assert!(group.barlines_connect);
    let serialized = serialize_mei(&report.score).expect("MEI staff group serializes");
    assert!(serialized.contains("<staffGrp symbol=\"brace\" bar.thru=\"true\">"));
    let restored = parse_mei(&serialized).expect("serialized MEI staff group parses");
    assert_eq!(
        restored.parts[0].staff_groups,
        report.score.parts[0].staff_groups
    );
}

#[test]
fn requested_accidentals_round_trip_as_accid_children() {
    let mut score = parse_mei(FIXTURE).expect("fixture parses");
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice[0].set_accidental_display(0, AccidentalDisplay::Parenthesized);
    let mut chord = Note::new(Pitch::new(Step::C, 4), Duration::Half);
    chord.pitches.push(Pitch::new(Step::E, 4));
    chord.set_accidental_display(1, AccidentalDisplay::Cautionary);
    voice[1] = chord;
    let written = serialize_mei(&score).expect("serializes");
    assert!(written.contains(r#"<accid accid="s" enclose="paren"/>"#));
    assert!(written.contains(r#"<accid accid="n" func="caution"/>"#));
    let back = parse_mei(&written).expect("reparses");
    let voice = &back.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice[0].pitches[0].alter, 1);
    assert_eq!(
        voice[0].accidental_display(0),
        AccidentalDisplay::Parenthesized
    );
    assert_eq!(voice[1].accidental_display(0), AccidentalDisplay::Auto);
    assert_eq!(
        voice[1].accidental_display(1),
        AccidentalDisplay::Cautionary
    );
}

#[test]
fn quarter_accidentals_round_trip() {
    let xml = FIXTURE.replace("accid=\"s\"", "accid=\"qs\"");
    let score = parse_mei(&xml).expect("MEI quarter-tone parses");
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].pitches[0].microtone_cents,
        50
    );
    let serialized = serialize_mei(&score).expect("MEI quarter-tone serializes");
    assert!(serialized.contains("accid=\"qs\""));
}

#[test]
fn ties_round_trip_without_loss() {
    let xml = FIXTURE.replace("pname=\"c\"", "pname=\"c\" tie=\"i\"");
    let report = parse_mei_with_report(&xml).expect("MEI tie parses");
    assert!(report.diagnostics.is_empty());
    let note = &report.score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(note.tie_start);
    let serialized = serialize_mei(&report.score).expect("MEI tie serializes");
    assert!(serialized.contains("tie=\"i\""));
    let restored = parse_mei(&serialized).expect("serialized MEI tie parses");
    assert!(restored.parts[0].staves[0].measures[0].voices[0][0].tie_start);
}

#[test]
fn dynamics_round_trip_without_loss() {
    let xml = FIXTURE.replace("<note pname=\"c\"", "<dynam>mf</dynam><note pname=\"c\"");
    let report = parse_mei_with_report(&xml).expect("MEI dynamic parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].voices[0][0].dynamic,
        Some(Dynamic::Mf)
    );
    let serialized = serialize_mei(&report.score).expect("MEI dynamic serializes");
    assert!(serialized.contains("<dynam staff=\"1\" startid=\"#n"));
    assert!(serialized.contains(">mf</dynam>"));
    let restored = parse_mei(&serialized).expect("serialized MEI dynamic parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].dynamic,
        Some(Dynamic::Mf)
    );
}

#[test]
fn articulations_round_trip_without_loss() {
    let xml = FIXTURE.replace(
        "<note pname=\"c\"",
        "<artic artic=\"stacc\"/><note pname=\"c\"",
    );
    let report = parse_mei_with_report(&xml).expect("MEI articulation parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].voices[0][0].articulations,
        vec![Articulation::Staccato]
    );
    let serialized = serialize_mei(&report.score).expect("MEI articulation serializes");
    assert!(serialized.contains(" artic=\"stacc\""));
    let restored = parse_mei(&serialized).expect("serialized MEI articulation parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].articulations,
        vec![Articulation::Staccato]
    );
}

#[test]
fn repeat_barlines_round_trip_without_loss() {
    let xml = FIXTURE.replace(
        "</layer></staff>",
        "</layer><barLine form=\"rptstart\"/><barLine form=\"rptend\"/></staff>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI barlines parse");
    assert!(report.diagnostics.is_empty());
    let measure = &report.score.parts[0].staves[0].measures[0];
    assert_eq!(measure.barline_left, Barline::RepeatStart);
    assert_eq!(measure.barline_right, Barline::RepeatEnd);
    let serialized = serialize_mei(&report.score).expect("MEI barlines serialize");
    assert!(serialized.contains("left=\"rptstart\"") && serialized.contains("right=\"rptend\""));
    let restored = parse_mei(&serialized).expect("serialized MEI barlines parse");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].barline_right,
        Barline::RepeatEnd
    );
}

#[test]
fn multi_rest_round_trips_without_loss() {
    let xml = FIXTURE.replace("<layer n=\"1\">", "<layer n=\"1\"><multiRest num=\"3\"/>");
    let report = parse_mei_with_report(&xml).expect("MEI multi-rest parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].multi_rest_count,
        Some(3)
    );
    let serialized = serialize_mei(&report.score).expect("MEI multi-rest serializes");
    assert!(serialized.contains("<multiRest num=\"3\"/>"));
    let restored = parse_mei(&serialized).expect("serialized MEI multi-rest parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].multi_rest_count,
        Some(3)
    );
}

#[test]
fn lyrics_round_trip_without_loss() {
    let xml = FIXTURE.replace(
        "<note pname=\"c\"",
        "<verse><syl>hello</syl></verse><note pname=\"c\"",
    );
    let report = parse_mei_with_report(&xml).expect("MEI lyric parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].voices[0][0]
            .lyric
            .as_ref()
            .map(|lyric| lyric.text.as_str()),
        Some("hello")
    );
    let serialized = serialize_mei(&report.score).expect("MEI lyric serializes");
    assert!(serialized.contains("<syl>hello</syl>"));
    let restored = parse_mei(&serialized).expect("serialized MEI lyric parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0]
            .lyric
            .as_ref()
            .map(|lyric| lyric.text.as_str()),
        Some("hello")
    );
}

#[test]
fn slur_ids_round_trip_without_loss() {
    let xml = r##"<mei><music><body><mdiv><score><section><measure n="1"><staff n="1"><layer n="1"><note xml:id="a" pname="c" oct="4" dur="4"/><note xml:id="b" pname="d" oct="4" dur="4"/><slur startid="#a" endid="#b"/></layer></staff></measure></section></score></mdiv></body></music></mei>"##;
    let report = parse_mei_with_report(xml).expect("MEI slur parses");
    assert!(report.diagnostics.is_empty());
    let voice = &report.score.parts[0].staves[0].measures[0].voices[0];
    assert!(voice[0].slur_start);
    assert!(voice[1].slur_end);
    let serialized = serialize_mei(&report.score).expect("MEI slur serializes");
    assert!(serialized.contains("<slur staff=\"1\" startid=\"#n1_1_1_1\" endid=\"#n1_1_1_2\"/>"));
    let restored = parse_mei(&serialized).expect("serialized MEI slur parses");
    assert!(restored.parts[0].staves[0].measures[0].voices[0][0].slur_start);
    assert!(restored.parts[0].staves[0].measures[0].voices[0][1].slur_end);
}

#[test]
fn report_marks_unsupported_elements() {
    let xml = FIXTURE.replace(
        "<note pname=\"c\"",
        "<ornam>unmeasured-tremolo</ornam><note pname=\"c\"",
    );
    let report = parse_mei_with_report(&xml).expect("MEI report parses");
    assert_eq!(report.format, "mei");
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].code, "mei.unsupported-element.ornam");
    assert_eq!(
        report.diagnostics[0].source_location.as_deref(),
        Some("/mei/music/body/mdiv/score/section/measure/staff/layer/ornam")
    );
    assert_eq!(
        report.diagnostics[0].severity,
        crate::DiagnosticSeverity::Warning
    );
    assert!(
        report.diagnostics[0]
            .loss_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("outside"))
    );
}

#[test]
fn chord_definition_round_trips_as_structured_tab_data() {
    let xml = FIXTURE.replace(
            "<section>",
            "<section><chordTable><chordDef xml:id=\"harmonychordA\" label=\"C\" type=\"guitar\" tab.pos=\"3\" tab.strings=\"e2a2d3g3b3e4\"><chordMember xml:id=\"member1\" pname=\"c\" oct=\"4\" tab.string=\"5\" tab.fret=\"3\" tab.fing=\"3\"/><chordMember xml:id=\"member2\" tab.string=\"4\" tab.fret=\"2\"/><barre startid=\"#member1\" endid=\"#member2\" fret=\"3\" label=\"index\" type=\"full\"/></chordDef></chordTable>",
        );
    let report = parse_mei_with_report(&xml).expect("MEI chord definition report parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.score.chord_definitions.len(), 1);
    let definition = &report.score.chord_definitions[0];
    assert_eq!(definition.id.as_deref(), Some("harmonychordA"));
    assert_eq!(definition.label.as_deref(), Some("C"));
    assert_eq!(definition.fret_position, Some(3));
    assert_eq!(definition.members.len(), 2);
    assert_eq!(definition.members[0].tab_string, Some(5));
    assert_eq!(definition.members[0].tab_fret, Some(3));
    assert_eq!(definition.members[0].fingering, Some(3));
    assert_eq!(definition.members[1].pitch, None);
    assert_eq!(definition.barres.len(), 1);
    assert_eq!(
        definition.barres[0].start_member.as_deref(),
        Some("#member1")
    );
    assert_eq!(definition.barres[0].end_member.as_deref(), Some("#member2"));
    assert_eq!(definition.barres[0].fret, Some(3));
    let serialized = serialize_mei(&report.score).expect("MEI chord definition serializes");
    let restored = parse_mei(&serialized).expect("serialized MEI chord definition parses");
    assert_eq!(restored.chord_definitions, report.score.chord_definitions);
}

#[test]
fn chord_definition_invalid_member_values_are_source_diagnosed() {
    let xml = FIXTURE.replace(
            "<section>",
            "<section><chordTable><chordDef xml:id=\"bad\" vendorHint=\"keep\"><chordMember tab.string=\"x\" tab.fret=\"999999\" tab.fing=\"x\" accid.ges=\"weird\" pname=\"c\"/><barre startid=\"#missing\" fret=\"x\"/></chordDef></chordTable>",
        );
    let report = parse_mei_with_report(&xml).expect("MEI invalid chord definition parses");
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.unsupported-detail.chord-member-value"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/chordMember"))
    }));
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.unsupported-detail.chord-barre-value"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/barre"))
    }));
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.unresolved-reference.barre"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/@startid"))
    }));
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.unsupported-attribute.chordDef.chord-definition"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/chordDef/@vendorHint"))
            && diagnostic.preserved_value.as_deref() == Some("keep")
    }));
}

#[test]
fn orphan_chord_definition_elements_are_source_diagnosed() {
    let xml = FIXTURE.replace(
        "<section>",
        "<section><chordMember tab.string=\"1\"/><barre startid=\"#missing\" fret=\"1\"/>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI orphan chord elements parse");
    let diagnostics = report
        .diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic.code == "mei.unsupported-detail.orphan-chord-definition-element"
        })
        .collect::<Vec<_>>();
    assert_eq!(diagnostics.len(), 2);
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.source_location.is_some())
    );
}

#[test]
fn duplicate_chord_definition_ids_are_source_diagnosed() {
    let xml = FIXTURE.replace(
            "<section>",
            "<section><chordTable><chordDef xml:id=\"dup\"/><chordDef xml:id=\"dup\"><chordMember xml:id=\"member\"/><chordMember xml:id=\"member\"/></chordDef></chordTable>",
        );
    let report = parse_mei_with_report(&xml).expect("MEI duplicate IDs parse");
    let diagnostics = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "mei.duplicate-id.chord-definition")
        .collect::<Vec<_>>();
    assert_eq!(diagnostics.len(), 2);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/chordDef/@xml:id"))
            && diagnostic.preserved_value.as_deref() == Some("dup")
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/chordMember/@xml:id"))
            && diagnostic.preserved_value.as_deref() == Some("member")
    }));
}

#[test]
fn duplicate_note_ids_are_source_diagnosed() {
    let xml = FIXTURE
        .replace("<note pname=\"c\"", "<note xml:id=\"note-dup\" pname=\"c\"")
        .replace(
            "<rest dur=\"2\"/>",
            "<note xml:id=\"note-dup\" pname=\"d\" oct=\"4\" dur=\"4\"/><rest dur=\"2\"/>",
        );
    let report = parse_mei_with_report(&xml).expect("MEI duplicate note IDs parse");
    let diagnostic = report
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "mei.duplicate-id")
        .expect("duplicate note ID is diagnosed");
    assert!(
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/note/@xml:id"))
    );
    assert_eq!(diagnostic.preserved_value.as_deref(), Some("note-dup"));
}

#[test]
fn figured_bass_display_text_round_trips_without_loss() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><fb><f extender=\"true\">6</f></fb>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI figured bass parses");
    assert!(report.diagnostics.is_empty());
    let measure = &report.score.parts[0].staves[0].measures[0];
    assert_eq!(
        measure.texts,
        vec![StyledText::new(TextStyle::FiguredBass, "6".to_string())]
    );
    assert_eq!(
        measure.figured_bass,
        vec![{
            let mut value = FiguredBassFigure::default();
            value.number = "6".to_string();
            value.extender = true;
            value
        }]
    );
    let serialized = serialize_mei(&report.score).expect("MEI figured bass serializes");
    assert!(serialized.contains("<fb><f extender=\"true\">6</f></fb>"));
    let restored = parse_mei(&serialized).expect("serialized MEI figured bass parses");
    assert_eq!(restored.parts[0].staves[0].measures[0].texts, measure.texts);
    assert_eq!(
        restored.parts[0].staves[0].measures[0].figured_bass,
        measure.figured_bass
    );
}

#[test]
fn structured_figured_bass_figures_round_trip_in_order() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><fb><f>6</f><f>4</f></fb>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI figured bass parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        report.score.parts[0].staves[0].measures[0]
            .figured_bass
            .iter()
            .map(|figure| figure.number.as_str())
            .collect::<Vec<_>>(),
        vec!["6", "4"]
    );
    let serialized = serialize_mei(&report.score).expect("MEI figured bass serializes");
    assert!(serialized.contains("<fb><f>6</f><f>4</f></fb>"));
}

#[test]
fn mei_figured_bass_accidental_is_structured_and_round_trips() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><fb><f>#6</f><f>♭4</f><f>♮3</f></fb>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI figured-bass accidentals parse");
    assert!(report.diagnostics.is_empty());
    let figures = &report.score.parts[0].staves[0].measures[0].figured_bass;
    assert_eq!(figures[0].alter.as_deref(), Some("1"));
    assert_eq!(figures[0].number, "6");
    assert_eq!(figures[1].alter.as_deref(), Some("-1"));
    assert_eq!(figures[2].alter.as_deref(), Some("0"));
    let serialized = serialize_mei(&report.score).expect("MEI figured-bass serializes");
    assert!(serialized.contains("<f>#6</f><f>b4</f><f>♮3</f>"));
    let restored = parse_mei(&serialized).expect("serialized MEI parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].figured_bass,
        figures.clone()
    );
}

#[test]
fn mei_figured_bass_common_decorations_are_structured_and_round_trip() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><fb><f>|3</f><f>4+</f><f>(#6)</f></fb>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI figured-bass decorations parse");
    assert!(report.diagnostics.is_empty());
    let figures = &report.score.parts[0].staves[0].measures[0].figured_bass;
    assert_eq!(figures[0].prefix.as_deref(), Some("|"));
    assert_eq!(figures[0].number, "3");
    assert_eq!(figures[1].number, "4");
    assert_eq!(figures[1].suffix.as_deref(), Some("+"));
    assert_eq!(figures[2].prefix.as_deref(), Some("("));
    assert_eq!(figures[2].alter.as_deref(), Some("1"));
    assert_eq!(figures[2].number, "6");
    assert_eq!(figures[2].suffix.as_deref(), Some(")"));
    let serialized = serialize_mei(&report.score).expect("MEI figured-bass serializes");
    assert!(serialized.contains("<f>|3</f><f>4+</f><f>(#6)</f>"));
    let restored = parse_mei(&serialized).expect("serialized MEI parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].figured_bass,
        figures.clone()
    );
}

#[test]
fn figured_bass_unsupported_child_is_source_located() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><fb><f><rend>6</rend></f></fb>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI figured bass parses");
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(
        report.diagnostics[0].code,
        "mei.unsupported-detail.figured-bass-figure"
    );
    assert_eq!(
        report.diagnostics[0].source_location.as_deref(),
        Some("/mei/music/body/mdiv/score/section/measure/fb/f/rend")
    );
}

#[test]
fn figured_bass_unsupported_attribute_is_source_located() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\"><fb><f startid=\"#n1\">6</f></fb>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI figured bass parses");
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(
        report.diagnostics[0].code,
        "mei.unsupported-detail.figured-bass-figure-attribute"
    );
    assert!(
        report.diagnostics[0]
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/fb/f/startid"))
    );
}

#[test]
fn report_bounds_repeated_loss_diagnostics() {
    let repeated = "<ornam>unmeasured-tremolo</ornam>".repeat(MAX_MEI_DIAGNOSTICS + 8);
    let xml = FIXTURE.replace("<note pname=\"c\"", &format!("{repeated}<note pname=\"c\""));
    let report = parse_mei_with_report(&xml).expect("MEI report parses");
    assert_eq!(report.diagnostics.len(), MAX_MEI_DIAGNOSTICS + 1);
    assert_eq!(
        report
            .diagnostics
            .last()
            .map(|diagnostic| diagnostic.code.as_str()),
        Some("mei.unsupported-elements.truncated")
    );
}

#[test]
fn ornaments_round_trip_without_loss() {
    let xml = FIXTURE.replace(
        "<note pname=\"c\"",
        "<ornam>mordent</ornam><note pname=\"c\"",
    );
    let report = parse_mei_with_report(&xml).expect("MEI ornament parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].voices[0][0].articulations,
        vec![Articulation::Mordent]
    );
    let serialized = serialize_mei(&report.score).expect("MEI ornament serializes");
    assert!(serialized.contains("<mordent staff=\"1\" startid=\"#n"));
    assert!(serialized.contains(" form=\"lower\"/>"));
    let restored = parse_mei(&serialized).expect("serialized MEI ornament parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].articulations,
        vec![Articulation::Mordent]
    );
}

#[test]
fn export_report_marks_unrepresentable_score_fields() {
    let mut score = Score::new("loss", 120, 4, 4, 0, 1);
    score.parts[0].midi_channel = 2;
    score.parts[0].midi_program = 40;
    score.parts[0].midi_pitch_bends = vec![acorde_core::MidiPitchBend {
        tick: 0,
        channel: 2,
        value: 128,
    }];
    let note = &mut score.parts[0].staves[0].measures[0].voices[0][0];
    note.tab_position = Some(acorde_core::TabPosition { string: 1, fret: 3 });
    note.guitar_technique = Some(acorde_core::GuitarTechnique::Bend);
    note.offset_y = Some(4.0);
    let diagnostics = export_loss_diagnostics(&score);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref()
            == Some("/score/part/1/staff/1/measure/1/voice/1/note/1/placement")
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref()
            == Some("/score/part/1/staff/1/measure/1/voice/1/note/1/tab_position")
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref()
            == Some("/score/part/1/staff/1/measure/1/voice/1/note/1/guitar_technique")
    }));
    // Channel and program travel as <instrDef>; only the event streams are lost.
    assert!(!diagnostics.iter().any(|diagnostic| {
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/midi_channel") || path.ends_with("/midi_program"))
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref() == Some("/score/part/1/midi_pitch_bends")
    }));
}

#[test]
fn report_marks_flattened_staff_and_layer_numbers() {
    let xml = FIXTURE
        .replace("<staff n=\"1\">", "<staff n=\"33\">")
        .replace("<layer n=\"1\">", "<layer n=\"3\">");
    let report = parse_mei_with_report(&xml).expect("MEI report parses");
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].code, "mei.flattened-staff");
    assert_eq!(report.diagnostics[0].preserved_value.as_deref(), Some("33"));
}

#[test]
fn parses_measure_meter_attributes_without_loss() {
    let xml = FIXTURE.replace(
        "<measure n=\"7\">",
        "<measure n=\"7\" meter.count=\"6\" meter.unit=\"8\">",
    );
    let report = parse_mei_with_report(&xml).expect("MEI report parses");
    let measure = &report.score.parts[0].staves[0].measures[0];
    assert_eq!(
        measure
            .time_sig
            .as_ref()
            .map(|ts| (ts.numerator, ts.denominator)),
        Some((6, 8))
    );
    assert!(report.diagnostics.is_empty());
}

#[test]
fn reports_invalid_measure_meter_and_tempo_values_without_silent_fallback() {
    let xml = FIXTURE
        .replace(
            "<measure n=\"7\">",
            "<measure n=\"unknown\" meter.count=\"six\" meter.unit=\"3\">",
        )
        .replace("<note pname=\"c\"", "<tempo mm=\"0\"/><note pname=\"c\"");
    let report = parse_mei_with_report(&xml).expect("invalid MEI values remain importable");
    let codes = report
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect::<Vec<_>>();
    assert!(codes.contains(&"mei.invalid-value.measure.n"));
    assert!(codes.contains(&"mei.invalid-value.measure.meter.count"));
    assert!(codes.contains(&"mei.invalid-value.measure.meter.unit"));
    assert!(codes.contains(&"mei.invalid-value.tempo.mm"));
    assert!(report.diagnostics.iter().all(|diagnostic| {
        diagnostic.preserved_value.is_some() && diagnostic.source_location.is_some()
    }));
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].number, 1,
        "invalid measure numbers use the documented fallback"
    );
}

#[test]
fn parses_score_definitions_without_loss() {
    let xml = FIXTURE.replace(
        "<music>",
        "<music><scoreDef meter.count=\"3\" meter.unit=\"4\"><staffDef n=\"1\"/></scoreDef>",
    );
    let report = parse_mei_with_report(&xml).expect("MEI report parses");
    assert_eq!(report.score.settings.time_signature.numerator, 3);
    assert_eq!(report.score.settings.time_signature.denominator, 4);
    assert!(report.diagnostics.is_empty());
}

#[test]
fn parses_score_key_and_clef_without_loss() {
    let xml = FIXTURE.replace(
            "<music>",
            "<music><scoreDef meter.count=\"3\" meter.unit=\"4\" key.sig=\"2s\" clef.shape=\"F\" clef.line=\"4\"><staffDef n=\"1\"/></scoreDef>",
        );
    let report = parse_mei_with_report(&xml).expect("MEI report parses");
    assert_eq!(report.score.settings.key_signature.fifths, 2);
    assert_eq!(report.score.parts[0].staves[0].clef, Clef::Bass);
    assert!(report.diagnostics.is_empty());

    let serialized = serialize_mei(&report.score).expect("MEI serializes");
    let restored = parse_mei(&serialized).expect("serialized MEI parses");
    assert_eq!(restored.settings.key_signature.fifths, 2);
    assert_eq!(restored.parts[0].staves[0].clef, Clef::Bass);
}

#[test]
fn mei_export_diagnoses_unsupported_microtone_combination() {
    let mut score = Score::default();
    score.parts[0].staves[0].measures[0].voices[0].push(Note::new(
        Pitch::with_microtone(Step::C, 4, 1, 25),
        Duration::Quarter,
    ));
    let diagnostics = export_loss_diagnostics(&score);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mei.export-unsupported-field"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/pitch/microtone_cents"))
            && diagnostic
                .preserved_value
                .as_deref()
                .is_some_and(|value| value.contains("microtone_cents=25"))
    }));
}

/// However many losses a file holds, the report stays bounded: it names the first
/// `MAX_MEI_DIAGNOSTICS` and then says once that it stopped.
#[test]
fn loss_reports_stop_at_the_limit_and_say_so_once() {
    let copies = MAX_MEI_DIAGNOSTICS + 50;
    for (label, layer, measure) in [
        (
            "editorial attribute",
            r##"<note resp="#e" pname="c" oct="4" dur="4"/>"##,
            "",
        ),
        ("unsupported empty element", "", "<zone/>"),
        ("unsupported element", "", "<zone></zone>"),
        ("figure child", "", "<fb><f>6<rend>x</rend></f></fb>"),
        ("octave", "", "<octave/>"),
        ("pedal", "", r#"<pedal dir="down"/>"#),
        ("barre", "", r##"<barre startid="#nowhere"/>"##),
        ("chordref", "", r##"<harm chordref="#nowhere">C</harm>"##),
        ("harm without text", "", "<harm/>"),
    ] {
        let xml = FIXTURE
            .replace(
                "<rest dur=\"2\"/>",
                &format!("<rest dur=\"2\"/>{}", layer.repeat(copies)),
            )
            .replace("</staff>", &format!("</staff>{}", measure.repeat(copies)));
        let report = parse_mei_with_report(&xml).unwrap_or_else(|e| panic!("{label}: {e}"));
        let truncated: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|d| d.code == "mei.unsupported-elements.truncated")
            .collect();
        assert_eq!(
            truncated.len(),
            1,
            "{label}: {} diagnostics",
            report.diagnostics.len()
        );
        assert!(
            report.diagnostics.len() <= MAX_MEI_DIAGNOSTICS + 1,
            "{label}"
        );
    }
}

/// MEI allows `<octave/>` or `<octave> </octave>`; the loss reports for an element do not
/// depend on which form, or whether whitespace sits inside it.
#[test]
fn loss_reports_are_the_same_for_empty_and_whitespace_filled_elements() {
    let fragments = [
        ("<octave/>", "<octave> </octave>"),
        (
            r##"<barre startid="#nowhere"/>"##,
            r##"<barre startid="#nowhere"> </barre>"##,
        ),
        ("<fb><f/></fb>", "<fb><f> </f></fb>"),
        (r#"<pedal dir="down"/>"#, r#"<pedal dir="down"> </pedal>"#),
        ("<harm/>", "<harm> </harm>"),
        (
            r#"<chordDef tab.pos="0"/>"#,
            r#"<chordDef tab.pos="0"> </chordDef>"#,
        ),
    ];
    let reports = |measure: &str| {
        let xml = FIXTURE.replace("</staff>", &format!("</staff>{measure}"));
        parse_mei_with_report(&xml)
            .unwrap()
            .diagnostics
            .into_iter()
            .map(|d| (d.code, d.source_location))
            .collect::<Vec<_>>()
    };
    let plain = reports("");
    for (fragment, padded) in fragments {
        let empty = reports(fragment);
        assert!(empty.len() > plain.len(), "{fragment} is reported");
        assert_eq!(empty, reports(padded), "{fragment} vs {padded}");
    }
}

#[test]
fn mei_as_verovio_writes_it_keeps_percussion_and_text_metronomes() {
    let mei = r#"<?xml version="1.0"?><mei xmlns="http://www.music-encoding.org/ns/mei"><music><body><mdiv><score><scoreDef meter.count="4" meter.unit="4"><staffGrp><staffDef n="1" lines="5"><instrDef midi.instrnum="0"/><clef shape="perc"/></staffDef><staffDef n="2" lines="5"><instrDef midi.instrnum="0"/></staffDef></staffGrp></scoreDef><section><measure n="1"><staff n="1"><layer n="1"><tuplet><note dur="1" pnum="38" loc="5" head.shape="x"/></tuplet></layer></staff><staff n="2"><layer n="1"><rest dur="1"/></layer></staff><tempo staff="1" tstamp="1" mm="72" mm.unit="4"><rend>Andante </rend><rend glyph.auth="smufl">&#xECA5;</rend> = 72</tempo></measure></section></score></mdiv></body></music></mei>"#;
    let score = parse_mei(mei).unwrap();
    assert_eq!(score.parts.len(), 2);
    let measure = &score.parts[0].staves[0].measures[0];
    let note = &measure.voices[0][0];
    assert!(note.is_unpitched);
    assert_eq!(note.note_head, acorde_core::NoteHead::X);
    assert_eq!(note.pitches[0].octave, 5);
    assert_eq!(measure.tempo_text.as_deref(), Some("Andante"));
    assert_eq!(
        measure.metronome_mark.as_ref().map(|mark| mark.per_minute),
        Some(72)
    );
}

#[test]
fn unpitched_notes_and_notehead_shapes_survive_mei() {
    let xml = r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Drums</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>percussion</sign></clef></attributes><note><unpitched><display-step>G</display-step><display-octave>5</display-octave></unpitched><duration>1</duration><type>quarter</type><notehead>x</notehead></note><note><unpitched><display-step>C</display-step><display-octave>5</display-octave></unpitched><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = crate::parse_musicxml(xml).unwrap();
    let back = parse_mei(&serialize_mei(&score).unwrap()).unwrap();
    let notes = |score: &Score| {
        score.parts[0].staves[0].measures[0].voices[0]
            .iter()
            .map(|note| {
                (
                    note.is_unpitched,
                    note.note_head.clone(),
                    note.pitches.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(notes(&back), notes(&score));
}
