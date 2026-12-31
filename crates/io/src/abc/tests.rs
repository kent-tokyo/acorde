use super::*;
use acorde_core::{BeamState, Duration, Step};

const SIMPLE: &str = "\
X:1
T:Simple Test
C:Composer
M:4/4
L:1/4
Q:120
K:C
C D E F | G A B c |";

/// Runs `parse_abc` on a helper thread so a regression to an endless loop fails
/// the test instead of hanging the run.
fn parse_abc_with_timeout(input: &'static str) -> Result<Score, Error> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(parse_abc(input));
    });
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .expect("parse_abc did not return within 5 seconds")
}

#[test]
fn zero_meter_denominator_in_header_is_rejected() {
    let result = parse_abc_with_timeout("X:1\nM:4/0\nL:1/4\nK:C\nC D E F |]\n");
    assert!(matches!(result, Err(Error::Abc(_))), "{result:?}");
}

#[test]
fn zero_meter_denominator_inline_is_rejected() {
    let result = parse_abc_with_timeout("X:1\nM:4/4\nL:1/4\nK:C\nC D E F | [M:3/0] C D E |]\n");
    assert!(matches!(result, Err(Error::Abc(_))), "{result:?}");
}

#[test]
fn zero_meter_numerator_is_rejected() {
    let result = parse_abc_with_timeout("X:1\nM:0/4\nL:1/4\nK:C\nC D E F |]\n");
    assert!(matches!(result, Err(Error::Abc(_))), "{result:?}");
}

#[test]
fn zero_unit_length_denominator_is_rejected() {
    for input in [
        "X:1\nM:4/4\nL:1/0\nK:C\nC D E F |]\n",
        "X:1\nM:4/4\nL:1/4\nK:C\nC D [L:1/0] E F |]\n",
    ] {
        let result = parse_abc_with_timeout(input);
        assert!(
            matches!(result, Err(Error::Abc(_))),
            "{input:?}: {result:?}"
        );
    }
}

#[test]
fn unparsable_meter_and_unit_length_keep_fallbacks() {
    let score = parse_abc_with_timeout("X:1\nM:x/y\nL:1/z\nK:C\nC D E F |]\n").unwrap();
    assert_eq!(score.settings.time_signature.numerator, 4);
    assert_eq!(score.settings.time_signature.denominator, 4);
}

#[test]
fn empty_returns_err() {
    assert!(matches!(parse_abc(""), Err(Error::Empty)));
    assert!(matches!(parse_abc("   "), Err(Error::Empty)));
}

#[test]
fn loss_report_locates_unsupported_headers_and_decorations() {
    let abc = "X:1\nT:Report\nZ:metadata\nM:4/4\nK:C\n!trill!C +pizz+ D|\n";
    let diagnostics = loss_diagnostics(abc);
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(diagnostics[0].code, "abc.unsupported-header");
    assert_eq!(
        diagnostics[0].source_location.as_deref(),
        Some("/line/3/header/Z")
    );
    assert_eq!(diagnostics[1].code, "abc.unsupported-decoration");
    assert_eq!(
        diagnostics[1].source_location.as_deref(),
        Some("/line/6/decoration/10")
    );
    assert_eq!(diagnostics[1].preserved_value.as_deref(), Some("pizz"));
}

#[test]
fn loss_report_accepts_supported_voice_and_lyric_headers() {
    let abc = "X:1\nT:Report\nM:2/4\nK:C\nV:1\nC D|\nw: do re\n";
    assert!(loss_diagnostics(abc).is_empty());
}

#[test]
fn broken_rhythm_markers_dot_and_halve_their_pair() {
    let abc = "X:1\nT:Report\nM:2/4\nL:1/8\nK:C\nC>D E<F|\n";
    assert!(loss_diagnostics(abc).is_empty());
    let score = parse_abc(abc).expect("parses");
    let notes: Vec<_> = score.parts[0].staves[0].measures[0].voices[0]
        .iter()
        .map(|n| (n.duration.clone(), n.dot_count))
        .collect();
    assert_eq!(
        notes,
        vec![
            (Duration::Eighth, 1),
            (Duration::Sixteenth, 0),
            (Duration::Sixteenth, 0),
            (Duration::Eighth, 1),
        ]
    );
}

#[test]
fn whitespace_controls_explicit_abc_beam_groups() {
    let abc = "X:1\nT:Beam test\nM:2/2\nL:1/8\nK:G\n|:G2BG DGBG:|\n";
    let score = parse_abc(abc).expect("parses beam fixture");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];

    assert_eq!(
        notes
            .iter()
            .filter(|note| !note.is_rest)
            .map(|note| (&note.duration, note.beam))
            .collect::<Vec<_>>(),
        vec![
            (&Duration::Quarter, BeamState::None),
            (&Duration::Eighth, BeamState::Begin),
            (&Duration::Eighth, BeamState::End),
            (&Duration::Eighth, BeamState::Begin),
            (&Duration::Eighth, BeamState::Continue),
            (&Duration::Eighth, BeamState::Continue),
            (&Duration::Eighth, BeamState::End),
        ]
    );
}

#[test]
fn isolated_abc_eighths_remain_explicitly_unbeamed_for_display_policy() {
    let score = parse_abc("X:1\nT:Spaces\nM:2/4\nL:1/8\nK:C\nC D E F|\n").unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes.len(), 4);
    assert!(
        notes
            .iter()
            .all(|note| note.beam == BeamState::None && note.explicit_unbeamed)
    );
}

#[test]
fn whitespace_rests_and_long_notes_end_abc_beam_runs() {
    let abc = "X:1\nT:Beam boundaries\nM:3/2\nL:1/8\nK:C\nCDEzFG A2BC|\n";
    let score = parse_abc(abc).expect("parses beam boundaries");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];

    assert_eq!(notes.len(), 9, "short written bar has no padding rest");
    assert_eq!(
        notes.iter().map(|note| note.beam).collect::<Vec<_>>(),
        vec![
            BeamState::Begin,
            BeamState::Continue,
            BeamState::End,
            BeamState::None,
            BeamState::Begin,
            BeamState::End,
            BeamState::None,
            BeamState::Begin,
            BeamState::End,
        ]
    );
}

#[test]
fn loss_report_locates_multi_number_volta_endings() {
    let diagnostics = loss_diagnostics("X:1\nT:Report\nM:2/4\nK:C\n[1,2 C D|\n");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "abc.unsupported-volta");
    assert_eq!(
        diagnostics[0].source_location.as_deref(),
        Some("/line/5/volta/1")
    );
    assert_eq!(diagnostics[0].preserved_value.as_deref(), Some("[1,2"));
}

