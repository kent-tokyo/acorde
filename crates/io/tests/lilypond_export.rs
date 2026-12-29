//! LilyPond export across clefs, keys, voices, lyrics, barlines and note attachments.
#![cfg(feature = "lilypond")]

use acorde_core::{
    Articulation, Barline, BeamState, ChordSymbol, Clef, Duration, Dynamic, HairpinKind,
    KeySignature, Lyric, Measure, MeasureLength, Note, NoteHead, OttavaKind, Part, Pitch, Score,
    Staff, Step, TimeSignature, TimeSymbol, VerseLyric, VoltaBracket,
};
use acorde_io::{serialize_lilypond, serialize_lilypond_with_report};

fn note(step: Step, duration: Duration) -> Note {
    Note::new(Pitch::new(step, 4), duration)
}

fn lyric(text: &str, syllabic: &str, extend: bool) -> Lyric {
    Lyric {
        placement_above: None,
        text: text.to_string(),
        syllabic: syllabic.to_string(),
        extend,
    }
}

fn one_part(staves: Vec<Staff>) -> Score {
    let mut score = Score::default();
    score.parts.clear();
    let mut part = Part::new("Piano", "Pno.");
    part.staves = staves;
    score.parts.push(part);
    score
}

fn codes(score: &Score) -> Vec<String> {
    serialize_lilypond_with_report(score)
        .expect("writes")
        .diagnostics
        .into_iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn writes_every_note_attachment() {
    let mut first = note(Step::C, Duration::Eighth);
    first.articulations = vec![
        Articulation::Staccato,
        Articulation::Staccatissimo,
        Articulation::Accent,
        Articulation::Tenuto,
        Articulation::Marcato,
        Articulation::Fermata,
        Articulation::Trill,
        Articulation::Mordent,
        Articulation::InvertedMordent,
        Articulation::Turn,
        Articulation::InvertedTurn,
        Articulation::UpBow,
        Articulation::DownBow,
        Articulation::Harmonic,
        Articulation::OpenString,
        Articulation::Stopped,
        Articulation::SnapPizzicato,
        Articulation::Caesura,
        Articulation::BreathMark,
        Articulation::Tremolo(2),
    ];
    first.dynamic = Some(Dynamic::Mf);
    first.hairpin_start = Some(HairpinKind::Crescendo);
    first.slur_start = true;
    first.beam = BeamState::Begin;
    first.glissando_start = true;
    first.trill_line_start = true;
    first.pedal_start = true;
    first.technique_text = Some("say \"hi\"".into());
    first.fingering = Some(3);
    first.string_number = Some(2);
    first.ottava_start = Some(OttavaKind::Va8);
    first.note_head = NoteHead::Diamond;
    first.tie_start = true;

    let mut second = note(Step::D, Duration::Eighth);
    second.hairpin_end = true;
    second.hairpin_start = Some(HairpinKind::Decrescendo);
    second.slur_end = true;
    second.beam = BeamState::End;
    second.trill_line_end = true;
    second.pedal_end = true;
    second.ottava_end = true;
    second.note_head = NoteHead::X;
    let mut chord = ChordSymbol::default();
    chord.root = "C".into();
    chord.kind = "minor-seventh".into();
    chord.bass = Some("G".into());
    second.chord_symbol = Some(chord);
    second.arpeggiate = Some(Default::default());

    let mut third = note(Step::E, Duration::Quarter);
    third.pitches.push(Pitch::new(Step::G, 4));
    third.pitch_tie_starts = vec![true, false];
    third.hidden = true;
    third.note_head = NoteHead::Slash;
    let mut fourth = note(Step::F, Duration::Quarter);
    fourth.ottava_start = Some(OttavaKind::Mb15);
    fourth.dot_count = 0;
    let mut fifth = note(Step::G, Duration::Quarter);
    fifth.ottava_start = Some(OttavaKind::Vb8);
    fifth.pitches[0].microtone_cents = 17;

    let mut staff = Staff::new(Clef::Treble);
    let mut measure = Measure::empty(4, 4);
    measure.voices[0] = vec![first, second, third, fourth, fifth];
    staff.measures.push(measure);
    let report = serialize_lilypond_with_report(&one_part(vec![staff])).expect("writes");
    let text = report.output;
    for wanted in [
        "-.",
        "-!",
        "->",
        "--",
        "-^",
        "\\fermata",
        "\\trill",
        "\\mordent",
        "\\prall",
        "\\turn",
        "\\reverseturn",
        "\\upbow",
        "\\downbow",
        "\\flageolet",
        "\\open",
        "\\stopped",
        "\\snappizzicato",
        "\\caesura",
        "\\breathe",
        ":32",
        "\\mf",
        "\\<",
        "\\>",
        "\\!",
        "\\glissando",
        "\\startTrillSpan",
        "\\stopTrillSpan",
        "\\sustainOn",
        "\\sustainOff",
        "\\arpeggio",
        "\\ottava #1",
        "\\ottava #-2",
        "\\ottava #-1",
        "\\ottava #0",
        "#'harmonic",
        "#'cross",
        "\\hideNotes",
        "say \\\"hi\\\"",
        "Cm7/G",
        "<e'~ g'>",
        "-3",
        "\\2",
    ] {
        assert!(text.contains(wanted), "{wanted} missing:\n{text}");
    }
    let got: Vec<_> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
    for wanted in [
        "lilypond.export-unsupported-notehead",
        "lilypond.export-chord-symbol-as-text",
        "lilypond.export-microtone",
    ] {
        assert!(got.contains(&wanted), "{wanted} in {got:?}");
    }
}

#[test]
fn writes_bars_lyrics_and_two_staves() {
    let mut upper = Staff::new(Clef::Treble);
    upper.transpose_semitones = -2;
    let mut lower = Staff::new(Clef::Bass);

    let mut bar1 = Measure::empty(3, 4);
    bar1.time_symbol = Some(TimeSymbol::Common);
    bar1.actual_length = MeasureLength::from_beats(1.0);
    bar1.tempo_text = Some("Allegro".into());
    bar1.rehearsal = Some("A".into());
    bar1.navigation = Some("Segno".into());
    bar1.barline_left = Barline::RepeatStart;
    bar1.volta = Some(VoltaBracket {
        number: 1,
        kind: "begin_end".into(),
        numbers: Vec::new(),
    });
    let mut sung = note(Step::C, Duration::Quarter);
    sung.lyric = Some(lyric("hal", "begin", false));
    sung.additional_lyrics = vec![VerseLyric {
        verse: 2,
        lyric: lyric("oh", "single", true),
    }];
    bar1.voices[0] = vec![sung];
    bar1.barline_right = Barline::RepeatEnd;

    let mut bar2 = Measure::empty(3, 4);
    bar2.time_sig = Some(TimeSignature {
        numerator: 2,
        denominator: 4,
    });
    bar2.clef = Some(Clef::Alto);
    bar2.key_sig = Some(KeySignature {
        fifths: -2,
        mode: "dorian".into(),
    });
    bar2.barline_left = Barline::RepeatStart;
    bar2.barline_right = Barline::Double;
    bar2.navigation = Some("Coda".into());
    let mut grace = note(Step::D, Duration::Eighth);
    grace.is_grace = true;
    grace.grace_slash = true;
    let mut grace2 = note(Step::E, Duration::Eighth);
    grace2.is_grace = true;
    bar2.voices[0] = vec![grace, note(Step::F, Duration::Half), grace2];
    bar2.voices[1] = vec![note(Step::A, Duration::Quarter)];

    let mut bar3 = Measure::empty(3, 4);
    bar3.actual_length = MeasureLength::from_beats(5.0);
    bar3.barline_right = Barline::Final;
    bar3.navigation = Some("Fine".into());
    bar3.navigation_text = Some("Fin".into());
    bar3.voices[0] = vec![Note::rest(Duration::Whole)];
    let mut bar4 = Measure::empty(3, 4);
    bar4.barline_right = Barline::Dashed;
    let mut hidden_rest = Note::rest(Duration::Whole);
    hidden_rest.hidden = true;
    bar4.voices[0] = vec![hidden_rest];
    let mut bar5 = Measure::empty(3, 4);
    bar5.barline_right = Barline::Dotted;
    let mut held = Note::rest(Duration::Whole);
    held.articulations.push(Articulation::Fermata);
    bar5.voices[0] = vec![held];
    let mut bar6 = Measure::empty(3, 4);
    bar6.barline_right = Barline::Invisible;

    upper.measures = vec![bar1, bar2, bar3, bar4, bar5, bar6];
    let mut low = Measure::empty(3, 4);
    low.voices[0] = vec![note(Step::C, Duration::Half)];
    lower.measures = vec![low];

    let mut score = one_part(vec![upper, lower]);
    score.metadata.title = "Song \"A\"".into();
    score.metadata.composer = "Me".into();
    score.metadata.lyricist = "You".into();
    let text = serialize_lilypond(&score).expect("writes");
    for wanted in [
        "PianoStaff",
        "\\transposition",
        "\\defaultTimeSignature",
        "\\partial",
        "\\once \\omit Staff.TimeSignature",
        "\\mark",
        "scripts.segno",
        "scripts.coda",
        "\"Fin\"",
        "\\bar \".|:\"",
        ":..:",
        "\\bar \"||\"",
        "\\bar \"|.\"",
        "\\bar \"!\"",
        "\\bar \";\"",
        "\\bar \"\"",
        "volta \"1.\"",
        "\\slashedGrace",
        "\\grace",
        "\\voiceOne",
        "\\voiceTwo",
        "\\new Lyrics",
        "\"hal\" --",
        "\"oh\" __",
        "\\key c \\dorian",
        "\\clef alto",
        "\\tempo \"Allegro\"",
        "poet = \"You\"",
        "composer = \"Me\"",
    ] {
        assert!(text.contains(wanted), "{wanted} missing:\n{text}");
    }
}

#[test]
fn names_every_clef() {
    let clefs = [
        (Clef::Tenor, "tenor"),
        (Clef::Percussion, "percussion"),
        (Clef::Treble8vb, "\"treble_8\""),
        (Clef::Treble8va, "\"treble^8\""),
        (Clef::Bass8vb, "\"bass_8\""),
        (Clef::Bass8va, "\"bass^8\""),
        (Clef::Soprano, "soprano"),
        (Clef::MezzoSoprano, "mezzosoprano"),
        (Clef::Baritone, "baritone"),
    ];
    for (clef, name) in clefs {
        let mut staff = Staff::new(clef);
        staff.measures.push(Measure::empty(4, 4));
        let text = serialize_lilypond(&one_part(vec![staff])).expect("writes");
        assert!(text.contains(&format!("\\clef {name}")), "{name}: {text}");
    }
}

#[test]
fn reports_marks_it_leaves_out() {
    let mut staff = Staff::new(Clef::Treble);
    staff.tablature = Some(acorde_core::TablatureConfig {
        lines: 6,
        tuning_midi: vec![64, 59, 55, 50, 45, 40],
        capo: 0,
    });
    let mut measure = Measure::empty(4, 4);
    let mut odd = note(Step::C, Duration::Quarter);
    odd.articulations.push(Articulation::Doit);
    odd.tremolo_pair = Some("start".into());
    odd.is_cue = false;
    measure.voices[0] = vec![odd];
    measure.mid_clefs.push(acorde_core::MidMeasureClef {
        offset: MeasureLength::from_beats(2.0).expect("length"),
        clef: Clef::Bass,
    });
    staff.measures.push(measure);
    let got = codes(&one_part(vec![staff]));
    for wanted in [
        "lilypond.export-unsupported-tablature",
        "lilypond.export-unsupported-direction",
        "lilypond.export-unsupported-technique",
    ] {
        assert!(got.iter().any(|c| c == wanted), "{wanted} in {got:?}");
    }
}
