//! MNX reading and writing across the constructs the format defines.
#![cfg(feature = "mnx")]
#![recursion_limit = "512"]

use acorde_core::{
    Articulation, Barline, BeamState, Clef, Dynamic, HairpinKind, OttavaKind, TimeSymbol,
    TupletBoundary,
};
use acorde_io::{parse_mnx, parse_mnx_with_report, serialize_mnx, serialize_mnx_with_report};
use serde_json::{Value, json};

fn codes(input: &Value) -> Vec<String> {
    parse_mnx_with_report(&input.to_string())
        .expect("parses")
        .diagnostics
        .into_iter()
        .map(|d| d.code)
        .collect()
}

fn q(step: &str, id: &str) -> Value {
    json!({"id": id, "duration": {"base": "quarter"},
           "notes": [{"id": format!("n-{id}"), "pitch": {"step": step, "octave": 4}}]})
}

fn rich() -> Value {
    json!({
      "mnx": {"version": 1},
      "global": {"measures": [
        {"id": "m1", "time": {"count": 4, "unit": 4, "display": "common"}, "key": {"fifths": 2},
         "repeatStart": {}, "tempos": [{"bpm": 60, "value": {"base": "half"}}],
         "segno": {"location": {"fraction": [0, 1]}},
         "ending": {"duration": 2, "numbers": [1, 2], "open": true}},
        {"id": "m2", "time": {"count": 2, "unit": 2, "display": "cut"},
         "barline": {"type": "double"}, "repeatEnd": {}},
        {"id": "m3", "barline": {"type": "final"}, "jump": {"type": "dsAlCoda"}},
        {"id": "m4", "barline": {"type": "dashed"}, "jump": {"type": "dc"}},
        {"id": "m5", "barline": {"type": "dotted"}, "jump": {"type": "dcAlFine"}},
        {"id": "m6", "barline": {"type": "noBarline"}, "jump": {"type": "dcAlCoda"}},
        {"id": "m7", "jump": {"type": "dsAlFine"}, "coda": {}},
        {"id": "m8", "jump": {"type": "toCoda"}, "fine": {}},
        {"id": "m9", "jump": {"type": "segno"}}
      ]},
      "parts": [{
        "name": "Piano", "shortName": "Pno.", "staves": 2,
        "measures": [
          {"clefs": [
             {"staff": 1, "clef": {"sign": "G", "staffPosition": -2}},
             {"staff": 2, "clef": {"sign": "F", "staffPosition": 2}},
             {"staff": 1, "clef": {"sign": "C", "staffPosition": 0},
              "position": {"fraction": [1, 2]}}
           ],
           "dynamics": [
             {"staff": 1, "type": "immediate", "value": "mf", "position": {"fraction": [0, 1]}},
             {"staff": 1, "type": "gradual", "wedgeType": "increasing",
              "position": {"fraction": [0, 1]},
              "end": {"measure": "m2", "position": {"fraction": [1, 2]}}},
             {"staff": 2, "type": "gradual", "wedgeType": "decreasing",
              "position": {"fraction": [0, 1]},
              "end": {"position": {"fraction": [1, 1]}}}
           ],
           "ottavas": [
             {"staff": 1, "value": 1, "position": {"fraction": [1, 4]},
              "end": {"measure": "m2", "position": {"fraction": [1, 4]}}}
           ],
           "beams": [{"events": ["b1", "b2", "b3"]}],
           "sequences": [
             {"staff": 1, "voice": "up", "content": [
               {"type": "grace", "slash": false, "content": [q("B", "g1")]},
               {"id": "b1", "duration": {"base": "eighth"}, "fermata": {},
                "stemDirection": "up",
                "markings": {"accent": {}, "staccato": {}, "staccatissimo": {}, "tenuto": {},
                             "strongAccent": {}, "breath": {}, "caesura": {},
                             "tremolo": {"marks": 2}, "bowDirection": {"direction": "up"}},
                "lyrics": {"lines": {"1": {"text": "la", "type": "start", "extender": {}},
                                     "2": {"text": "lo", "type": "middle"}}},
                "notes": [{"pitch": {"step": "C", "octave": 4}},
                          {"pitch": {"step": "E", "octave": 4}}]},
               {"id": "b2", "duration": {"base": "eighth"}, "stemDirection": "down",
                "markings": {"bowDirection": {"direction": "down"}},
                "lyrics": {"lines": {"1": {"text": "di", "type": "end"}}},
                "notes": [{"pitch": {"step": "F", "octave": 4}}]},
               {"id": "b3", "duration": {"base": "eighth"},
                "notes": [{"pitch": {"step": "G", "octave": 4, "alter": 1}}]},
               {"duration": {"base": "eighth"},
                "lyrics": {"lines": {"1": {"text": "do", "type": "whole"}}},
                "notes": [{"pitch": {"step": "A", "octave": 4}}]},
               {"type": "tremolo", "marks": 3, "content": [q("C", "t1"), q("D", "t2")]}
             ]},
             {"staff": 1, "voice": "down", "content": [
               {"type": "space", "duration": [3, 8]},
               {"duration": {"base": "quarter", "dots": 1}, "rest": {}},
               {"duration": {"base": "quarter"}, "rest": {}}
             ]},
             {"staff": 2, "fullMeasure": {"fermata": {}}, "content": []}
           ]},
          {"sequences": [
             {"staff": 1, "voice": "up", "content": [q("C", "a"), q("D", "b"), q("E", "c"), q("F", "d")]},
             {"staff": 2, "content": [
               {"duration": {"base": "half"}, "kitNotes": [{"kitComponent": "snare"}]},
               {"duration": {"base": "half"}, "rest": {}}]}
          ],
           "ottavas": [{"staff": 1, "value": -1, "position": {"fraction": [0, 1]},
                        "end": {"position": {"fraction": [1, 2]}}},
                       {"staff": 1, "value": 2, "position": {"fraction": [1, 4]},
                        "end": {"position": {"fraction": [3, 4]}}},
                       {"staff": 2, "value": -2, "position": {"fraction": [0, 1]},
                        "end": {"position": {"fraction": [1, 2]}}}]}
        ]
      }]
    })
}