#[test]
fn export_loss_report_marks_non_abc_subset_fields() {
    let mut score = Score::new("export", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::with_microtone(Step::C, 4, 0, 25), Duration::Quarter);
    note.is_rest = false;
    score.parts[0].staves[0].measures[0].voices[0].push(note);
    score.parts[0].staves[0].measures[0].voices[1].push(Note::rest(Duration::Quarter));
    let diagnostics = export_loss_diagnostics(&score);
    // The second voice is written as an overlay; only the microtone is lost.
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/pitch/1"))
    }));
}

#[test]
fn export_loss_report_locates_non_abc_barline_kinds() {
    let mut score = Score::new("barline export", 120, 4, 4, 0, 1);
    let measure = &mut score.parts[0].staves[0].measures[0];
    measure.barline_left = Barline::Dotted;
    measure.barline_right = Barline::Dashed;
    let diagnostics = export_loss_diagnostics(&score);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref()
            == Some("/score/part/1/staff/1/measure/1/barline-left")
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref()
            == Some("/score/part/1/staff/1/measure/1/barline-right")
    }));
}

#[test]
fn export_loss_report_locates_unsupported_note_annotations() {
    let mut score = Score::new("note annotations", 120, 4, 4, 0, 1);
    let note = &mut score.parts[0].staves[0].measures[0].voices[0][0];
    note.dynamic = Some(acorde_core::Dynamic::Mf);
    note.lyric = Some(acorde_core::Lyric {
        placement_above: None,
        text: "la".to_string(),
        syllabic: "single".to_string(),
        extend: false,
    });
    note.articulations.extend([
        acorde_core::Articulation::Staccato,
        acorde_core::Articulation::Tremolo(3),
    ]);
    note.note_head = acorde_core::NoteHead::Cross;
    note.is_unpitched = true;
    note.is_grace = true;
    note.is_cue = true;
    note.offset_x = Some(12.5);

    let diagnostics = export_loss_diagnostics(&score);
    for field in [
        "articulations",
        "note_head",
        "is_unpitched",
        "is_cue",
        "placement",
    ] {
        let suffix = format!("/voice/1/note/1/{field}");
        assert!(
            diagnostics.iter().any(|diagnostic| diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with(&suffix))),
            "missing ABC diagnostic for {field}"
        );
    }
    assert!(!diagnostics.iter().any(|diagnostic| {
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/is_grace"))
    }));
    assert_eq!(
        diagnostics
            .iter()
            .filter(|diagnostic| diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/articulations")))
            .count(),
        1
    );
}

#[test]
fn export_loss_report_locates_non_abc_volta_kinds() {
    let mut score = Score::new("volta export", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].volta = Some(acorde_core::VoltaBracket {
        number: 1,
        kind: "mid".to_string(),
        numbers: Vec::new(),
    });

    let diagnostics = export_loss_diagnostics(&score);
    let diagnostic = diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic.source_location.as_deref() == Some("/score/part/1/staff/1/measure/1/volta")
        })
        .expect("volta loss diagnostic");
    assert_eq!(diagnostic.preserved_value.as_deref(), Some("1:mid"));
}

#[test]
fn export_loss_report_marks_unsupported_tablature_fields() {
    let mut score = Score::new("tab export", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].tablature = Some(acorde_core::TablatureConfig {
        lines: 6,
        tuning_midi: vec![64, 59, 55, 50, 45, 40],
        capo: 0,
    });
    let mut note = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
    note.tab_position = Some(acorde_core::TabPosition { string: 1, fret: 0 });
    note.guitar_technique = Some(acorde_core::GuitarTechnique::Slide);
    score.parts[0].staves[0].measures[0].voices[0].push(note);

    let diagnostics = export_loss_diagnostics(&score);
    assert_eq!(diagnostics.len(), 3);
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.source_location.as_deref()
                == Some("/score/part/1/staff/1/tablature"))
    );
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.source_location.as_deref()
                == Some("/score/part/1/staff/1/measure/1/voice/1/note/2/tablature"))
    );
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.source_location.as_deref()
                == Some("/score/part/1/staff/1/measure/1/voice/1/note/2/technique"))
    );
}

#[test]
fn export_loss_report_marks_unrepresentable_part_midi_metadata() {
    let mut score = Score::new("MIDI metadata", 120, 4, 4, 0, 1);
    score.parts[0].midi_channel = 2;
    score.parts[0].midi_program = 40;
    score.parts[0].midi_pitch_bends = vec![acorde_core::MidiPitchBend {
        tick: 0,
        channel: 2,
        value: 128,
    }];

    let diagnostics = export_loss_diagnostics(&score);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref() == Some("/score/part/1/midi_channel")
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref() == Some("/score/part/1/midi_program")
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.source_location.as_deref() == Some("/score/part/1/midi_pitch_bends")
    }));
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code == "abc.export-unsupported-field")
    );
}

#[test]
fn no_body_returns_err() {
    // Header only, no K: line to open body
    assert!(parse_abc("X:1\nT:Test\n").is_err());
}

#[test]
fn simple_tune_title_and_composer() {
    let score = parse_abc(SIMPLE).unwrap();
    assert_eq!(score.metadata.title, "Simple Test");
    assert_eq!(score.metadata.composer, "Composer");
    assert_eq!(score.settings.tempo_bpm, 120);
}

#[test]
fn simple_tune_measure_count() {
    let score = parse_abc(SIMPLE).unwrap();
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(measures.len(), 2);
}

#[test]
fn internal_short_bars_keep_section_pickup_timing() {
    let text = "X:1\nT:Internal pickup\nM:2/2\nL:1/8\nK:C\nC2 | C8 | C6 || C2 | C8 |]";
    let score = parse_abc(text).expect("internal pickup parses");
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(measures.len(), 5);
    assert_eq!(
        measures
            .iter()
            .map(|measure| measure.actual_length.and_then(|length| length.beats()))
            .collect::<Vec<_>>(),
        [Some(1.0), None, Some(3.0), Some(1.0), None]
    );
    let events = acorde_core::to_playback_events(&score, &acorde_core::PlaybackOptions::default());
    assert_eq!(
        events
            .iter()
            .map(|event| event.time_beats)
            .collect::<Vec<_>>(),
        [0.0, 1.0, 5.0, 8.0, 9.0]
    );
}

