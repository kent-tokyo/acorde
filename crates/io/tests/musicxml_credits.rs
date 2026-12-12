use acorde_io::{parse_musicxml, parse_musicxml_with_report, serialize_musicxml};

#[test]
fn work_metadata_and_printed_credit_remain_distinct_after_roundtrip() {
    let xml = r#"<score-partwise version="4.0"><work><work-number>Wq.117/11</work-number><work-title>Fantasia</work-title></work><movement-title>Movement</movement-title><identification><creator type="composer">Bach</creator></identification><credit page="1"><credit-type>title</credit-type><credit-words>Fantasia,
</credit-words><credit-words> Wq.117/11</credit-words></credit><credit page="1"><credit-type>subtitle</credit-type><credit-words>Allegro</credit-words></credit><credit page="2"><credit-type>title</credit-type><credit-words>Running header</credit-words></credit><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let report = parse_musicxml_with_report(xml).unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "musicxml.credit-formatting-not-preserved")
    );
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "musicxml.additional-title-credit-not-preserved")
    );
    let score = report.score;
    assert_eq!(score.metadata.title, "Fantasia");
    assert_eq!(score.metadata.work_number, "Wq.117/11");
    assert_eq!(score.metadata.movement_title, "Movement");
    assert_eq!(score.metadata.print_title, "Fantasia,\n Wq.117/11");
    assert_eq!(score.metadata.print_subtitle, "Allegro");
    let output = serialize_musicxml(&score).unwrap();
    let restored = parse_musicxml(&output).unwrap();
    assert_eq!(restored.metadata.title, score.metadata.title);
    assert_eq!(restored.metadata.work_number, score.metadata.work_number);
    assert_eq!(restored.metadata.print_title, score.metadata.print_title);
    assert_eq!(
        restored.metadata.print_subtitle,
        score.metadata.print_subtitle
    );
}

#[test]
fn standalone_subtitle_credit_overrides_movement_title_for_printing() {
    let xml = r#"<score-partwise><work><work-title>Work</work-title></work><movement-title>Movement</movement-title><credit><credit-type>subtitle</credit-type><credit-words>Printed subtitle</credit-words></credit><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><note><rest/><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    assert_eq!(score.metadata.display_title(), "Work");
    assert_eq!(score.metadata.display_subtitle(), "Printed subtitle");
    let restored = parse_musicxml(&serialize_musicxml(&score).unwrap()).unwrap();
    assert_eq!(restored.metadata.display_subtitle(), "Printed subtitle");
}

#[test]
fn untyped_centered_credits_print_as_title_and_subtitle() {
    let xml = r#"<score-partwise version="3.1"><work><work-number>Op. 9</work-number><work-title>Dances</work-title></work><movement-title>Dance No. 2</movement-title><identification><creator type="composer">Composer</creator><rights>Rights</rights></identification><credit page="1"><credit-words justify="center" valign="top" font-size="16">Dance in G, Op. 9, no. 2</credit-words></credit><credit page="1"><credit-words justify="center" valign="top" font-size="22">Dances, Op. 9</credit-words></credit><credit page="1"><credit-words justify="right" valign="bottom">Composer</credit-words></credit><credit page="1"><credit-words justify="center" valign="bottom" font-size="9">Rights</credit-words></credit><part-list><score-part id="P1"><part-name/></score-part></part-list><part id="P1"><measure number="1"><note><rest/><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    assert_eq!(score.metadata.display_title(), "Dances, Op. 9");
    assert_eq!(
        score.metadata.display_subtitle(),
        "Dance in G, Op. 9, no. 2"
    );
    assert_eq!(score.metadata.title, "Dances");
    // An empty part name prints nothing; it does not fall back to the part id.
    assert_eq!(score.parts[0].name, "");
}