#[test]
fn reads_every_construct_of_a_full_score() {
    let score = parse_mnx(&rich().to_string()).expect("parses");
    let part = &score.parts[0];
    assert_eq!(part.name, "Piano");
    assert_eq!(part.staves.len(), 2);
    assert_eq!(part.staves[0].clef, Clef::Treble);
    assert_eq!(part.staves[1].clef, Clef::Bass);

    let first = &part.staves[0].measures[0];
    assert_eq!(first.time_symbol, Some(TimeSymbol::Common));
    assert_eq!(first.barline_left, Barline::RepeatStart);
    assert_eq!(first.tempo, Some(120), "half = 60 is quarter = 120");
    assert_eq!(first.navigation.as_deref(), Some("Segno"));
    assert_eq!(first.mid_clefs.len(), 1);
    let volta = first.volta.as_ref().expect("volta");
    assert_eq!(
        (volta.kind.as_str(), volta.numbers.clone()),
        ("begin", vec![1, 2])
    );
    assert!(first.volta_discontinue);
    assert_eq!(
        part.staves[0].measures[1]
            .volta
            .as_ref()
            .map(|v| v.kind.as_str()),
        Some("end")
    );

    let measures = &part.staves[0].measures;
    let barlines: Vec<_> = measures.iter().map(|m| m.barline_right.clone()).collect();
    assert_eq!(barlines[1], Barline::RepeatEnd);
    assert_eq!(barlines[2], Barline::Final);
    assert_eq!(barlines[3], Barline::Dashed);
    assert_eq!(barlines[4], Barline::Dotted);
    assert_eq!(barlines[5], Barline::Invisible);
    let navigation: Vec<_> = measures.iter().map(|m| m.navigation.clone()).collect();
    for (index, name) in [
        (2, "DalSegnoAlCoda"),
        (3, "DaCapo"),
        (4, "DaCapoAlFine"),
        (5, "DaCapoAlCoda"),
        (6, "DalSegnoAlFine"),
        (7, "ToCoda"),
        (8, "Segno"),
    ] {
        assert_eq!(navigation[index].as_deref(), Some(name), "bar {index}");
    }

    let voice = &first.voices[0];
    assert!(voice[0].is_grace && !voice[0].grace_slash);
    let loud = &voice[1];
    assert_eq!(loud.stem_up, Some(true));
    assert_eq!(loud.pitches.len(), 2);
    for wanted in [
        Articulation::Fermata,
        Articulation::Accent,
        Articulation::Staccato,
        Articulation::Staccatissimo,
        Articulation::Tenuto,
        Articulation::Marcato,
        Articulation::BreathMark,
        Articulation::Caesura,
        Articulation::Tremolo(2),
        Articulation::UpBow,
    ] {
        assert!(loud.articulations.contains(&wanted), "{wanted:?}");
    }
    assert_eq!(loud.lyric.as_ref().map(|l| l.text.as_str()), Some("la"));
    assert!(loud.lyric.as_ref().is_some_and(|l| l.extend));
    assert_eq!(loud.additional_lyrics.len(), 1);
    assert_eq!(voice[2].stem_up, Some(false));
    assert_eq!(voice[1].beam, BeamState::Begin);
    assert_eq!(voice[2].beam, BeamState::Continue);
    assert_eq!(voice[3].beam, BeamState::End);
    assert_eq!(loud.dynamic, Some(Dynamic::Mf));
    assert!(
        voice
            .iter()
            .any(|n| n.hairpin_start == Some(HairpinKind::Crescendo))
    );
    assert!(
        voice
            .iter()
            .any(|n| n.ottava_start == Some(OttavaKind::Va8))
    );
    let tremolo: Vec<_> = voice
        .iter()
        .filter_map(|n| n.tremolo_pair.as_deref())
        .collect();
    assert_eq!(tremolo, ["start", "stop"]);
    // A space is written as hidden rests.
    assert!(first.voices[1].iter().any(|n| n.hidden));
    let lower = &part.staves[1].measures;
    assert!(lower[0].voices[0][0].is_rest);
    assert!(lower[1].voices[0][0].is_unpitched);
    assert_eq!(
        lower[1].voices[0][0].instrument_id.as_deref(),
        Some("snare")
    );
    assert_eq!(lower[1].voices[0][0].ottava_start, Some(OttavaKind::Mb15));
    assert_eq!(score.settings.tempo_bpm, 120);
}