#[test]
fn abc_barline_forms_round_trip_to_measure_boundaries() {
    let text = "X:1\nT:Repeats\nM:4/4\nL:1/4\nK:C\nC|:D:|E||F::G|";
    let score = parse_abc(text).expect("ABC barlines parse");
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(measures.len(), 5);
    assert_eq!(measures[0].barline_right, Barline::RepeatStart);
    assert_eq!(measures[1].barline_left, Barline::RepeatStart);
    assert_eq!(measures[1].barline_right, Barline::RepeatEnd);
    assert_eq!(measures[2].barline_right, Barline::Double);
    assert_eq!(measures[3].barline_right, Barline::RepeatBoth);

    let serialized = serialize_abc(&score).expect("ABC barlines serialize");
    assert!(serialized.contains("|:"));
    assert!(serialized.contains(":|"));
    assert!(serialized.contains("||"));
    assert!(serialized.contains("::"));
}

#[test]
fn abc_single_bar_voltas_round_trip_to_measure_metadata() {
    let text = "X:1\nT:Volta\nM:2/4\nL:1/4\nK:C\nC D|: E F :|[1 G A|[2 B c|\n";
    let score = parse_abc(text).expect("ABC volta markers parse");
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(
        measures[2].volta.as_ref().map(|volta| volta.number),
        Some(1)
    );
    assert_eq!(
        measures[3].volta.as_ref().map(|volta| volta.number),
        Some(2)
    );
    assert!(
        measures[2]
            .volta
            .as_ref()
            .is_some_and(|volta| volta.kind == "begin_end")
    );
    assert_eq!(measures[3].volta.as_ref().unwrap().kind, "begin_end");

    let serialized = serialize_abc(&score).expect("ABC volta markers serialize");
    assert!(serialized.contains("[1"));
    assert!(serialized.contains("[2"));
    let restored = parse_abc(&serialized).expect("serialized volta markers parse");
    assert_eq!(
        restored.parts[0].staves[0].measures[2]
            .volta
            .as_ref()
            .map(|volta| volta.number),
        Some(1)
    );
    assert_eq!(
        restored.parts[0].staves[0].measures[2].volta,
        measures[2].volta
    );
}

#[test]
fn abc_repeat_with_single_bar_endings_plays_second_ending() {
    let text = "X:1\nT:Single-bar endings\nM:2/4\nL:1/4\nK:C\n|: C D | [1 E F :| [2 G A |]";
    let score = parse_abc(text).expect("ABC endings parse");
    assert!(!export_loss_diagnostics(&score).iter().any(|diagnostic| {
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/volta"))
    }));
    let check = |score: &Score| {
        let measures = &score.parts[0].staves[0].measures;
        assert_eq!(measures.len(), 3);
        assert_eq!(measures[1].volta.as_ref().unwrap().kind, "begin_end");
        assert_eq!(measures[2].volta.as_ref().unwrap().kind, "begin_end");
        assert_eq!(acorde_core::measure_sequence(score), vec![0, 1, 0, 2]);
        let pitches: Vec<_> =
            acorde_core::to_playback_events(score, &acorde_core::PlaybackOptions::default())
                .iter()
                .map(|event| event.pitch_midi)
                .collect();
        assert_eq!(pitches, vec![60, 62, 64, 65, 60, 62, 67, 69]);
    };
    check(&score);
    let serialized = serialize_abc(&score).expect("ABC endings serialize");
    check(&parse_abc(&serialized).expect("ABC endings reparse"));
}

#[test]
fn abc_multi_bar_endings_close_at_their_boundary() {
    let text =
        "X:1\nT:Multi-bar endings\nM:2/4\nL:1/4\nK:C\n|: C D | [1 E F | G A :| [2 B c | d e |]";
    let score = parse_abc(text).expect("ABC endings parse");
    assert!(!export_loss_diagnostics(&score).iter().any(|diagnostic| {
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/volta"))
    }));
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(measures[1].volta.as_ref().unwrap().kind, "begin");
    assert_eq!(measures[2].volta.as_ref().unwrap().kind, "end");
    assert_eq!(measures[3].volta.as_ref().unwrap().kind, "begin");
    assert_eq!(measures[4].volta.as_ref().unwrap().kind, "end");
    assert_eq!(
        acorde_core::measure_sequence(&score),
        vec![0, 1, 2, 0, 3, 4]
    );

    let serialized = serialize_abc(&score).expect("ABC endings serialize");
    let restored = parse_abc(&serialized).expect("ABC endings reparse");
    assert_eq!(
        acorde_core::measure_sequence(&restored),
        acorde_core::measure_sequence(&score)
    );
}

#[test]
fn simple_tune_first_measure_notes() {
    let score = parse_abc(SIMPLE).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    let pitched: Vec<_> = voice.iter().filter(|n| !n.is_rest).collect();
    assert_eq!(pitched.len(), 4);
    assert_eq!(pitched[0].pitches[0].step, Step::C);
    assert_eq!(pitched[0].duration, Duration::Quarter);
    assert_eq!(pitched[1].pitches[0].step, Step::D);
    assert_eq!(pitched[2].pitches[0].step, Step::E);
    assert_eq!(pitched[3].pitches[0].step, Step::F);
}

#[test]
fn time_signature_parsed() {
    let score = parse_abc(SIMPLE).unwrap();
    assert_eq!(score.settings.time_signature.numerator, 4);
    assert_eq!(score.settings.time_signature.denominator, 4);
}

#[test]
fn key_major() {
    let abc = "X:1\nT:T\nM:4/4\nL:1/4\nK:G\nG A B c|\n";
    let score = parse_abc(abc).unwrap();
    assert_eq!(score.settings.key_signature.fifths, 1);
    assert_eq!(score.settings.key_signature.mode, "major");
}

#[test]
fn key_minor() {
    let abc = "X:1\nT:T\nM:4/4\nL:1/4\nK:Dm\nD E F G|\n";
    let score = parse_abc(abc).unwrap();
    assert_eq!(score.settings.key_signature.fifths, -1);
    assert_eq!(score.settings.key_signature.mode, "minor");
}

#[test]
fn accidentals() {
    let abc = "X:1\nT:T\nM:4/4\nL:1/4\nK:C\n^C _E =G D|\n";
    let score = parse_abc(abc).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    let pitched: Vec<_> = voice.iter().filter(|n| !n.is_rest).collect();
    assert_eq!(pitched[0].pitches[0].alter, 1); // ^C
    assert_eq!(pitched[1].pitches[0].alter, -1); // _E
    assert_eq!(pitched[2].pitches[0].alter, 0); // =G
}