#[test]
fn typed_title_credit_outranks_untyped_centered_credits() {
    let xml = r#"<score-partwise version="4.0"><credit page="1"><credit-words justify="center" font-size="30">Big banner</credit-words></credit><credit page="1"><credit-type>title</credit-type><credit-words justify="center" font-size="20">Real title</credit-words></credit><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><note><rest/><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    assert_eq!(score.metadata.display_title(), "Real title");
    assert_eq!(score.metadata.print_subtitle, "");
    assert_eq!(score.parts[0].name, "Piano");
}

#[test]
fn untyped_credit_above_the_title_prints_as_a_dedication() {
    let xml = r#"<score-partwise version="4.0"><identification><creator type="composer">Composer</creator></identification><credit page="1"><credit-words default-y="1978" justify="center" valign="top" font-style="italic" font-size="9">To a friend</credit-words></credit><credit page="1"><credit-words default-y="1898" justify="center" valign="top" font-size="14">Three Songs</credit-words></credit><credit page="1"><credit-words default-y="1849" justify="center" valign="top" font-size="24">3. Rondel</credit-words></credit><credit page="1"><credit-words default-y="1700" justify="center" valign="top" font-size="12">for voice and piano</credit-words></credit><part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list><part id="P1"><measure number="1"><note><rest/><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    assert_eq!(score.metadata.display_title(), "3. Rondel");
    assert_eq!(
        score.metadata.display_subtitle(),
        "Three Songs\nfor voice and piano"
    );
    assert_eq!(score.metadata.print_dedication, "To a friend");
    let restored = parse_musicxml(&serialize_musicxml(&score).unwrap()).unwrap();
    assert_eq!(restored.metadata.print_dedication, "To a friend");
}

#[test]
fn composer_and_lyricist_credits_name_people_without_creators() {
    let xml = r#"<score-partwise version="3.1"><identification><creator type="lyricist">Poet</creator></identification><credit page="1"><credit-type>lyricist</credit-type><credit-words justify="left" valign="bottom">Editions</credit-words></credit><credit page="1"><credit-type>composer</credit-type><credit-words justify="right" valign="bottom">Song - Composer</credit-words></credit><credit page="1"><credit-type>title</credit-type><credit-words justify="center" valign="top">Song</credit-words></credit><part-list><score-part id="P1"><part-name>Alto</part-name></score-part></part-list><part id="P1"><measure number="1"><note><rest/><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = parse_musicxml(xml).unwrap();
    assert_eq!(score.metadata.composer, "Song - Composer");
    // An identification creator still wins over the credit.
    assert_eq!(score.metadata.lyricist, "Poet");
    let restored = parse_musicxml(&serialize_musicxml(&score).unwrap()).unwrap();
    assert_eq!(restored.metadata.composer, "Song - Composer");
}

#[test]
fn creators_and_titles_keep_the_spaces_around_an_ampersand() {
    // PDMX "Speechless" (v108 print holdout): the lyricist "Benj Pasek &amp; Justin
    // Paul" printed as "Benj Pasek&Justin Paul", because the text on either side of
    // the reference arrived trimmed.
    let xml = r#"<score-partwise version="3.1"><work><work-title>Salt &amp; Pepper</work-title></work><movement-title>One &amp; Two</movement-title><identification><creator type="composer">Rodgers &amp; Hart</creator><creator type="lyricist">Benj Pasek &amp; Justin Paul</creator><rights>Smith &amp; Sons</rights></identification><part-list><score-part id="P1"><part-name>Alto</part-name></score-part></part-list><part id="P1"><measure number="1"><note><rest/><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
    let score = acorde_io::parse_musicxml(xml).unwrap();
    assert_eq!(score.metadata.lyricist, "Benj Pasek & Justin Paul");
    assert_eq!(score.metadata.composer, "Rodgers & Hart");
    assert_eq!(score.metadata.copyright, "Smith & Sons");
    assert_eq!(score.metadata.title, "Salt & Pepper");
    assert_eq!(score.metadata.movement_title, "One & Two");
}
