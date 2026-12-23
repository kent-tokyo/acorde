use acorde_core::model::arrange::{AccordionBassMode, PositionedAccordionChord};
use acorde_core::model::arrange_presets::AccordionPresetSelection;
use acorde_core::model::standard_bass_patterns::{
    ProfiledAccompanimentOptions, arrange_profiled_accompaniment,
};
use acorde_core::*;
use acorde_io::{parse_musicxml, serialize_musicxml};

/// The performer marks written by the accordion helpers survive MusicXML.
#[test]
fn fingering_notation_and_bellows_survive_musicxml() {
    let mut melody = Score::new("melody", 120, 4, 4, 0, 6);
    for measure in &mut melody.parts[0].staves[0].measures {
        measure.voices[0] = vec![Note::new(Pitch::new(Step::E, 5), Duration::Whole)];
    }
    let instrument = stradella_profile(120).unwrap();
    let options = ProfiledAccompanimentOptions {
        pattern: "alternating-bass".into(),
        selection: AccordionPresetSelection {
            chords: vec![PositionedAccordionChord {
                measure_index: 0,
                offset_beats: 0.0,
                chord: serde_json::from_str(r#"{"root":"C","kind":"minor"}"#).unwrap(),
            }],
            alternative_chords: None,
            inversion: None,
            bass_mode: AccordionBassMode::StandardBass,
        },
        profile: instrument.profile.clone(),
        allow_chord_omissions: true,
        allow_chord_additions: false,
        transition_policy: None,
    };
    let result = arrange_profiled_accompaniment(&melody, &options);
    let mut score = result.score.unwrap();
    let fingers = propose_stradella_fingering(
        &result.actions,
        &instrument,
        StradellaFingeringSystem::FourThree,
    )
    .unwrap();
    annotate_stradella_notation(&mut score, &result.actions, &instrument).unwrap();
    apply_stradella_fingering(&mut score, &result.actions, &fingers).unwrap();
    let proposal = propose_bellows_marks(&score, 0, &BellowsProposalOptions::default()).unwrap();
    apply_bellows_proposal(&mut score, 0, &proposal).unwrap();

    let back = parse_musicxml(&serialize_musicxml(&score).unwrap()).unwrap();
    let marks = |s: &Score| {
        let left = &s.parts[0].staves[1];
        let notes: Vec<_> = left
            .measures
            .iter()
            .flat_map(|m| &m.voices[0])
            .map(|n| (n.fingering, n.technique_text.clone()))
            .collect();
        let bellows: Vec<_> = s.parts[0].staves[0]
            .measures
            .iter()
            .map(|m| m.bellows_marks.clone())
            .collect();
        (notes, bellows)
    };
    assert_eq!(marks(&score), marks(&back));
    assert_eq!(marks(&back).0[1].1.as_deref(), Some("m"));
}