#[test]
fn writes_and_reads_back_a_full_score_without_drift() {
    let score = parse_mnx(&rich().to_string()).expect("parses");
    let written = serialize_mnx(&score).expect("writes");
    let back = parse_mnx(&written).expect("reads back");
    let again = serialize_mnx(&back).expect("writes again");
    assert_eq!(again, written);

    let value: Value = serde_json::from_str(&written).expect("json");
    assert_eq!(value["mnx"]["support"]["useBeams"], true);
    assert_eq!(value["global"]["lyrics"]["lineOrder"], json!(["1", "2"]));
    assert_eq!(value["parts"][0]["staves"], 2);
    assert_eq!(value["global"]["measures"][0]["repeatStart"], json!({}));
    assert_eq!(value["global"]["measures"][1]["repeatEnd"], json!({}));
    assert_eq!(
        value["global"]["measures"][0]["ending"]["numbers"],
        json!([1, 2])
    );
}

#[test]
fn reports_what_is_lost_on_import() {
    let input = json!({
      "mnx": {"version": 9},
      "layouts": [], "scores": [], "performers": [],
      "global": {"measures": [
        {"time": {"count": 4, "unit": 3}, "repeatEnd": {"times": 3}, "fermata": {},
         "jump": {"type": "nowhere"}},
      ]},
      "parts": [{"kit": {}, "measures": [{
        "clefs": [{"clef": {"sign": "Q", "staffPosition": 0}}],
        "dynamics": [{"type": "immediate", "value": "sfz"}],
        "ottavas": [{"value": 3}],
        "sequences": [
          {"content": [
            {"duration": {"base": "nonsense"}},
            {"duration": {"base": "quarter"}, "notes": [{"pitch": {"step": "H", "octave": 4}}]},
            {"type": "beep"},
            {"type": "tuplet", "content": [q("C", "x")]},
            {"duration": {"base": "quarter"}, "slurs": [{"target": "ghost"}],
             "notes": [{"pitch": {"step": "C", "octave": 4}}]}
          ]},
          {"voice": "a", "content": [q("C", "v1")]},
          {"voice": "b", "content": [q("C", "v2")]},
          {"voice": "c", "content": [q("C", "v3")]},
          {"voice": "d", "content": [q("C", "v4")]},
          {"voice": "e", "content": [q("C", "v5")]}
        ]
      }]}]
    });
    let got = codes(&input);
    for wanted in [
        "mnx.unknown-version",
        "mnx.unsupported-layout",
        "mnx.unsupported-kit",
        "mnx.unsupported-time",
        "mnx.unsupported-repeat-times",
        "mnx.unsupported-barline-mark",
        "mnx.unsupported-clef",
        "mnx.unsupported-duration",
        "mnx.invalid-pitch",
        "mnx.unsupported-content",
        "mnx.unsupported-tuplet",
        "mnx.unresolved-slur",
        "mnx.too-many-voices",
        "mnx.unsupported-dynamic",
        "mnx.unsupported-ottava",
    ] {
        assert!(got.iter().any(|c| c == wanted), "{wanted} in {got:?}");
    }
}