#[test]
fn key_signature_and_bar_accidentals_change_sounding_pitches() {
    let abc = "X:1\nM:4/4\nL:1/4\nK:G\nF =F\nF G|F [K:Dm]B [BDF] ^B\nB|\n";
    let score = parse_abc(abc).expect("keyed ABC parses");
    let first = &score.parts[0].staves[0].measures[0].voices[0];
    let second = &score.parts[0].staves[0].measures[1].voices[0];

    assert_eq!(first[0].pitches[0].alter, 1, "K:G makes F sound F-sharp");
    assert_eq!(first[0].pitches[0].to_midi(), 66);
    assert_eq!(
        first[1].pitches[0].alter, 0,
        "=F cancels the key for this bar"
    );
    assert_eq!(
        first[2].pitches[0].alter, 0,
        "bar accidental remains in force"
    );
    assert_eq!(second[0].pitches[0].alter, 1, "key resumes after a barline");
    assert_eq!(
        second[1].pitches[0].alter, -1,
        "inline K:Dm affects following notes"
    );
    assert_eq!(second[2].pitches[0].alter, -1, "key applies inside chords");
    assert_eq!(
        second[3].pitches[0].alter, 1,
        "explicit accidental overrides the key"
    );
    assert_eq!(
        second[4].pitches[0].alter, 1,
        "explicit accidental remains in force"
    );

    let musicxml = crate::serialize_musicxml(&score).expect("MusicXML export succeeds");
    assert!(
        musicxml.contains("<alter>1</alter>") && musicxml.contains("<alter>-1</alter>"),
        "export keeps the resolved sounding alterations"
    );
}

#[test]
fn supported_abc_decorations_become_articulations() {
    let abc = "X:1\nT:Decorations\nM:6/4\nL:1/4\nK:C\n!staccato!C !accent!D !fermata!E +trill+ F !invertedmordent! G !shake! A|\n";
    let score = parse_abc(abc).expect("decorated ABC parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(
        notes[0].articulations,
        vec![acorde_core::Articulation::Staccato]
    );
    assert_eq!(
        notes[1].articulations,
        vec![acorde_core::Articulation::Accent]
    );
    assert_eq!(
        notes[2].articulations,
        vec![acorde_core::Articulation::Fermata]
    );
    assert_eq!(
        notes[3].articulations,
        vec![acorde_core::Articulation::Trill]
    );
    assert_eq!(
        notes[4].articulations,
        vec![acorde_core::Articulation::InvertedMordent]
    );
    assert_eq!(
        notes[5].articulations,
        vec![acorde_core::Articulation::Shake]
    );
    let serialized = serialize_abc(&score).expect("supported decorations serialize");
    assert!(serialized.contains("!staccato!C"));
    assert!(serialized.contains("!accent!D"));
    assert!(serialized.contains("!fermata!E"));
    assert!(serialized.contains("!trill!F"));
    assert!(serialized.contains("!invertedmordent!G"));
    assert!(serialized.contains("!shake!A"));
    let restored = parse_abc(&serialized).expect("serialized decorations parse");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].articulations,
        notes[0].articulations
    );
    assert!(loss_diagnostics(abc).is_empty());
}

#[test]
fn abc_mordent_aliases_preserve_directional_semantics() {
    let abc = "X:1\nT:Mordent aliases\nM:2/4\nL:1/4\nK:C\n!uppermordent!C !lowermordent!D|\n";
    let score = parse_abc(abc).expect("mordent aliases parse");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(
        notes[0].articulations,
        vec![acorde_core::Articulation::Mordent]
    );
    assert_eq!(
        notes[1].articulations,
        vec![acorde_core::Articulation::InvertedMordent]
    );
    let serialized = serialize_abc(&score).expect("mordent aliases serialize");
    assert!(serialized.contains("!mordent!C"));
    assert!(serialized.contains("!invertedmordent!D"));
}

#[test]
fn abc_rest_decorations_round_trip_without_loss() {
    let abc = "X:1\nT:Rest decoration\nM:2/4\nL:1/4\nK:C\n!fermata!z C|\n";
    let score = parse_abc(abc).expect("decorated rest parses");
    let rest = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(rest.is_rest);
    assert_eq!(rest.articulations, vec![acorde_core::Articulation::Fermata]);
    let serialized = serialize_abc(&score).expect("decorated rest serializes");
    assert!(serialized.contains("!fermata!z"));
    let restored = parse_abc(&serialized).expect("serialized decorated rest parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].articulations,
        rest.articulations
    );
    assert!(export_loss_diagnostics(&score).is_empty());
}

#[test]
fn abc_tuplet_marker_preserves_triplet_timing_and_round_trip() {
    let abc = "X:1\nT:Triplet\nM:2/4\nL:1/4\nK:C\n(3CDE F|\n";
    let score = parse_abc(abc).expect("ABC triplet parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    let triplet = notes
        .iter()
        .filter(|note| !note.is_rest)
        .take(3)
        .collect::<Vec<_>>();
    assert_eq!(triplet.len(), 3);
    assert!(triplet.iter().all(|note| {
        note.tuplet
            == Some(TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            })
    }));
    let triplet_beats: f64 = triplet.iter().map(|note| note.beats()).sum();
    assert!((triplet_beats - 2.0).abs() < 1e-9);

    let serialized = serialize_abc(&score).expect("ABC triplet serializes");
    assert!(serialized.contains("(3:2:3"));
    assert!(export_loss_diagnostics(&score).iter().all(|diagnostic| {
        !diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/tuplet"))
    }));
    let restored = parse_abc(&serialized).expect("serialized triplet parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].tuplet,
        Some(TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        })
    );
}

#[test]
fn abc_export_reports_incomplete_tuplet_group_at_first_note() {
    let mut score = Score::new("Incomplete tuplet", 120, 4, 4, 0, 1);
    let notes = &mut score.parts[0].staves[0].measures[0].voices[0];
    notes.push(Note::new(Pitch::new(Step::D, 4), Duration::Quarter));
    for note in notes.iter_mut().take(2) {
        note.tuplet = Some(TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        });
    }

    let diagnostics = export_loss_diagnostics(&score);
    let diagnostic = diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic.source_location.as_deref()
                == Some("/score/part/1/staff/1/measure/1/voice/1/note/1/tuplet")
        })
        .expect("incomplete tuplet is diagnosed");
    assert_eq!(diagnostic.code, "abc.export-unsupported-field");
    assert_eq!(diagnostic.preserved_value.as_deref(), Some("3:2:2 notes"));
    assert_eq!(
        diagnostic.loss_reason.as_deref(),
        Some("ABC export cannot preserve an incomplete tuplet group")
    );
    assert_eq!(
        diagnostics
            .iter()
            .filter(|diagnostic| diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/tuplet")))
            .count(),
        1
    );
}

