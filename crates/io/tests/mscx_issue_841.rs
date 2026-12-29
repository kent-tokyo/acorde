//! MuseScore import: the layout MuseScore shows by default (#841).

use acorde_core::{Barline, PartGroupSymbol};
use acorde_io::{parse_mscx, serialize_mscx};

fn mscx(style: &str, part: &str, bars: &str, locks: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><museScore version="4.60"><Score>{style}{locks}
<Part><Staff id="1"/>{part}<trackName>Piano</trackName></Part>
<Staff id="1">{bars}</Staff></Score></museScore>"#
    )
}

fn bar(id: &str, extra: &str) -> String {
    format!(
        "<Measure><eid>{id}</eid><voice><Rest><eid>r{id}</eid><durationType>measure</durationType><duration>4/4</duration></Rest>{extra}</voice></Measure>"
    )
}

#[test]
fn locked_systems_break_the_line() {
    let bars: String = ["a", "b", "c", "d"].iter().map(|id| bar(id, "")).collect();
    let locks = "<SystemLocks><systemLock><startMeasure>b</startMeasure><endMeasure>c</endMeasure></systemLock></SystemLocks>";
    let score = parse_mscx(&mscx("", "", &bars, locks)).unwrap();
    let breaks: Vec<bool> = score.parts[0].staves[0]
        .measures
        .iter()
        .map(|measure| measure.system_break)
        .collect();
    assert_eq!(breaks, [true, false, true, false]);
}

#[test]
fn a_lone_instrument_name_is_hidden_unless_the_style_shows_it() {
    let bars = bar("a", "");
    let hidden = parse_mscx(&mscx("", "", &bars, "")).unwrap();
    assert!(hidden.parts[0].name_hidden);
    let shown =
        "<Style><hideInstrumentNameIfOneInstrument>0</hideInstrumentNameIfOneInstrument></Style>";
    let score = parse_mscx(&mscx(shown, "", &bars, "")).unwrap();
    assert!(!score.parts[0].name_hidden);
    let again = parse_mscx(&serialize_mscx(&score).unwrap()).unwrap();
    assert!(!again.parts[0].name_hidden);
}

#[test]
fn bracket_types_follow_musescore() {
    for (kind, symbol) in [
        (0, PartGroupSymbol::Bracket),
        (1, PartGroupSymbol::Brace),
        (2, PartGroupSymbol::Square),
    ] {
        let part = format!(r#"<Staff id="2"/><bracket type="{kind}" span="2"/>"#);
        let xml = mscx("", &part, &bar("a", ""), "").replace(
            "</Score>",
            &format!(r#"<Staff id="2">{}</Staff></Score>"#, bar("z", "")),
        );
        let score = parse_mscx(&xml).unwrap();
        assert_eq!(score.parts[0].staff_groups[0].symbol, symbol);
    }
}

#[test]
fn the_last_bar_ends_with_a_final_barline_unless_written() {
    let last = |xml: &str| {
        parse_mscx(xml).unwrap().parts[0].staves[0]
            .measures
            .last()
            .unwrap()
            .barline_right
            .clone()
    };
    let plain = mscx("", "", &(bar("a", "") + &bar("b", "")), "");
    assert_eq!(last(&plain), Barline::Final);
    let normal = bar("a", "<BarLine><subtype>normal</subtype></BarLine>");
    let score = parse_mscx(&mscx("", "", &normal, "")).unwrap();
    assert_eq!(last(&serialize_mscx(&score).unwrap()), Barline::Normal);
}