#[test]
fn refuses_oversized_and_empty_documents() {
    let too_many: Vec<Value> = (0..257).map(|_| json!({"measures": [{}]})).collect();
    let input = json!({"mnx": {"version": 1}, "parts": too_many});
    assert!(parse_mnx(&input.to_string()).is_err());
    assert!(parse_mnx(r#"{"mnx": {"version": 1}, "parts": [{}]}"#).is_err());

    let mut nested = q("C", "deep");
    for _ in 0..12 {
        nested = json!({"type": "tuplet",
          "inner": {"multiple": 3, "duration": {"base": "eighth"}},
          "outer": {"multiple": 2, "duration": {"base": "eighth"}},
          "content": [nested]});
    }
    let input = json!({"mnx": {"version": 1},
        "parts": [{"measures": [{"sequences": [{"content": [nested]}]}]}]});
    assert!(parse_mnx(&input.to_string()).is_err());
}

#[test]
fn a_single_note_tuplet_and_a_bom_are_accepted() {
    let input = json!({"mnx": {"version": 1}, "parts": [{"measures": [{"sequences": [{"content": [
      {"type": "tuplet", "inner": {"multiple": 1, "duration": {"base": "eighth"}},
       "outer": {"multiple": 1, "duration": {"base": "eighth"}}, "content": [q("C", "s")]}
    ]}]}]}]});
    let score = parse_mnx(&format!("\u{feff}{input}")).expect("parses");
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.tuplet_boundary, Some(TupletBoundary::StartStop));
}

#[test]
fn reports_what_is_lost_on_export() {
    let mut score = parse_mnx(&rich().to_string()).expect("parses");
    score.metadata.title = "Title".into();
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.rehearsal = Some("A".into());
    measure.expression_text = Some("dolce".into());
    measure.navigation = Some("Unknown".into());
    let note = &mut measure.voices[0][1];
    note.chord_symbol = None;
    note.technique_text = Some("pizz.".into());
    note.articulations.push(Articulation::Trill);
    note.pitches[0].microtone_cents = 50;
    note.dynamic = Some(Dynamic::Sfz);
    note.slur_start = true;
    measure.voices[0][2].is_cue = true;
    let report = serialize_mnx_with_report(&score).expect("writes");
    let got: Vec<_> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
    for wanted in [
        "mnx.export-unsupported-metadata",
        "mnx.export-unsupported-text",
        "mnx.export-unsupported-direction",
        "mnx.export-unsupported-navigation",
        "mnx.export-unsupported-articulation",
        "mnx.export-microtone",
        "mnx.export-unsupported-dynamic",
        "mnx.export-unsupported-slur",
        "mnx.export-unsupported-cue",
    ] {
        assert!(got.contains(&wanted), "{wanted} in {got:?}");
    }
}