#[test]
fn abc_ties_preserve_start_and_end_across_notes() {
    let abc = "X:1\nT:Tie\nM:2/4\nL:1/4\nK:C\nC-D E|\n";
    let score = parse_abc(abc).expect("ABC tie parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(notes[0].tie_start);
    assert!(notes[1].tie_end);
    assert!(!notes[1].tie_start);

    let serialized = serialize_abc(&score).expect("ABC tie serializes");
    assert!(serialized.contains("C- D"));
    let restored = parse_abc(&serialized).expect("serialized tie parses");
    let restored_notes = &restored.parts[0].staves[0].measures[0].voices[0];
    assert!(restored_notes[0].tie_start);
    assert!(restored_notes[1].tie_end);
}

#[test]
fn abc_slurs_preserve_start_and_end_across_notes() {
    let abc = "X:1\nT:Slur\nM:3/4\nL:1/4\nK:C\n(C D E) F|\n";
    let score = parse_abc(abc).expect("ABC slur parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(notes[0].slur_start);
    assert!(notes[2].slur_end);
    assert!(!notes[1].slur_start);

    let serialized = serialize_abc(&score).expect("ABC slur serializes");
    assert!(serialized.contains("(C D E)"));
    let restored = parse_abc(&serialized).expect("serialized slur parses");
    let restored_notes = &restored.parts[0].staves[0].measures[0].voices[0];
    assert!(restored_notes[0].slur_start);
    assert!(restored_notes[2].slur_end);
}

#[test]
fn abc_grace_groups_preserve_grace_note_flags() {
    let abc = "X:1\nT:Grace\nM:2/4\nL:1/4\nK:C\n{g a} B|\n";
    let score = parse_abc(abc).expect("ABC grace group parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(notes[0].is_grace);
    assert!(notes[1].is_grace);
    assert!(!notes[2].is_grace);

    let serialized = serialize_abc(&score).expect("ABC grace group serializes");
    assert!(serialized.contains("{g}"));
    assert!(serialized.contains("{a}"));
    let restored = parse_abc(&serialized).expect("serialized grace group parses");
    let restored_notes = &restored.parts[0].staves[0].measures[0].voices[0];
    assert!(restored_notes[0].is_grace);
    assert!(restored_notes[1].is_grace);
    assert!(!restored_notes[2].is_grace);
}

#[test]
fn abc_lyrics_align_and_round_trip() {
    let abc = "X:1\nT:Lyrics\nM:3/4\nL:1/4\nK:C\nC D E|\nw: do- -re mi\n";
    let score = parse_abc(abc).expect("ABC lyrics parse");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(
        notes[0].lyric.as_ref().map(|lyric| lyric.text.as_str()),
        Some("do")
    );
    assert_eq!(
        notes[0].lyric.as_ref().map(|lyric| lyric.syllabic.as_str()),
        Some("begin")
    );
    assert_eq!(
        notes[1].lyric.as_ref().map(|lyric| lyric.text.as_str()),
        Some("re")
    );
    assert_eq!(
        notes[1].lyric.as_ref().map(|lyric| lyric.syllabic.as_str()),
        Some("end")
    );
    assert_eq!(
        notes[2].lyric.as_ref().map(|lyric| lyric.text.as_str()),
        Some("mi")
    );
    assert_eq!(
        notes[2].lyric.as_ref().map(|lyric| lyric.syllabic.as_str()),
        Some("single")
    );

    let serialized = serialize_abc(&score).expect("ABC lyrics serialize");
    assert!(serialized.contains("w: do- -re mi"));
    let restored = parse_abc(&serialized).expect("serialized ABC lyrics parse");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][1].lyric,
        notes[1].lyric
    );
}

#[test]
fn abc_lyrics_preserve_unlyricized_note_positions() {
    let mut score = Score::new("Lyrics", 120, 4, 4, 0, 1);
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    voice.clear();
    voice.push(Note::new(Pitch::new(Step::C, 4), Duration::Quarter));
    let mut second = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    second.lyric = Some(acorde_core::Lyric {
        placement_above: None,
        text: "word".to_string(),
        syllabic: "single".to_string(),
        extend: false,
    });
    voice.push(second);

    let serialized = serialize_abc(&score).expect("ABC lyrics serialize");
    assert!(serialized.contains("w: * word"));
    let restored = parse_abc(&serialized).expect("serialized ABC lyrics parse");
    let restored_voice = &restored.parts[0].staves[0].measures[0].voices[0];
    assert!(restored_voice[0].lyric.is_none());
    assert_eq!(
        restored_voice[1]
            .lyric
            .as_ref()
            .map(|lyric| lyric.text.as_str()),
        Some("word")
    );
}

#[test]
fn quarter_accidentals_round_trip_in_common_subset() {
    let abc = "X:1\nT:T\nM:4/4\nL:1/4\nK:C\n^/C _/D E F|\n";
    let score = parse_abc(abc).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    let pitched: Vec<_> = voice.iter().filter(|n| !n.is_rest).collect();
    assert_eq!(pitched[0].pitches[0].microtone_cents, 50);
    assert_eq!(pitched[1].pitches[0].microtone_cents, -50);
    let serialized = serialize_abc(&score).unwrap();
    assert!(serialized.contains("^/C") && serialized.contains("_/D"));
}

#[test]
fn double_accidentals_round_trip_without_silent_loss() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![Note::new(
        Pitch::with_microtone(Step::C, 4, 2, 0),
        Duration::Quarter,
    )];
    let abc = serialize_abc(&score).unwrap();
    assert!(abc.contains("^^C"));
    let restored = parse_abc(&abc).unwrap();
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].pitches[0].alter,
        2
    );
    assert!(export_loss_diagnostics(&score).is_empty());
}

#[test]
fn mixed_semitone_and_quarter_tone_reports_loss() {
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![Note::new(
        Pitch::with_microtone(Step::C, 4, 1, 50),
        Duration::Quarter,
    )];
    let diagnostics = export_loss_diagnostics(&score);
    assert_eq!(diagnostics.len(), 1);
    assert!(
        diagnostics[0]
            .preserved_value
            .as_deref()
            .is_some_and(|value| value.contains("alter=1") && value.contains("microtone_cents=50"))
    );
}

#[test]
fn octave_modifiers() {
    let abc = "X:1\nT:T\nM:4/4\nL:1/4\nK:C\nC, c' D E|\n";
    let score = parse_abc(abc).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    let pitched: Vec<_> = voice.iter().filter(|n| !n.is_rest).collect();
    assert_eq!(pitched[0].pitches[0].octave, 3); // C, = octave 3
    assert_eq!(pitched[1].pitches[0].octave, 6); // c' = octave 6
}

#[test]
fn dotted_quarter() {
    // L:1/8, so C3 = dotted quarter (3/8 of a whole = 1.5 beats)
    let abc = "X:1\nT:T\nM:4/4\nL:1/8\nK:C\nC3 E z2|\n";
    let score = parse_abc(abc).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    let pitched: Vec<_> = voice.iter().filter(|n| !n.is_rest).collect();
    assert_eq!(pitched[0].duration, Duration::Quarter);
    assert_eq!(pitched[0].dot_count, 1);
}

#[test]
fn chord() {
    let abc = "X:1\nT:T\nM:4/4\nL:1/4\nK:C\n[CEG] D E F|\n";
    let score = parse_abc(abc).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    let first = voice.iter().find(|n| !n.is_rest).unwrap();
    assert_eq!(first.pitches.len(), 3);
    assert_eq!(first.pitches[0].step, Step::C);
    assert_eq!(first.pitches[1].step, Step::E);
    assert_eq!(first.pitches[2].step, Step::G);
}

#[test]
fn whole_measure_rest() {
    let abc = "X:1\nT:T\nM:4/4\nL:1/4\nK:C\nZ|C D E F|\n";
    let score = parse_abc(abc).unwrap();
    assert_eq!(score.parts[0].staves[0].measures.len(), 2);
    let v0 = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(v0.iter().all(|n| n.is_rest));
}

#[test]
fn three_four_time() {
    let abc = "X:1\nT:T\nM:3/4\nL:1/4\nK:C\nC D E|F G A|\n";
    let score = parse_abc(abc).unwrap();
    assert_eq!(score.settings.time_signature.numerator, 3);
    assert_eq!(score.parts[0].staves[0].measures.len(), 2);
    let beats: f64 = score.parts[0].staves[0].measures[0].voices[0]
        .iter()
        .map(|n| n.beats())
        .sum();
    assert!((beats - 3.0).abs() < 0.01);
}

// ── serialize_abc tests ──────────────────────────────────────────────────

#[test]
fn abc_serialize_header() {
    use acorde_core::Score;
    let score = Score::new("MySong", 120, 4, 4, 0, 1);
    let abc = serialize_abc(&score).unwrap();
    assert!(abc.contains("T:MySong\n"), "missing title");
    assert!(abc.contains("M:4/4\n"), "missing meter");
    assert!(abc.contains("L:1/4\n"), "missing unit length");
    assert!(abc.contains("Q:1/4=120\n"), "missing tempo");
    assert!(abc.contains("K:C\n"), "missing key");
}

#[test]
fn abc_serialize_cde_quarter_notes() {
    use acorde_core::{Duration, Note, Pitch, Score, Step};
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::E, 4), Duration::Quarter),
    ];
    let abc = serialize_abc(&score).unwrap();
    assert!(abc.contains("C "), "C4 missing");
    assert!(abc.contains("D "), "D4 missing");
    assert!(abc.contains("E "), "E4 missing");
}

#[test]
fn abc_serialize_half_note() {
    use acorde_core::{Duration, Note, Pitch, Score, Step};
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::G, 4), Duration::Half)];
    let abc = serialize_abc(&score).unwrap();
    assert!(abc.contains("G2 "), "Half note should be G2");
}

#[test]
fn abc_serialize_dotted_half() {
    use acorde_core::{Duration, Note, Pitch, Score, Step};
    let mut score = Score::new("T", 120, 3, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Half);
    note.dot_count = 1;
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let abc = serialize_abc(&score).unwrap();
    assert!(abc.contains("C3 "), "Dotted half should be C3");
}

#[test]
fn abc_serialize_rest() {
    use acorde_core::{Duration, Note, Score};
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![Note::rest(Duration::Quarter)];
    let abc = serialize_abc(&score).unwrap();
    assert!(abc.contains("z "), "Quarter rest should be 'z'");
}

#[test]
fn abc_serialize_chord() {
    use acorde_core::{Duration, Note, Pitch, Score, Step};
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    note.pitches.push(Pitch::new(Step::E, 4));
    score.parts[0].staves[0].measures[0].voices[0] = vec![note];
    let abc = serialize_abc(&score).unwrap();
    assert!(abc.contains("[CE] "), "Chord should be [CE]");
}

#[test]
fn abc_chord_quarter_accidentals_round_trip() {
    let abc = "X:1\nT:Quarter chord\nM:4/4\nL:1/4\nK:C\n[^/CE] [_/DF]|\n";
    let score = parse_abc(abc).expect("quarter-tone chord parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes[0].pitches[0].microtone_cents, 50);
    assert_eq!(notes[0].pitches[0].alter, 0);
    assert_eq!(notes[1].pitches[0].microtone_cents, -50);
    assert_eq!(notes[1].pitches[0].alter, 0);

    let serialized = serialize_abc(&score).expect("quarter-tone chord serializes");
    assert!(serialized.contains("[^/CE]"));
    assert!(serialized.contains("[_/DF]"));
    let restored = parse_abc(&serialized).expect("serialized quarter-tone chord parses");
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][0].pitches[0].microtone_cents,
        50
    );
    assert_eq!(
        restored.parts[0].staves[0].measures[0].voices[0][1].pitches[0].microtone_cents,
        -50
    );
    assert!(export_loss_diagnostics(&score).is_empty());
}

#[test]
fn abc_chord_double_accidentals_match_note_semantics() {
    let abc = "X:1\nT:Double chord\nM:4/4\nL:1/4\nK:C\n[^^C__E]|\n";
    let score = parse_abc(abc).expect("double-accidental chord parses");
    let pitches = &score.parts[0].staves[0].measures[0].voices[0][0].pitches;
    assert_eq!(pitches[0].alter, 2);
    assert_eq!(pitches[1].alter, -2);
    let serialized = serialize_abc(&score).expect("double-accidental chord serializes");
    assert!(serialized.contains("[^^C__E]"));
    let restored = parse_abc(&serialized).expect("serialized double chord parses");
    let restored_pitches = &restored.parts[0].staves[0].measures[0].voices[0][0].pitches;
    assert_eq!(restored_pitches[0].alter, 2);
    assert_eq!(restored_pitches[1].alter, -2);
    assert!(export_loss_diagnostics(&score).is_empty());
}

#[test]
fn abc_singlepart_no_voice_tags() {
    use acorde_core::Score;
    let score = Score::new("T", 120, 4, 4, 0, 1);
    let abc = serialize_abc(&score).unwrap();
    assert!(!abc.contains("V:"), "single part should have no V: tags");
}

#[test]
fn abc_multipart_emits_voice_tags() {
    use acorde_core::{Clef, Measure, Part, Score, Staff};
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    let mut p2 = Part::new("Bass", "B.");
    let mut staff = Staff::new(Clef::Bass);
    let mut m = Measure::empty(4, 4);
    m.number = 1;
    staff.measures.push(m);
    p2.staves.push(staff);
    score.parts.push(p2);
    let abc = serialize_abc(&score).unwrap();
    assert!(abc.contains("V:1 name=\"Piano\"\n"), "missing V:1: {abc}");
    assert!(
        abc.contains("V:2 name=\"Bass\" clef=bass\n"),
        "missing V:2: {abc}"
    );
}

#[test]
fn abc_voice_tags_preserve_multipart_semantics() {
    let abc = "X:1\nT:Voices\nM:2/4\nL:1/4\nK:C\nV:1\nC D|\nV:2\nG, A,|\n";
    let score = parse_abc(abc).expect("multi-voice ABC parses");
    assert_eq!(score.parts.len(), 2);
    assert_eq!(score.parts[0].staves[0].measures.len(), 1);
    assert_eq!(score.parts[1].staves[0].measures.len(), 1);
    assert_eq!(score.parts[0].staves[0].measures[0].voices[0].len(), 2);
    assert_eq!(score.parts[1].staves[0].measures[0].voices[0].len(), 2);
    assert_eq!(
        score.parts[1].staves[0].measures[0].voices[0][0].pitches[0].octave,
        3
    );
}

#[test]
fn abc_roundtrip_pitches() {
    use acorde_core::{Duration, Note, Pitch, Score, Step};
    let mut score = Score::new("T", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::G, 4), Duration::Quarter),
        Note::new(Pitch::new(Step::C, 5), Duration::Quarter),
    ];
    let abc = serialize_abc(&score).unwrap();
    let score2 = parse_abc(&abc).unwrap();
    let notes: Vec<_> = score2.parts[0].staves[0].measures[0].voices[0]
        .iter()
        .filter(|n| !n.is_rest)
        .collect();
    assert_eq!(notes.len(), 3);
    assert_eq!(notes[0].pitches[0].step, Step::C);
    assert_eq!(notes[0].pitches[0].octave, 4);
    assert_eq!(notes[2].pitches[0].step, Step::C);
    assert_eq!(notes[2].pitches[0].octave, 5);
}

#[test]
fn abc_middle_modifier_preserves_pitch_and_round_trips() {
    let abc = "X:1\nT:middle modifier\nM:4/4\nL:1/4\nK:C\nV:B clef=bass middle=d\n[V:B] d4 |]\n";
    let score = parse_abc(abc).expect("middle modifier parses");
    let staff = &score.parts[0].staves[0];
    match &staff.clef {
        Clef::AbcMiddle { base, middle } => {
            assert_eq!(**base, Clef::Bass);
            assert_eq!(middle.step, Step::D);
            assert_eq!(middle.octave, 5);
        }
        other => panic!("expected ABC middle clef, got {other:?}"),
    }
    let note = &staff.measures[0].voices[0][0];
    assert_eq!(note.pitches[0], Pitch::new(Step::D, 5));
    assert_eq!(note.beats(), 4.0);

    let serialized = serialize_abc(&score).expect("middle modifier serializes");
    assert!(serialized.contains("clef=bass middle=d"), "{serialized}");
    let restored = parse_abc(&serialized).expect("serialized middle modifier parses");
    assert!(matches!(
        restored.parts[0].staves[0].clef,
        Clef::AbcMiddle { .. }
    ));
}

#[test]
fn abc_middle_modifier_without_explicit_clef_is_diagnosed() {
    let abc = "X:1\nT:middle modifier\nM:4/4\nL:1/4\nK:C\nV:B middle=d\n[V:B] d4 |]\n";
    let error = parse_abc(abc).expect_err("ambiguous middle modifier must fail");
    assert!(error.to_string().contains("requires an explicit clef="));
}

#[test]
fn abc_inline_middle_modifier_round_trips_at_a_measure_boundary() {
    let abc = "X:1\nT:inline middle\nM:4/4\nL:1/4\nK:C\nC4|[K:C clef=bass middle=d]d4|]\n";
    let score = parse_abc(abc).expect("inline middle modifier parses");
    let staff = &score.parts[0].staves[0];
    assert!(matches!(staff.clef, Clef::Treble));
    assert!(matches!(
        staff.measures[1].clef,
        Some(Clef::AbcMiddle { .. })
    ));

    let serialized = serialize_abc(&score).expect("inline middle modifier serializes");
    assert!(
        serialized.contains("[K:C clef=bass middle=d]"),
        "{serialized}"
    );
    let restored = parse_abc(&serialized).expect("serialized inline modifier parses");
    assert!(matches!(
        restored.parts[0].staves[0].measures[1].clef,
        Some(Clef::AbcMiddle { .. })
    ));
}

#[test]
fn abc_chord_symbols_name_root_kind_and_bass() {
    let score = parse_abc(
            "X:1\nM:4/4\nL:1/4\nK:C\n\"F#min\"C \"Bbmaj\"D \"C+\"E \"Do\"F | \"E♭sus\"G \"A-\"A \"G/B\"B \"H7\"c |",
        )
        .unwrap();
    let symbols: Vec<Option<(String, String, Option<String>)>> = score.parts[0].staves[0]
        .measures
        .iter()
        .flat_map(|m| &m.voices[0])
        .map(|n| {
            n.chord_symbol
                .as_ref()
                .map(|c| (c.root.clone(), c.kind.clone(), c.bass.clone()))
        })
        .collect();
    let expect = |root: &str, kind: &str, bass: Option<&str>| {
        Some((root.to_string(), kind.to_string(), bass.map(str::to_string)))
    };
    assert_eq!(
        symbols,
        [
            expect("F#", "minor", None),
            expect("Bb", "major", None),
            expect("C", "augmented", None),
            expect("D", "diminished", None),
            expect("Eb", "suspended-fourth", None),
            expect("A", "minor", None),
            expect("G", "major", Some("B")),
            // `H` is not a note name, so the text is an annotation, not a chord.
            None,
        ]
    );
}

#[test]
fn abc_broken_rhythm_shortens_every_written_value() {
    for (written, shortened) in [
        ("8", Duration::Whole),
        ("4", Duration::Half),
        ("2", Duration::Quarter),
        ("", Duration::Eighth),
        ("/", Duration::Sixteenth),
        ("/4", Duration::ThirtySecond),
        ("/8", Duration::SixtyFourth),
    ] {
        let score = parse_abc(&format!("X:1\nM:none\nL:1/4\nK:C\nC{written}<D{written}|")).unwrap();
        let first = &score.parts[0].staves[0].measures[0].voices[0][0];
        assert_eq!(first.duration, shortened, "C{written}<");
        assert_eq!(first.dot_count, 0);
    }
}

#[test]
fn abc_voice_clefs_round_trip_in_a_multipart_score() {
    let clefs = [
        Clef::Bass,
        Clef::Alto,
        Clef::Tenor,
        Clef::Soprano,
        Clef::MezzoSoprano,
        Clef::Baritone,
    ];
    let mut score = Score::new("Clefs", 120, 4, 4, 0, 1);
    let template = score.parts.remove(0);
    for (index, clef) in clefs.iter().enumerate() {
        let mut part = template.clone();
        part.id = format!("P{index}");
        part.name = format!("Part {index}");
        part.staves[0].clef = clef.clone();
        score.parts.push(part);
    }
    let back = parse_abc(&serialize_abc(&score).unwrap()).unwrap();
    let read: Vec<Clef> = back
        .parts
        .iter()
        .map(|p| p.staves[0].clef.clone())
        .collect();
    assert_eq!(read, clefs);
}

fn tune(body: &str) -> String {
    format!("X:1\nT:Test\nM:4/4\nL:1/4\nK:C\n{body}\n")
}

/// Every sounding pitch of a part in playback order, repeats played out.
fn played(score: &Score, part: usize) -> Vec<i16> {
    acorde_core::measure_sequence(score)
        .into_iter()
        .filter_map(|index| score.parts[part].staves[0].measures.get(index))
        .flat_map(|measure| &measure.voices[0])
        .filter(|note| !note.is_rest)
        .map(|note| note.pitches[0].to_midi())
        .collect()
}

#[test]
fn endings_next_to_a_barline_may_drop_the_bracket() {
    let long = parse_abc(&tune("|: C4 |[1 D4 :|[2 E4 |]")).unwrap();
    assert_eq!(played(&long, 0), [60, 62, 60, 64]);
    for body in ["|: C4 |1 D4 :|2 E4 |]", "|: C4 |1 D4 :|\n|2 E4 |]"] {
        let short = parse_abc(&tune(body)).unwrap();
        assert_eq!(played(&short, 0), played(&long, 0), "{body}");
    }
    let passes = parse_abc(&tune("|: C4 |1,3 D4 :|2 E4 :|")).unwrap();
    let volta = passes.parts[0].staves[0].measures[1].volta.as_ref();
    assert_eq!(volta.unwrap().numbers, [1, 3]);
}

#[test]
fn inline_voice_fields_change_voice() {
    let lines = parse_abc(&tune("V:1\nC4 | D4 |\nV:2\nE,4 | F,4 |")).unwrap();
    for body in [
        "V:1\nV:2\n[V:1] C4 | D4 |\n[V:2] E,4 | F,4 |",
        "[V:1] C4 |\n[V:2] E,4 |\n[V:1] D4 |\n[V:2] F,4 |",
        "[V:1] C4 | [V:2] E,4 |\n[V:1] D4 | [V:2] F,4 |",
    ] {
        let inline = parse_abc(&tune(body)).unwrap();
        assert_eq!(inline.parts.len(), 2, "{body}");
        for part in 0..2 {
            assert_eq!(played(&inline, part), played(&lines, part), "{body}");
        }
    }
}

#[test]
fn inline_voice_pieces_keep_repeats_quotes_and_lyrics() {
    // `A:|` right after the field is a note and a repeat, not an `A:` field.
    let repeat = parse_abc(&tune("[V:1]A:|")).unwrap();
    assert_eq!(played(&repeat, 0), [69, 69]);

    let quoted = parse_abc(&tune("\"^[V:2]\"C D")).unwrap();
    assert_eq!(quoted.parts.len(), 1);
    assert_eq!(played(&quoted, 0), [60, 62]);

    let sung = parse_abc(&tune(
        "[V:1] C D | [V:2] E, F, | [V:1] E F |\n[V:1]\nw: a b c d",
    ))
    .unwrap();
    let words: Vec<_> = sung.parts[0].staves[0]
        .measures
        .iter()
        .flat_map(|measure| &measure.voices[0])
        .filter_map(|note| note.lyric.as_ref().map(|lyric| lyric.text.clone()))
        .collect();
    assert_eq!(words, ["a", "b", "c", "d"]);

    // An unclosed field must not loop or panic.
    assert!(parse_abc(&tune("C D [V:2 E F")).is_ok());
}

#[test]
fn tunebooks_are_split_and_reported() {
    let book = "M:3/4\nL:1/4\n\nX:1\nT:One\nK:C\nC D E |\n\nA note between tunes.\n\
                X:2\nT:Two\nM:4/4\nK:G\nG A B c |\n";
    let tunes = split_abc_tunes(book).unwrap();
    assert_eq!(tunes.len(), 2);
    let first = parse_abc(&tunes[0]).unwrap();
    assert_eq!(first.metadata.title, "One");
    assert_eq!(first.settings.time_signature.numerator, 3);
    assert_eq!(played(&first, 0), [60, 62, 64]);
    let second = parse_abc(&tunes[1]).unwrap();
    assert_eq!(second.metadata.title, "Two");
    assert_eq!(second.settings.time_signature.numerator, 4);
    assert_eq!(played(&second, 0), [67, 69, 71, 72]);

    let warnings = loss_diagnostics(book);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].code, "abc.multiple-tunes");
    assert_eq!(
        warnings[0].source_location.as_deref(),
        Some("/line/10/header/X")
    );
    assert!(loss_diagnostics(&tunes[0]).is_empty());

    assert!(split_abc_tunes("C D E").unwrap().is_empty());
    assert!(split_abc_tunes(&"X:1\n".repeat(MAX_TUNES + 1)).is_err());
}

#[test]
fn a_line_opening_with_a_repeat_is_not_reported_as_a_field() {
    assert!(loss_diagnostics(&tune("|: C D E F :|")).is_empty());
}

#[test]
fn ties_survive_a_change_of_voice() {
    for body in [
        "V:1\nC4-|\nV:2\nE4|\nV:1\nC4|\nV:2\nE4|",
        "[V:1] C4-|\n[V:2] E4|\n[V:1] C4|\n[V:2] E4|",
    ] {
        let score = parse_abc(&tune(body)).unwrap();
        let ties = |part: usize| {
            let measures = &score.parts[part].staves[0].measures;
            (
                measures[0].voices[0][0].tie_start,
                measures[1].voices[0][0].tie_end,
            )
        };
        assert_eq!(ties(0), (true, true), "{body}");
        assert_eq!(ties(1), (false, false), "{body}");
    }
}
