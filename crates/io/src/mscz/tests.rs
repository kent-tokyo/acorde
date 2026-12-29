use super::*;

fn simple_mscx(measures: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="3.02">
  <Score>
    <Part>
      <Staff id="1"/>
      <trackName>Piano</trackName>
      <Instrument>
        <Channel name="normal">
          <program value="0"/>
        </Channel>
      </Instrument>
    </Part>
    <Staff id="1">
      {}
    </Staff>
  </Score>
</museScore>"#,
        measures
    )
}

fn zipped_mscx(xml: &str) -> Vec<u8> {
    use std::io::Write;
    let cursor = std::io::Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(cursor);
    writer
        .start_file("score.mscx", zip::write::SimpleFileOptions::default())
        .expect("start MSCX entry");
    writer.write_all(xml.as_bytes()).expect("write MSCX entry");
    writer.finish().expect("finish MSCZ archive").into_inner()
}

#[test]
fn parse_mscx_empty_returns_err() {
    assert!(parse_mscx("").is_err());
}

#[test]
fn parse_mscz_empty_returns_err() {
    assert!(parse_mscz(&[]).is_err());
}

#[test]
fn parse_mscz_garbage_returns_err() {
    assert!(parse_mscz(b"not a zip file!!").is_err());
}

#[test]
fn parse_mscz_extracts_and_preserves_mscx_semantics() {
    let xml = simple_mscx(
        r#"<Measure number="1"><Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></Measure>"#,
    );
    let score = parse_mscz(&zipped_mscx(&xml)).expect("MSCZ parses");
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.pitches[0].to_midi_cents(), 6000);
    assert_eq!(note.duration, Duration::Quarter);
}

#[test]
fn mscx_excerpts_do_not_replace_or_duplicate_main_score() {
    let xml = r#"<museScore version="4.0"><Score>
          <Part><Staff id="1"/><trackName>Violin I</trackName></Part>
          <Staff id="1"><Measure number="1"><Chord><durationType>quarter</durationType>
            <Note><pitch>60</pitch><tpc>14</tpc></Note>
          </Chord></Measure></Staff>
          <Score>
            <Part><Staff id="1"/><trackName>Excerpt violin</trackName></Part>
            <Part><Staff id="2"/><trackName>Excerpt cello</trackName></Part>
            <Staff id="1"><Measure number="1"><Chord><durationType>quarter</durationType>
              <Note><pitch>bad</pitch><tpc>14</tpc></Note>
            </Chord></Measure></Staff>
            <Staff id="2"><Measure number="1"><Rest><durationType>whole</durationType>
            </Rest></Measure></Staff>
          </Score>
        </Score></museScore>"#;
    let score = parse_mscx(xml).expect("main MSCX score parses");
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.parts[0].name, "Violin I");
    assert_eq!(score.parts[0].staves.len(), 1);
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].pitches[0].to_midi_cents(), 6000);
    let diagnostics = loss_diagnostics(xml);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "mscx.unimported-excerpt");
}

#[test]
fn instrument_channel_prefers_arco_over_alternates_regardless_of_order() {
    let make = |channels: &str| {
        format!(
            r#"<museScore version="4.20"><Score>
          <Part id="1"><Staff id="1"/><trackName>Violin</trackName><Instrument id="violin">{channels}</Instrument></Part>
          <Staff id="1"><Measure><voice><Chord><durationType>quarter</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure></Staff></Score></museScore>"#
        )
    };
    let arco =
        r#"<Channel name="arco"><program value="40"/><midiChannel>2</midiChannel></Channel>"#;
    let pizz =
        r#"<Channel name="pizzicato"><program value="45"/><midiChannel>3</midiChannel></Channel>"#;
    let tremolo =
        r#"<Channel name="tremolo"><program value="44"/><midiChannel>4</midiChannel></Channel>"#;
    for channels in [
        format!("{arco}{pizz}{tremolo}"),
        format!("{tremolo}{pizz}{arco}"),
    ] {
        let score = parse_mscz(&zipped_mscx(&make(&channels))).unwrap();
        let events = acorde_core::to_playback_events(&score, &Default::default());
        assert_eq!(events[0].program, 40);
        assert_eq!(events[0].channel, 2);
    }
}

#[test]
fn absent_initial_key_signature_does_not_promote_later_change() {
    let xml = simple_mscx(
        r#"<Measure><voice><Rest><durationType>whole</durationType></Rest></voice></Measure>
            <Measure><voice><KeySig><concertKey>3</concertKey><mode>major</mode></KeySig>
            <Rest><durationType>whole</durationType></Rest></voice></Measure>"#,
    );
    let score = parse_mscz(&zipped_mscx(&xml)).unwrap();
    assert_eq!(score.settings.key_signature.fifths, 0);
    assert_eq!(
        score.parts[0].staves[0].measures[1]
            .key_sig
            .as_ref()
            .unwrap()
            .fifths,
        3
    );
}

#[test]
fn parse_mscx_single_note_c4() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <KeySig><accidental>0</accidental></KeySig>
        <TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
        <Clef><concertClefType>G</concertClefType></Clef>
        <Chord>
          <durationType>quarter</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    assert_eq!(score.parts.len(), 1);
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes.len(), 1);
    assert!(!notes[0].is_rest);
    assert_eq!(notes[0].pitches[0].step, Step::C);
    assert_eq!(notes[0].pitches[0].alter, 0);
    assert_eq!(notes[0].duration, Duration::Quarter);
}

#[test]
fn parse_mscx_preserves_authored_measure_numbers() {
    let xml = simple_mscx(
        r#"
      <Measure number="7">
        <Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
      </Measure>
      <Measure number="9">
        <Chord><durationType>quarter</durationType><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).expect("numbered MSCX parses");
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(
        measures
            .iter()
            .map(|measure| measure.number)
            .collect::<Vec<_>>(),
        [7, 9]
    );
}

#[test]
fn tpc_c_equals_step_c() {
    // tpc=14 → C
    let p = tpc_midi_to_pitch(14, 60);
    assert_eq!(p.step, Step::C);
    assert_eq!(p.alter, 0);
}

#[test]
fn tpc_d_equals_step_d() {
    // tpc=16 → D, midi=62
    let p = tpc_midi_to_pitch(16, 62);
    assert_eq!(p.step, Step::D);
    assert_eq!(p.alter, 0);
}

#[test]
fn tpc_fsharp_correct() {
    // tpc=20 → F#, midi=66
    let p = tpc_midi_to_pitch(20, 66);
    assert_eq!(p.step, Step::F);
    assert_eq!(p.alter, 1);
}

#[test]
fn tpc_bflat_correct() {
    // tpc=12 → Bb, midi=70
    let p = tpc_midi_to_pitch(12, 70);
    assert_eq!(p.step, Step::B);
    assert_eq!(p.alter, -1);
}

#[test]
fn parse_mscx_rest() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Rest><durationType>quarter</durationType></Rest>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes.len(), 1);
    assert!(notes[0].is_rest);
    assert_eq!(notes[0].duration, Duration::Quarter);
}

#[test]
fn parse_mscx_dotted_note() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord>
          <durationType>quarter</durationType>
          <dots>1</dots>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes[0].dot_count, 1);
}

#[test]
fn parse_mscx_key_signature() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <KeySig><accidental>2</accidental></KeySig>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let ks = score.parts[0].staves[0].measures[0]
        .key_sig
        .as_ref()
        .unwrap();
    assert_eq!(ks.fifths, 2);
}

#[test]
fn parse_mscx_time_signature() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <TimeSig><sigN>3</sigN><sigD>4</sigD></TimeSig>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let ts = score.parts[0].staves[0].measures[0]
        .time_sig
        .as_ref()
        .unwrap();
    assert_eq!(ts.numerator, 3);
    assert_eq!(ts.denominator, 4);
}

#[test]
fn parse_mscx_tablature_staff_and_note_position() {
    let xml = simple_mscx(
        r#"
      <StaffType group="tab">
        <lines>6</lines>
        <StringData>
          <string>40</string><string>45</string><string>50</string>
          <string>55</string><string>59</string><string>64</string>
        </StringData>
      </StaffType>
      <Measure number="1">
        <Chord>
          <durationType>quarter</durationType>
          <Note><pitch>64</pitch><tpc>14</tpc><string>1</string><fret>3</fret><Fingering>2</Fingering><Bend/></Note>
        </Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let staff = &score.parts[0].staves[0];
    assert_eq!(
        staff.tablature,
        Some(TablatureConfig {
            lines: 6,
            tuning_midi: vec![40, 45, 50, 55, 59, 64],
            capo: 0,
        })
    );
    let note = &staff.measures[0].voices[0][0];
    assert_eq!(note.tab_position, Some(TabPosition { string: 1, fret: 3 }));
    assert_eq!(note.tab_positions, vec![TabPosition { string: 1, fret: 3 }]);
    assert_eq!(note.fingering, Some(2));
    assert_eq!(note.guitar_technique, Some(GuitarTechnique::Bend));
}

#[test]
fn mscx_standard_staff_type_lines_roundtrip_without_tablature() {
    let xml = simple_mscx(
        r#"
      <StaffType group="pitched"><lines>1</lines></StaffType>
      <Measure number="1"><Rest><durationType>whole</durationType></Rest></Measure>"#,
    );
    let score = parse_mscx(&xml).expect("MSCX parses");
    let staff = &score.parts[0].staves[0];
    assert_eq!(staff.presentation.lines, 1);
    assert_eq!(staff.presentation.kind, StaffKind::Standard);
    assert!(staff.tablature.is_none());

    let serialized = serialize_mscx(&score).expect("MSCX serializes");
    assert!(serialized.contains("<StaffType group=\"pitched\"><lines>1</lines>"));
    let restored = parse_mscx(&serialized).expect("serialized MSCX parses");
    let restored_staff = &restored.parts[0].staves[0];
    assert_eq!(restored_staff.presentation.lines, 1);
    assert_eq!(restored_staff.presentation.kind, StaffKind::Standard);
    assert!(restored_staff.tablature.is_none());
}

#[test]
fn parse_mscx_two_measures() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord>
          <durationType>quarter</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
        </Chord>
      </Measure>
      <Measure number="2">
        <Rest><durationType>quarter</durationType></Rest>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    assert_eq!(score.parts[0].staves[0].measures.len(), 2);
}

#[test]
fn parse_mscx_voice_2() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord>
          <voice>2</voice>
          <durationType>quarter</durationType>
          <Note><pitch>64</pitch><tpc>18</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let m = &score.parts[0].staves[0].measures[0];
    assert!(m.voices[0].is_empty());
    assert_eq!(m.voices[1].len(), 1);
}

#[test]
fn parse_mscx_tempo() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Tempo>
          <tempo>2</tempo>
          <text>&#x266a; = 120</text>
        </Tempo>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    assert_eq!(score.settings.tempo_bpm, 120);
}

#[test]
fn parse_mscx_chord_multiple_pitches() {
    // A Chord element with two Note children → one acorde Note with two pitches
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord>
          <durationType>quarter</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
          <Note><pitch>64</pitch><tpc>18</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].pitches.len(), 2);
}

#[test]
fn parse_mscx_quarter_accidentals_preserves_microtone() {
    let xml = r#"
        <museScore version="4.0"><Score><Staff id="1"><Measure number="1">
          <Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc>
            <Accidental><subtype>quarter-sharp</subtype></Accidental></Note></Chord>
        </Measure></Staff></Score></museScore>
        "#;
    let score = parse_mscx(xml).expect("MSCX parses");
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0].pitches[0].microtone_cents,
        50
    );
}

#[test]
fn mscx_transposing_instrument_keeps_written_pitch_and_concert_pitch() {
    // MuseScore 4: a B-flat clarinet in concert C major, written in D major.
    let xml = r#"
        <museScore version="4.20"><Score>
          <Part><Staff id="1"/><trackName>Clarinet</trackName>
            <Instrument><transposeDiatonic>-1</transposeDiatonic><transposeChromatic>-2</transposeChromatic></Instrument>
          </Part>
          <Staff id="1"><Measure><voice>
            <KeySig><concertKey>0</concertKey><actualKey>2</actualKey></KeySig>
            <TimeSig><sigN>1</sigN><sigD>4</sigD></TimeSig>
            <Chord><durationType>quarter</durationType><Note><pitch>72</pitch><tpc>14</tpc><tpc2>16</tpc2></Note></Chord>
          </voice></Measure></Staff>
        </Score></museScore>"#;
    let check = |score: &Score| {
        let staff = &score.parts[0].staves[0];
        assert_eq!(staff.transpose_semitones, -2);
        let pitch = &staff.measures[0].voices[0][0].pitches[0];
        assert_eq!(
            (pitch.step.clone(), pitch.octave, pitch.alter),
            (Step::D, 5, 0)
        );
        let key = staff.measures[0]
            .key_sig
            .as_ref()
            .map_or(score.settings.key_signature.fifths, |key| key.fifths);
        assert_eq!(key, 2);
    };
    let score = parse_mscx(xml).expect("parses");
    check(&score);
    let written = crate::mscz::serialize::serialize_mscx(&score).expect("serializes");
    assert!(written.contains("<transposeChromatic>-2</transposeChromatic>"));
    assert!(written.contains("<pitch>72</pitch><tpc>14</tpc><tpc2>16</tpc2>"));
    check(&parse_mscx(&written).expect("reparses"));
}

#[test]
fn mscx_multi_measure_rests_round_trip_as_the_style_setting() {
    let mut score = Score::default();
    let staff = &mut score.parts[0].staves[0];
    staff.measures[0].voices[0] = vec![Note::new(Pitch::new(Step::C, 5), Duration::Whole)];
    staff.measures[1].multi_rest_count = Some(3);
    let written = crate::mscz::serialize::serialize_mscx(&score).expect("serializes");
    assert!(written.contains("<createMultiMeasureRests>1</createMultiMeasureRests>"));
    let back = parse_mscx(&written).expect("reparses");
    let counts: Vec<Option<u8>> = back.parts[0].staves[0]
        .measures
        .iter()
        .map(|measure| measure.multi_rest_count)
        .collect();
    assert_eq!(counts, vec![None, Some(3), None, None]);
    // Without the setting MuseScore draws every bar.
    let plain =
        parse_mscx(&written.replace("<createMultiMeasureRests>1</createMultiMeasureRests>", ""))
            .expect("parses");
    assert!(
        plain.parts[0].staves[0]
            .measures
            .iter()
            .all(|measure| measure.multi_rest_count.is_none())
    );
}

#[test]
fn mscx_trill_lines_and_glissandos_round_trip() {
    let mut score = Score::default();
    let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
    *voice = (0..4)
        .map(|step| {
            Note::new(
                Pitch::new([Step::C, Step::D, Step::E, Step::F][step].clone(), 5),
                Duration::Quarter,
            )
        })
        .collect();
    voice[0].trill_line_start = true;
    voice[0].articulations.push(Articulation::Trill);
    voice[2].trill_line_end = true;
    voice[1].glissando_start = true;
    voice[3].glissando_end = true;
    let written = crate::mscz::serialize::serialize_mscx(&score).expect("serializes");
    assert!(written.contains(r#"<Spanner type="Trill"><Trill><subtype>trill</subtype>"#));
    assert!(!written.contains("ornamentTrill"));
    let back = parse_mscx(&written).expect("reparses");
    let voice = &back.parts[0].staves[0].measures[0].voices[0];
    assert!(voice[0].trill_line_start);
    assert!(voice[0].articulations.contains(&Articulation::Trill));
    assert!(voice[2].trill_line_end);
    assert!(!voice[1].trill_line_end && !voice[3].trill_line_end);
    assert!(voice[1].glissando_start && voice[3].glissando_end);
    assert!(!voice[0].glissando_start && !voice[2].glissando_end);
    assert!(written.contains(r#"<Spanner type="Glissando"><Glissando>"#));
    assert!(
        loss_diagnostics(&written).is_empty()
            || loss_diagnostics(&written)
                .iter()
                .all(|d| !d.code.contains("Glissando"))
    );
}

#[test]
fn mscx_rehearsal_marks_navigation_and_breaths_round_trip() {
    let xml = r#"
        <museScore version="3.02"><Score>
          <Part><Staff id="1"/><trackName>Flute</trackName></Part>
          <Staff id="1">
            <Measure><voice>
              <TimeSig><sigN>1</sigN><sigD>4</sigD></TimeSig>
              <RehearsalMark><text>A</text></RehearsalMark>
              <Expression><text>dolce</text></Expression>
              <SystemText><text>Swing</text></SystemText>
              <Marker><style>Repeat Text Left</style><text><sym>segno</sym></text><label>segno</label></Marker>
              <Chord><durationType>quarter</durationType><Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>
              <Breath><symbol>breathMarkComma</symbol></Breath>
            </voice></Measure>
            <Measure><voice>
              <Jump><text>D.S. al Coda</text><jumpTo>segno</jumpTo><playUntil>coda</playUntil><continueAt>codab</continueAt></Jump>
              <Chord><durationType>quarter</durationType><Note><pitch>74</pitch><tpc>16</tpc></Note></Chord>
              <Breath><symbol>caesura</symbol></Breath>
            </voice></Measure>
          </Staff>
        </Score></museScore>"#;
    let check = |score: &Score| {
        let measures = &score.parts[0].staves[0].measures;
        assert_eq!(measures[0].rehearsal.as_deref(), Some("A"));
        let texts: Vec<(&TextStyle, &str)> = measures[0]
            .texts
            .iter()
            .map(|text| (&text.style, text.text.as_str()))
            .collect();
        assert!(
            texts.contains(&(&TextStyle::Expression, "dolce")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|(_, text)| *text == "Swing"), "{texts:?}");
        assert_eq!(measures[0].navigation.as_deref(), Some("Segno"));
        assert_eq!(measures[1].navigation.as_deref(), Some("DalSegnoAlCoda"));
        assert!(
            measures[0].voices[0][0]
                .articulations
                .contains(&Articulation::BreathMark)
        );
        assert!(
            measures[1].voices[0][0]
                .articulations
                .contains(&Articulation::Caesura)
        );
    };
    let score = parse_mscx(xml).expect("parses");
    check(&score);
    let written = crate::mscz::serialize::serialize_mscx(&score).expect("serializes");
    check(&parse_mscx(&written).expect("reparses"));
}

#[test]
fn mscx_requested_accidentals_round_trip() {
    let xml = r#"
        <Score><Staff id="1"><Measure number="1">
          <Chord><durationType>half</durationType>
            <Note><pitch>60</pitch><tpc>14</tpc>
              <Accidental><role>1</role><subtype>accidentalNatural</subtype></Accidental>
            </Note>
            <Note><pitch>66</pitch><tpc>20</tpc>
              <Accidental><bracket>1</bracket><role>1</role><subtype>accidentalSharp</subtype></Accidental>
            </Note>
          </Chord>
          <Chord><durationType>half</durationType><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>
        </Measure></Staff></Score>
        "#;
    let check = |score: &Score| {
        let voice = &score.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(
            voice[0].accidental_display(0),
            AccidentalDisplay::Cautionary
        );
        assert_eq!(
            voice[0].accidental_display(1),
            AccidentalDisplay::Parenthesized
        );
        assert!(voice[1].pitch_accidentals.is_empty());
    };
    let score = parse_mscx(xml).expect("parses");
    check(&score);
    let written = crate::mscz::serialize::serialize_mscx(&score).expect("serializes");
    assert!(written.contains("<bracket>1</bracket><role>1</role><subtype>accidentalSharp"));
    check(&parse_mscx(&written).expect("reparses"));
    let losses = loss_diagnostics(xml);
    assert!(
        losses.iter().all(|d| d.code == "mscx.unreferenced-staff"),
        "{losses:?}"
    );
}

#[test]
fn mscx_unknown_accidental_subtype_is_source_diagnosed() {
    let xml = r#"
        <Score><Staff id="1"><Measure number="1">
          <Chord><durationType>quarter</durationType>
            <Note><pitch>60</pitch><tpc>14</tpc>
              <Accidental><subtype>three-quarter-sharp</subtype></Accidental>
            </Note>
          </Chord>
        </Measure></Staff></Score>
        "#;
    let diagnostics = loss_diagnostics(xml);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mscx.unsupported-accidental-subtype"
            && diagnostic.preserved_value.as_deref() == Some("three-quarter-sharp")
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/Accidental/subtype"))
    }));
}

#[test]
fn parse_mscx_tuplet_range_preserves_ratio() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Tuplet>
          <normalNotes>2</normalNotes>
          <actualNotes>3</actualNotes>
          <baseNote>eighth</baseNote>
        </Tuplet>
        <Chord><durationType>eighth</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
        <Chord><durationType>eighth</durationType><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>
        <Chord><durationType>eighth</durationType><Note><pitch>64</pitch><tpc>18</tpc></Note></Chord>
        <endTuplet/>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX tuplet parses");
    assert!(report.diagnostics.is_empty());
    let voice = &report.score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice.len(), 3);
    assert!(voice.iter().all(|note| {
        note.tuplet
            == Some(TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            })
    }));
}

#[test]
fn parse_mscx_grace_note_preserves_slash() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord>
          <durationType>eighth</durationType>
          <acciaccatura/>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX grace parses");
    assert!(report.diagnostics.is_empty());
    let note = &report.score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(note.is_grace);
    assert!(note.grace_slash);
}

/// A pretty-printer may put a line break inside an empty element (`<acciaccatura>
/// </acciaccatura>`); those marks read as they do written `<acciaccatura/>`.
#[test]
fn empty_marks_with_whitespace_inside_read_like_self_closing_ones() {
    let compact = r#"<museScore version="4.70"><Score><Part id="1"><Staff id="1"/><Instrument id="violin"><Channel name="arco"><program value="40"/></Channel><Channel name="pizzicato"><program value="45"/></Channel></Instrument></Part><Staff id="1"><Measure><voice><StaffText><channelSwitch voice="0" name="pizzicato"/><offset x="-1.5" y="2.25"/><text>pizz.</text></StaffText><Chord><durationType>eighth</durationType><acciaccatura/><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord><Chord><durationType>eighth</durationType><appoggiatura/><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord><Chord><durationType>whole</durationType><Note><pitch>64</pitch><tpc>18</tpc></Note></Chord></voice></Measure></Staff></Score></museScore>"#;
    let padded = compact
        .replace(
            r#"<channelSwitch voice="0" name="pizzicato"/>"#,
            "<channelSwitch voice=\"0\" name=\"pizzicato\">\n</channelSwitch>",
        )
        .replace(
            r#"<offset x="-1.5" y="2.25"/>"#,
            "<offset x=\"-1.5\" y=\"2.25\">\n</offset>",
        )
        .replace("<acciaccatura/>", "<acciaccatura>\n</acciaccatura>")
        .replace("<appoggiatura/>", "<appoggiatura>\n</appoggiatura>");
    assert_ne!(compact, padded);
    for (label, xml) in [("compact", compact), ("padded", padded.as_str())] {
        let score = parse_mscx(xml).unwrap_or_else(|e| panic!("{label}: {e}"));
        let measure = &score.parts[0].staves[0].measures[0];
        let notes = &measure.voices[0];
        assert!(notes[0].is_grace && notes[0].grace_slash, "{label}");
        assert!(notes[1].is_grace && !notes[1].grace_slash, "{label}");
        assert!(!notes[2].is_grace, "{label}");
        assert_eq!(measure.texts[0].offset_x, Some(-1.5), "{label}");
        assert_eq!(measure.texts[0].offset_y, Some(2.25), "{label}");
        let switches = &measure.channel_switches;
        assert_eq!(switches.len(), 1, "{label}");
        assert_eq!(switches[0].channel_name, "pizzicato", "{label}");
    }
}

// ── Feature J: Repeat barlines + Volta ───────────────────────────────────

#[test]
fn parse_mscx_repeat_start() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <startRepeat/>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>
      <Measure number="2"><Rest><durationType>whole</durationType></Rest></Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let m = &score.parts[0].staves[0].measures[0];
    assert_eq!(m.barline_left, Barline::RepeatStart);
    assert_eq!(m.barline_right, Barline::Normal);
}

#[test]
fn parse_mscx_repeat_end() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <endRepeat>2</endRepeat>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let m = &score.parts[0].staves[0].measures[0];
    assert_eq!(m.barline_right, Barline::RepeatEnd);
    assert_eq!(m.barline_left, Barline::Normal);
}

#[test]
fn parse_mscx_volta() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Spanner type="Volta">
          <Volta>
            <endHookType>1</endHookType>
            <beginText>1.</beginText>
          </Volta>
        </Spanner>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let m = &score.parts[0].staves[0].measures[0];
    let volta = m.volta.as_ref().unwrap();
    assert_eq!(volta.number, 1);
    assert_eq!(volta.kind, "begin_end");
}

#[test]
fn volta_end_location_distinguishes_current_and_previous_measure() {
    let xml = simple_mscx(
        r#"
      <Measure number="1"><voice>
        <Spanner type="Volta"><Volta><endings>1</endings></Volta>
          <next><location><measures>1</measures></location></next></Spanner>
        <Rest><durationType>whole</durationType></Rest>
      </voice></Measure>
      <Measure number="2"><voice>
        <Spanner type="Volta"><Volta><endings>2</endings></Volta>
          <next><location><fractions>1/2</fractions></location></next></Spanner>
        <Spanner type="Volta"><prev><location><measures>-1</measures></location></prev></Spanner>
        <Rest><durationType>whole</durationType></Rest>
        <Spanner type="Volta"><prev><location><fractions>-1/2</fractions></location></prev></Spanner>
      </voice></Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let measures = &score.parts[0].staves[0].measures;
    assert_eq!(measures[0].volta.as_ref().unwrap().kind, "begin_end");
    assert_eq!(measures[1].volta.as_ref().unwrap().kind, "begin_end");
    assert_eq!(measures[0].volta.as_ref().unwrap().number, 1);
    assert_eq!(measures[1].volta.as_ref().unwrap().number, 2);
}

// ── Feature K: Dynamic + Lyric ────────────────────────────────────────────

#[test]
fn parse_mscx_dynamic() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Dynamic><subtype>p</subtype><velocity>49</velocity></Dynamic>
        <Chord>
          <durationType>quarter</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes[0].dynamic, Some(Dynamic::P));
}

#[test]
fn parse_mscx_lyric() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord>
          <durationType>quarter</durationType>
          <Lyrics>
            <text>hel</text>
            <syllabic>begin</syllabic>
          </Lyrics>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    let lyric = notes[0].lyric.as_ref().unwrap();
    assert_eq!(lyric.text, "hel");
    assert_eq!(lyric.syllabic, "begin");
}

#[test]
fn parse_mscx_structured_figured_bass_items_in_order() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <FiguredBass>
          <FiguredBassItem><digit>6</digit></FiguredBassItem>
          <FiguredBassItem><digit>4</digit></FiguredBassItem>
        </FiguredBass>
        <Chord>
          <durationType>whole</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).expect("MSCX figured bass parses");
    let measure = &score.parts[0].staves[0].measures[0];
    assert_eq!(
        measure
            .figured_bass
            .iter()
            .map(|figure| figure.number.as_str())
            .collect::<Vec<_>>(),
        vec!["6", "4"]
    );
    assert_eq!(
        measure.texts,
        vec![StyledText::new(TextStyle::FiguredBass, "6 4".to_string())]
    );
    assert!(loss_diagnostics(&xml).is_empty());
}

#[test]
fn parse_mscx_figured_bass_modifiers_preserves_model_and_display() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <FiguredBass>
          <FiguredBassItem><prefix>4</prefix><digit>6</digit><suffix>2</suffix></FiguredBassItem>
        </FiguredBass>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).expect("MSCX figured bass parses");
    let measure = &score.parts[0].staves[0].measures[0];
    assert_eq!(
        measure.figured_bass,
        vec![{
            let mut value = FiguredBassFigure::default();
            value.number = "6".to_string();
            value.prefix = Some("sharp".to_string());
            value.suffix = Some("flat".to_string());
            value
        }]
    );
    assert_eq!(measure.texts[0].text, "#6b");
    assert!(loss_diagnostics(&xml).is_empty());
}

#[test]
fn mscx_figured_bass_unmodeled_property_is_source_located() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <FiguredBass>
          <FiguredBassItem><digit>6</digit><unknownProperty>1</unknownProperty></FiguredBassItem>
        </FiguredBass>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let diagnostics = loss_diagnostics(&xml);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].code,
        "mscx.unsupported-figured-bass-property"
    );
    assert_eq!(
        diagnostics[0].source_location.as_deref(),
        Some("/museScore/Score/Staff/Measure/FiguredBass")
    );
}

#[test]
fn mscx_figured_bass_invalid_value_is_source_located() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <FiguredBass>
          <FiguredBassItem><digit>0</digit><prefix>99</prefix></FiguredBassItem>
        </FiguredBass>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let diagnostics = loss_diagnostics(&xml);
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(diagnostics[0].code, "mscx.invalid-figured-bass-digit");
    assert_eq!(diagnostics[1].code, "mscx.invalid-figured-bass-modifier");
    assert_eq!(
        diagnostics[0].source_location.as_deref(),
        Some("/museScore/Score/Staff/Measure/FiguredBass/FiguredBassItem/digit")
    );
}

#[test]
fn mscx_invalid_numeric_fields_are_source_located() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <KeySig><accidental>bad</accidental></KeySig>
        <TimeSig><sigN>bad</sigN><sigD>bad</sigD></TimeSig>
        <Tempo><tempo>bad</tempo></Tempo>
        <Chord><durationType>quarter</durationType>
          <Note><pitch>bad</pitch><tpc>bad</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let diagnostics = loss_diagnostics(&xml);
    let codes = diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        codes,
        vec![
            "mscx.invalid-key-signature",
            "mscx.invalid-time-signature",
            "mscx.invalid-time-signature",
            "mscx.invalid-tempo",
            "mscx.invalid-pitch",
            "mscx.invalid-tpc",
        ]
    );
    assert!(diagnostics.iter().all(|diagnostic| {
        diagnostic.source_location.is_some() && diagnostic.preserved_value.as_deref() == Some("bad")
    }));
}

#[test]
fn mscx_figured_bass_continuation_line_preserves_extender() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <FiguredBass>
          <FiguredBassItem><digit>6</digit><continuationLine>1</continuationLine></FiguredBassItem>
        </FiguredBass>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX continuation line parses");
    assert!(report.diagnostics.is_empty());
    assert!(report.score.parts[0].staves[0].measures[0].figured_bass[0].extender);
}

#[test]
fn mscz_time_symbols_preserve_meter_and_round_trip() {
    for (subtype, numerator, denominator, expected) in [
        ("<subtype>1</subtype>", 4, 4, Some(TimeSymbol::Common)),
        ("<subtype>2</subtype>", 2, 2, Some(TimeSymbol::Cut)),
        ("", 4, 4, None),
        ("<subtype>1</subtype>", 3, 4, None),
    ] {
        let xml = simple_mscx(&format!(
            "<Measure><voice><TimeSig>{subtype}<sigN>{numerator}</sigN><sigD>{denominator}</sigD></TimeSig><Rest><durationType>whole</durationType></Rest></voice></Measure><Measure><voice><Rest><durationType>whole</durationType></Rest></voice></Measure>"
        ));
        let score = parse_mscz(&zipped_mscx(&xml)).unwrap();
        let measures = &score.parts[0].staves[0].measures;
        assert_eq!(measures[0].time_symbol, expected);
        assert_eq!(measures[0].time_sig.as_ref().unwrap().numerator, numerator);
        assert_eq!(
            measures[0].time_sig.as_ref().unwrap().denominator,
            denominator
        );
        assert_eq!(measures[1].time_symbol, None);
        let restored = parse_mscz(&serialize::serialize_mscz(&score).unwrap()).unwrap();
        assert_eq!(
            restored.parts[0].staves[0].measures[0].time_symbol,
            expected
        );
    }
}

#[test]
fn mscx_chord_ornaments_support_known_subtypes() {
    for (name, expected) in [
        ("ornamentTrill", Articulation::Trill),
        ("ornamentMordent", Articulation::Mordent),
        ("ornamentShortTrill", Articulation::InvertedMordent),
        ("ornamentMordentInverted", Articulation::InvertedMordent),
        ("ornamentTurn", Articulation::Turn),
        ("ornamentTurnInverted", Articulation::InvertedTurn),
    ] {
        let xml = simple_mscx(&format!(
            "<Measure number=\"1\"><Chord><durationType>quarter</durationType><Ornament><subtype>{name}</subtype></Ornament><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></Measure>"
        ));
        let score = parse_mscx(&xml).unwrap();
        assert!(
            score.parts[0].staves[0].measures[0].voices[0][0]
                .articulations
                .contains(&expected),
            "{name}"
        );
    }
}

#[test]
fn mscx_unknown_ornament_is_reported() {
    let xml = simple_mscx(
        "<Measure number=\"1\"><Chord><durationType>quarter</durationType><Ornament><subtype>ornamentUnsupported</subtype></Ornament><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></Measure>",
    );
    let report = crate::parse_mscx_with_report(&xml).unwrap();
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mscx.unsupported-ornament-subtype"
            && diagnostic.preserved_value.as_deref() == Some("ornamentUnsupported")
    }));
}

// ── Feature L: Slur ──────────────────────────────────────────────────────

#[test]
fn parse_mscx_slur_start() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord>
          <durationType>quarter</durationType>
          <Spanner type="Slur">
            <Slur/>
            <next><location><measures>0</measures></location></next>
          </Spanner>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(notes[0].slur_start);
}

#[test]
fn mscx_report_marks_unsupported_notation() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Harmony/>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX report parses");
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(
        report.diagnostics[0].code,
        "mscx.unsupported-element.Harmony"
    );
    assert_eq!(
        report.diagnostics[0].source_location.as_deref(),
        Some("/museScore/Score/Staff/Measure/Harmony")
    );
}

#[test]
fn mscx_report_marks_unknown_notehead_and_stem_values() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord><durationType>quarter</durationType><stemDirection>sideways</stemDirection>
          <BeamMode>diagonal</BeamMode>
          <Note><pitch>60</pitch><tpc>14</tpc><head>hexagon</head></Note>
        </Chord>
      </Measure>"#,
    );
    let diagnostics = loss_diagnostics(&xml);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mscx.unsupported-notehead"
            && diagnostic.preserved_value.as_deref() == Some("hexagon")
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mscx.unsupported-stem-direction"
            && diagnostic.preserved_value.as_deref() == Some("sideways")
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mscx.unsupported-beam-mode"
            && diagnostic.preserved_value.as_deref() == Some("diagonal")
    }));
}

#[test]
fn parse_mscx_standalone_beam_applies_stem_to_previous_group() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord><BeamMode>begin</BeamMode><durationType>eighth</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
        <Chord><BeamMode>end</BeamMode><durationType>eighth</durationType>
          <Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>
        <Beam><StemDirection>down</StemDirection><Fragment><y1>1</y1><y2>2</y2></Fragment></Beam>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX beam parses");
    let notes = &report.score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes.len(), 2);
    assert!(notes.iter().all(|note| note.stem_up == Some(false)));
    assert!(report.diagnostics.is_empty());
}

#[test]
fn parse_mscx_closes_beam_with_omitted_terminal_mode() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord><BeamMode>begin</BeamMode><durationType>eighth</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
        <Chord><BeamMode>mid</BeamMode><durationType>eighth</durationType><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>
        <Chord><BeamMode>mid</BeamMode><durationType>eighth</durationType><Note><pitch>64</pitch><tpc>18</tpc></Note></Chord>
        <Chord><durationType>eighth</durationType><Note><pitch>65</pitch><tpc>13</tpc></Note></Chord>
      </Measure>"#,
    );

    let score = parse_mscx(&xml).expect("MSCX parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(
        notes.iter().map(|note| note.beam).collect::<Vec<_>>(),
        vec![
            BeamState::Begin,
            BeamState::Continue,
            BeamState::Continue,
            BeamState::End,
        ]
    );

    let serialized = serialize_mscx(&score).expect("MSCX serializes");
    let reparsed = parse_mscx(&serialized).expect("MSCX reparses");
    assert_eq!(
        reparsed.parts[0].staves[0].measures[0].voices[0]
            .iter()
            .map(|note| note.beam)
            .collect::<Vec<_>>(),
        notes.iter().map(|note| note.beam).collect::<Vec<_>>(),
    );
}

#[test]
fn mscx_unbeamed_instruction_survives_roundtrip() {
    let xml = simple_mscx(
        r#"<Measure number="1">
                <Chord><BeamMode>no</BeamMode><durationType>eighth</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
                <Chord><durationType>eighth</durationType><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>
            </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert!(notes[0].explicit_unbeamed);
    assert!(!notes[1].explicit_unbeamed);
    let xml = serialize_mscx(&score).unwrap();
    assert!(xml.contains("<BeamMode>no</BeamMode>"));
    let reparsed = parse_mscx(&xml).unwrap();
    assert!(reparsed.parts[0].staves[0].measures[0].voices[0][0].explicit_unbeamed);
}

#[test]
fn mscx_explicit_no_ends_open_group_before_unbeamed_note() {
    let xml = simple_mscx(
        r#"<Measure number="1">
                <Chord><BeamMode>begin</BeamMode><durationType>eighth</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
                <Chord><BeamMode>mid</BeamMode><durationType>eighth</durationType><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>
                <Chord><BeamMode>no</BeamMode><durationType>eighth</durationType><Note><pitch>64</pitch><tpc>18</tpc></Note></Chord>
            </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(notes[0].beam, BeamState::Begin);
    assert_eq!(notes[1].beam, BeamState::End);
    assert_eq!(notes[2].beam, BeamState::None);
    assert!(notes[2].explicit_unbeamed);
}

#[test]
fn parse_mscx_closes_terminal_continue_before_longer_note() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord><BeamMode>begin</BeamMode><durationType>eighth</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
        <Chord><BeamMode>continue</BeamMode><durationType>eighth</durationType><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>
        <Chord><durationType>quarter</durationType><Note><pitch>64</pitch><tpc>18</tpc></Note></Chord>
      </Measure>"#,
    );

    let score = parse_mscx(&xml).expect("MSCX parses");
    let notes = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(
        notes.iter().map(|note| note.beam).collect::<Vec<_>>(),
        vec![BeamState::Begin, BeamState::End, BeamState::None]
    );
}

#[test]
fn mscx_harmony_attributes_are_source_located() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Harmony class="roman"><name>C</name></Harmony>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let diagnostics = loss_diagnostics(&xml);
    let diagnostic = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "mscx.unsupported-attribute.Harmony.class")
        .expect("Harmony attribute is diagnosed");
    assert_eq!(
        diagnostic.source_location.as_deref(),
        Some("/museScore/Score/Staff/Measure/Harmony/@class")
    );
    assert_eq!(diagnostic.preserved_value.as_deref(), Some("roman"));
}

#[test]
fn mscx_invalid_tablature_values_are_source_located() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord><Note><pitch>64</pitch><string>zero</string><fret>999</fret></Note></Chord>
      </Measure>"#,
    );
    let diagnostics = loss_diagnostics(&xml);
    let position_diagnostics = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "mscx.invalid-tablature-position")
        .collect::<Vec<_>>();
    assert_eq!(position_diagnostics.len(), 2);
    assert!(position_diagnostics.iter().all(|diagnostic| {
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/Note/string") || path.ends_with("/Note/fret"))
            && diagnostic.preserved_value.is_some()
    }));
}

#[test]
fn mscx_numeric_tablature_string_outside_staff_lines_is_source_located() {
    let xml = simple_mscx(
        r#"
      <StaffType group="tab"><lines>6</lines><StringData>
        <string>40</string><string>45</string><string>50</string><string>55</string><string>59</string><string>64</string>
      </StringData></StaffType>
      <Measure number="1">
        <Chord><Note><pitch>64</pitch><string>7</string><fret>3</fret></Note></Chord>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX tab report parses");
    let diagnostic = report
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "mscx.invalid-tablature-string")
        .expect("out-of-range numeric string is diagnosed");
    assert!(
        diagnostic
            .source_location
            .as_deref()
            .is_some_and(|path| path.ends_with("/tab-position/1"))
    );
    assert_eq!(diagnostic.preserved_value.as_deref(), Some("7"));
}

#[test]
fn mscx_preserves_multiple_fingering_candidates() {
    let xml = r#"<museScore><Score><Staff><Measure><Chord><Note><pitch>64</pitch><Fingering>1</Fingering><Fingering>2</Fingering></Note></Chord></Measure></Staff></Score></museScore>"#;
    let score = parse_mscx(xml).expect("MSCX multiple fingering parses");
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.fingering, Some(1));
    assert_eq!(note.fingerings, vec![1, 2]);
    assert!(
        loss_diagnostics(xml)
            .iter()
            .all(|diagnostic| { diagnostic.code != "mscx.unsupported-detail.multiple-fingering" })
    );
}

#[test]
fn mscx_report_marks_staff_without_part_ownership() {
    let xml = r#"<museScore><Score><Part><Staff id="1"/></Part><Staff id="1"/><Staff id="2"/></Score></museScore>"#;
    let diagnostics = loss_diagnostics(xml);
    let diagnostic = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "mscx.unreferenced-staff")
        .expect("orphan staff loss is reported");
    assert_eq!(
        diagnostic.source_location.as_deref(),
        Some("/museScore/Score/Staff")
    );
    assert_eq!(diagnostic.preserved_value.as_deref(), Some("2"));
}

#[test]
fn mscx_part_bracket_maps_to_staff_group() {
    let xml = r#"<museScore><Score><Part><Staff id="1"/><Staff id="2"/><bracket type="1" span="2"/><barLineSpan>1</barLineSpan></Part><Staff id="1"><Measure><Rest><durationType>whole</durationType></Rest></Measure></Staff><Staff id="2"><Measure><Rest><durationType>whole</durationType></Rest></Measure></Staff></Score></museScore>"#;
    let score = parse_mscx(xml).expect("MSCX staff bracket parses");
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.parts[0].staves.len(), 2);
    assert_eq!(score.parts[0].staff_groups.len(), 1);
    let group = &score.parts[0].staff_groups[0];
    assert_eq!((group.first_staff, group.last_staff), (0, 1));
    assert_eq!(group.symbol, PartGroupSymbol::Brace);
    assert!(group.barlines_connect);
}

#[test]
fn parse_mscx_harmony_name_preserves_display_label() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Harmony><name>Cmaj7</name></Harmony>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX harmony parses");
    assert!(report.diagnostics.is_empty());
    let measure = &report.score.parts[0].staves[0].measures[0];
    assert_eq!(measure.texts.len(), 1);
    assert_eq!(measure.texts[0].style, TextStyle::ChordSymbol);
    assert_eq!(measure.texts[0].text, "Cmaj7");
}

#[test]
fn mscx_harmony_common_min_quality_is_structured() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Harmony><harmonyInfo><name>min7</name><root>14</root></harmonyInfo></Harmony>
        <Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX min7 harmony parses");
    assert!(report.diagnostics.is_empty());
    let chord = report.score.parts[0].staves[0].measures[0].voices[0][0]
        .chord_symbol
        .as_ref()
        .expect("harmony attaches to note");
    assert_eq!(chord.root, "C");
    assert_eq!(chord.kind, "minor-seventh");
}

#[test]
fn parse_mscx_structured_harmony_root_attaches_to_following_chord() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Harmony><harmonyInfo><name>7add#9b5no3</name><root>17</root><function>D</function><placement>below</placement></harmonyInfo></Harmony>
        <Chord><durationType>whole</durationType><Note><pitch>57</pitch><tpc>17</tpc></Note></Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).expect("MSCX structured harmony parses");
    let note = &score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(
        note.chord_symbol,
        Some({
            let mut value = ChordSymbol::default();
            value.root = "A".to_string();
            value.kind = "dominant".to_string();
            value.placement = Some("below".to_string());
            value.harmony_function = Some("D".to_string());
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
}

#[test]
fn empty_mscx_harmony_function_is_source_located() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Harmony><harmonyInfo><name>7</name><root>14</root><function></function></harmonyInfo></Harmony>
        <Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("empty function parses");
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mscx.invalid-harmony-function"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/function"))
    }));
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .as_ref()
            .and_then(|chord| chord.harmony_function.as_deref()),
        None
    );
}

/// A Harmony with neither a name nor a root, or with a child outside the display-label
/// subset, is reported at the Harmony, and an out-of-range MIDI channel at its field.
#[test]
fn structured_harmony_and_bad_midi_channels_are_source_located() {
    for harmony in [
        "<Harmony><harmonyInfo><placement>below</placement></harmonyInfo></Harmony>",
        "<Harmony><harmonyInfo><name>7</name><root>14</root><play>0</play></harmonyInfo></Harmony>",
    ] {
        let xml = simple_mscx(&format!(
            r#"<Measure number="1">{harmony}<Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></Measure>"#
        ));
        let report = crate::parse_mscx_with_report(&xml).expect("structured Harmony parses");
        let harmony_paths: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == "mscx.unsupported-element.Harmony")
            .filter_map(|diagnostic| diagnostic.source_location.as_deref())
            .collect();
        assert_eq!(harmony_paths.len(), 1, "{harmony}");
        assert!(
            harmony_paths[0].ends_with("/Measure/Harmony"),
            "{harmony_paths:?}"
        );
    }
    for channel in ["16", "x"] {
        let xml = simple_mscx(
                r#"<Measure number="1"><Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></Measure>"#,
            )
            .replace(
                r#"<program value="0"/>"#,
                &format!(r#"<program value="0"/><midiChannel>{channel}</midiChannel>"#),
            );
        let report = crate::parse_mscx_with_report(&xml).expect("bad channel parses");
        let diagnostic = report
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "mscx.invalid-midi-channel")
            .unwrap_or_else(|| panic!("channel {channel} reported"));
        assert_eq!(diagnostic.preserved_value.as_deref(), Some(channel));
        assert!(
            diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/Channel/midiChannel"))
        );
    }
}

#[test]
fn self_closing_mscx_harmony_function_is_source_located() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Harmony><harmonyInfo><name>7</name><root>14</root><function/></harmonyInfo></Harmony>
        <Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("self-closing function parses");
    assert!(report.diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "mscx.invalid-harmony-function"
            && diagnostic
                .source_location
                .as_deref()
                .is_some_and(|path| path.ends_with("/function"))
    }));
}

#[test]
fn parse_mscx_harmony_base_preserves_slash_bass() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Harmony><harmonyInfo><name>7</name><root>14</root><base>19</base></harmonyInfo></Harmony>
        <Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).expect("MSCX slash harmony parses");
    assert_eq!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .as_ref()
            .and_then(|chord| chord.bass.as_deref()),
        Some("B")
    );
}

#[test]
fn parse_mscx_harmony_rejects_unbounded_tpc_without_allocating() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Harmony><harmonyInfo><name>7</name><root>2147483647</root></harmonyInfo></Harmony>
        <Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).expect("bounded invalid Harmony parses as a loss");
    assert!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .chord_symbol
            .is_none()
    );
    let diagnostic = loss_diagnostics(&xml)
        .into_iter()
        .find(|diagnostic| diagnostic.code == "mscx.invalid-harmony-tpc")
        .expect("invalid Harmony TPC is source-located");
    assert_eq!(diagnostic.preserved_value.as_deref(), Some("2147483647"));
}

#[test]
fn parse_mscx_text_preserves_typed_display_text() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Text><style>Expression</style><text>dolce</text></Text>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX text parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        report.score.parts[0].staves[0].measures[0].texts,
        vec![acorde_core::StyledText::new(
            TextStyle::Expression,
            "dolce".to_string()
        )]
    );
}

#[test]
fn parse_mscx_staff_text_preserves_offsets() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <StaffText><offset x="-1.5" y="2.25"/><text>Chorus</text></StaffText>
        <Rest><durationType>whole</durationType></Rest>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX staff text parses");
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.score.parts[0].staves[0].measures[0].texts[0], {
        let mut value = StyledText::new(TextStyle::Generic, "Chorus".to_string());
        value.offset_x = Some(-1.5);
        value.offset_y = Some(2.25);
        value
    });
}

#[test]
fn parse_mscx_arpeggio_preserves_direction() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord>
          <Arpeggio><subtype>Down</subtype></Arpeggio>
          <durationType>quarter</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
          <Note><pitch>64</pitch><tpc>18</tpc></Note>
        </Chord>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX arpeggio parses");
    assert!(report.diagnostics.is_empty());
    let note = &report.score.parts[0].staves[0].measures[0].voices[0][0];
    assert_eq!(note.arpeggiate, Some(false));
}

#[test]
fn parse_mscx_tremolo_preserves_speed_level() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <Chord>
          <durationType>quarter</durationType>
          <Note><pitch>60</pitch><tpc>14</tpc></Note>
          <Tremolo><subtype>c32</subtype></Tremolo>
        </Chord>
      </Measure>"#,
    );
    let report = crate::parse_mscx_with_report(&xml).expect("MSCX tremolo parses");
    assert!(report.diagnostics.is_empty());
    let note = &report.score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(note.articulations.contains(&Articulation::Tremolo(3)));
}

// ── Feature M: MuseScore 4.x voice wrapper ────────────────────────────────

#[test]
fn parse_mscx_4x_voice_wrapper() {
    let xml = simple_mscx(
        r#"
      <Measure number="1">
        <voice>
          <Chord>
            <durationType>quarter</durationType>
            <Note><pitch>60</pitch><tpc>14</tpc></Note>
          </Chord>
        </voice>
        <voice>
          <Chord>
            <durationType>quarter</durationType>
            <Note><pitch>64</pitch><tpc>18</tpc></Note>
          </Chord>
        </voice>
      </Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let m = &score.parts[0].staves[0].measures[0];
    assert_eq!(m.voices[0].len(), 1, "voice 0 should have 1 note");
    assert_eq!(m.voices[1].len(), 1, "voice 1 should have 1 note");
    assert_eq!(m.voices[0][0].pitches[0].step, Step::C);
    assert_eq!(m.voices[1][0].pitches[0].step, Step::E);
}

#[test]
fn voice_level_location_preserves_gap_without_visible_rest() {
    let xml = simple_mscx(
        r#"<Measure number="1"><voice><Rest><durationType>whole</durationType></Rest></voice><voice>
          <Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
          <location><fractions>1/4</fractions></location>
          <Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
          </voice></Measure>"#,
    );
    let score = parse_mscz(&zipped_mscx(&xml)).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[1];
    assert_eq!(voice.len(), 3);
    assert!(voice[1].is_rest && voice[1].hidden);
    assert_eq!(voice[1].beats(), 1.0);
    let events = acorde_core::to_playback_events(&score, &Default::default());
    assert_eq!(
        events.iter().map(|e| e.time_beats).collect::<Vec<_>>(),
        vec![0.0, 2.0]
    );
}

#[test]
fn voice_location_ignores_spanner_offsets_and_preserves_fractional_gaps() {
    let xml = simple_mscx(
        r#"<Measure number="1"><voice>
          <Spanner type="Slur"><next><location><fractions>1/2</fractions></location></next></Spanner>
          <location><fractions>1/12</fractions></location>
          <Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
          </voice></Measure>"#,
    );
    let score = parse_mscx(&xml).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice.len(), 2);
    assert!(voice[0].hidden && voice[0].is_rest);
    assert!((voice[0].beats() - 1.0 / 3.0).abs() < 1e-9);
    let bad = xml.replace("1/12", "-1/12");
    assert!(parse_mscx(&bad).is_err());
}

/// A voice's cursor location must be a fraction of a whole note; anything else would put
/// the following notes at a guessed time, so the file is rejected and says why.
/// MuseScore stores a figured-bass prefix or suffix as a number; each one reads to its
/// MusicXML name and displays as the sign a figure shows.
#[test]
fn figured_bass_modifier_codes_read_to_their_names_and_signs() {
    let expected = [
        ("1", "double-flat", "bb"),
        ("2", "flat", "b"),
        ("3", "natural", "\u{266e}"),
        ("4", "sharp", "#"),
        ("5", "double-sharp", "##"),
        ("6", "cross", "x"),
        ("7", "backslash", "\\"),
        ("8", "slash", "/"),
    ];
    for (code, name, sign) in expected {
        let modifier = mscx_figured_bass_modifier(code);
        assert_eq!(modifier.as_deref(), Some(name), "{code}");
        assert_eq!(
            mscx_figured_bass_display_modifier(modifier.as_deref()),
            sign
        );
    }
    for code in ["0", "9", "x"] {
        assert_eq!(mscx_figured_bass_modifier(code), None, "{code}");
    }
    assert_eq!(mscx_figured_bass_display_modifier(None), "");
}

/// Each MuseScore duration and clef name reads to the model's nearest value; names the
/// model has no value for fall back to a quarter note and a treble clef.
#[test]
fn duration_and_clef_names_map_to_the_model() {
    for (name, duration) in [
        ("whole", Duration::Whole),
        ("half", Duration::Half),
        ("eighth", Duration::Eighth),
        ("16th", Duration::Sixteenth),
        ("32nd", Duration::ThirtySecond),
        ("64th", Duration::SixtyFourth),
        ("128th", Duration::HundredTwentyEighth),
        ("1024th", Duration::HundredTwentyEighth),
        ("longa", Duration::Longa),
        ("breve", Duration::Breve),
        ("measure", Duration::Whole),
        ("unknown", Duration::Quarter),
    ] {
        assert_eq!(mscz_duration_type(name), duration, "{name}");
    }
    for (name, clef) in [
        ("G8vb", Clef::Treble8vb),
        ("G8va", Clef::Treble8va),
        ("F8vb", Clef::Bass8vb),
        ("F8va", Clef::Bass8va),
        ("G15ma", Clef::Treble),
        ("F_C", Clef::Bass),
        ("C1", Clef::Soprano),
        ("C2", Clef::MezzoSoprano),
        ("C3", Clef::Alto),
        ("C4", Clef::Tenor),
        ("C5", Clef::Baritone),
        ("F_B", Clef::Baritone),
        ("TAB", Clef::Treble),
        ("PERC", Clef::Percussion),
        ("unknown", Clef::Treble),
    ] {
        assert_eq!(mscz_clef_type(name), clef, "{name}");
    }
}

/// A tremolo subtype names its speed (`r8`, `c16`, ...); a buzz roll has no beams.
#[test]
fn tremolo_subtypes_give_their_beam_count() {
    for (subtype, level) in [
        ("buzzRoll", 0),
        ("r8", 1),
        ("c8", 1),
        ("r16", 2),
        ("C32", 3),
        ("r64", 4),
        ("unknown", 1),
    ] {
        assert_eq!(mscx_tremolo_level(subtype), level, "{subtype}");
    }
}

#[test]
fn a_voice_location_without_a_denominator_counts_whole_notes() {
    let note = "<Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc>\
                </Note></Chord>";
    let read = |fraction: &str| {
        let location = format!("<location><fractions>{fraction}</fractions></location>");
        let xml = simple_mscx(&format!(
            "<Measure number=\"1\"><voice>{note}{location}{note}</voice></Measure>"
        ));
        parse_mscx(&xml).expect("score").parts[0].staves[0].measures[0]
            .voices
            .clone()
    };
    let lengths = |fraction: &str| read(fraction).map(|voice| voice.len());
    assert_eq!(lengths("0"), lengths("0/1"));
    assert_eq!(lengths("1"), lengths("1/1"));
    assert_eq!(lengths("-1"), lengths("-1/1"));
}

#[test]
fn malformed_voice_locations_are_rejected_with_their_defect() {
    for (fraction, message) in [
        ("whole", "invalid MSCX voice location fraction"),
        ("a/4", "unsupported MSCX voice location offset"),
        ("1/b", "invalid MSCX voice location denominator"),
        ("1/0", "invalid MSCX voice location denominator"),
    ] {
        let xml = simple_mscx(&format!(
            "<Measure number=\"1\"><voice><location><fractions>{fraction}</fractions></location>\
                 <Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc>\
                 </Note></Chord></voice></Measure>"
        ));
        let error = parse_mscx(&xml).unwrap_err().to_string();
        assert!(error.contains(message), "{fraction}: {error}");
    }
}

#[test]
fn backward_direction_locations_can_advance_without_reaching_the_note_cursor() {
    let xml = simple_mscx(
        r#"<Measure><voice>
            <Rest><durationType>whole</durationType></Rest>
            <location><fractions>-7/8</fractions></location>
            <Clef><concertClefType>F</concertClefType></Clef>
            <location><fractions>3/8</fractions></location>
            <Clef><concertClefType>G</concertClefType></Clef>
            </voice></Measure>
            <Measure><voice><Chord><durationType>quarter</durationType>
            <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>"#,
    );
    let score = parse_mscz(&zipped_mscx(&xml)).unwrap();
    let voice = &score.parts[0].staves[0].measures[0].voices[0];
    assert_eq!(voice.len(), 1, "directions must not insert rhythmic rests");
    assert!(voice[0].is_rest);
    assert_eq!(voice[0].beats(), 4.0);
    let events = acorde_core::to_playback_events(&score, &Default::default());
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].time_beats, 4.0);
    let report = crate::parse_mscx_with_report(&xml).unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.code == "mscx.unsupported-voice-location" }),
        "the existing direction-position loss must remain explicit"
    );
}

#[test]
fn a_chord_or_rest_behind_its_voice_keeps_its_onset_in_a_free_voice() {
    for (element, is_rest) in [
        (
            "<Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>",
            false,
        ),
        ("<Rest><durationType>quarter</durationType></Rest>", true),
    ] {
        // Half rest, back to beat 1 (a quarter behind the voice's end): the
        // event overlaps the rest and is read at beat 1 in another voice.
        let xml = simple_mscx(&format!(
            "<Measure><voice><Rest><durationType>half</durationType></Rest>\
                 <location><fractions>-1/2</fractions></location>\
                 <location><fractions>1/4</fractions></location>{element}</voice>\
                 <voice><Chord><durationType>half</durationType><Note><pitch>48</pitch><tpc>14</tpc></Note></Chord></voice></Measure>"
        ));
        let score = parse_mscx(&xml).unwrap();
        let voices = &score.parts[0].staves[0].measures[0].voices;
        assert_eq!(voices[0].len(), 1, "the voice keeps only its own rest");
        assert_eq!(
            voices[1].len(),
            1,
            "a later voice of the bar is not displaced"
        );
        assert_eq!(voices[1][0].pitches[0].to_midi(), 48);
        let moved = &voices[3];
        assert_eq!(moved.len(), 2);
        assert!(moved[0].is_rest && moved[0].hidden);
        assert_eq!(moved[0].beats(), 1.0);
        assert_eq!(moved[1].is_rest, is_rest);
        assert_eq!(moved[1].beats(), 1.0);

        // Back in step with the voice: the event follows in the same voice.
        let returned = xml.replace(
            element,
            &format!("<location><fractions>1/4</fractions></location>{element}"),
        );
        let score = parse_mscx(&returned).unwrap();
        let voice = &score.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(voice.len(), 2);
        assert_eq!(voice.iter().map(Note::beats).sum::<f64>(), 3.0);

        // Past the voice's end: a hidden gap, as a forward location gives.
        let overshoot =
            returned.replace("<fractions>1/4</fractions>", "<fractions>3/4</fractions>");
        let score = parse_mscx(&overshoot).unwrap();
        let voice = &score.parts[0].staves[0].measures[0].voices[0];
        // Both forward steps move on: back a half and forward three quarters
        // leaves a quarter gap, and the second step another three quarters.
        assert_eq!(voice.iter().map(Note::beats).sum::<f64>(), 7.0);
        assert_eq!(voice.last().unwrap().is_rest, is_rest);
    }
}

#[test]
fn tuplet_rounding_behind_the_voice_is_not_an_overlap() {
    let xml = simple_mscx(
        "<Measure><voice><Rest><durationType>half</durationType></Rest>\
             <location><fractions>-1/5760</fractions></location>\
             <Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>\
             </voice></Measure>",
    );
    let score = parse_mscx(&xml).unwrap();
    let voices = &score.parts[0].staves[0].measures[0].voices;
    assert_eq!(voices[0].len(), 2);
    assert!(voices[1..].iter().all(Vec::is_empty));
}

#[test]
fn overlapping_events_beyond_four_voices_are_left_out() {
    let chord = "<location><fractions>-1/4</fractions></location>\
                     <Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>";
    let xml = simple_mscx(&format!(
        "<Measure><voice><Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>{}</voice></Measure>",
        chord.repeat(4)
    ));
    let score = parse_mscx(&xml).unwrap();
    let voices = &score.parts[0].staves[0].measures[0].voices;
    assert_eq!(voices.iter().map(Vec::len).sum::<usize>(), 4);
}

#[test]
fn idless_part_staff_defaults_follow_actual_staff_order() {
    let source = |idless: bool| {
        let declaration_id = |id: usize| {
            if idless && id != 4 {
                String::new()
            } else {
                format!("id=\"{id}\"")
            }
        };
        let actual_staves = (1..=5)
                .map(|id| {
                    let clef = if id == 3 {
                        "<Clef><concertClefType>G</concertClefType></Clef>"
                    } else {
                        ""
                    };
                    format!(
                        "<Staff id=\"{id}\"><Measure><voice>{clef}<Chord><durationType>whole</durationType><Note><pitch>{}</pitch><tpc>14</tpc></Note></Chord></voice></Measure></Staff>",
                        60 + id
                    )
                })
                .collect::<String>();
        format!(
            r#"<museScore version="4.70"><Score>
                  <Part><Staff {}><StaffType group="pitched"/><defaultClef>G</defaultClef></Staff><Staff {}><StaffType group="pitched"/></Staff><Instrument><trackName>Grand</trackName><clef staff="2">F</clef></Instrument></Part>
                  <Part><Staff {}><StaffType group="pitched"/><defaultClef>F</defaultClef></Staff><Instrument><trackName>Solo</trackName><transposeChromatic>2</transposeChromatic></Instrument></Part>
                  <Part><Staff {}><StaffType group="pitched"/><defaultClef>G</defaultClef></Staff><Staff {}><StaffType group="pitched"/><defaultClef>C3</defaultClef></Staff><Instrument><trackName>Mixed</trackName></Instrument></Part>
                  {actual_staves}</Score></museScore>"#,
            declaration_id(1),
            declaration_id(2),
            declaration_id(3),
            declaration_id(4),
            declaration_id(5),
        )
    };
    let expected = parse_mscz(&zipped_mscx(&source(false))).expect("explicit IDs parse");
    let actual = parse_mscz(&zipped_mscx(&source(true))).expect("idless parts parse");
    let clefs = |score: &Score| {
        score
            .parts
            .iter()
            .map(|part| {
                part.staves
                    .iter()
                    .map(|staff| staff.clef.clone())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    let expected_clefs = vec![
        vec![Clef::Treble, Clef::Bass],
        vec![Clef::Treble],
        vec![Clef::Treble, Clef::Alto],
    ];
    assert_eq!(clefs(&expected), expected_clefs);
    assert_eq!(clefs(&actual), expected_clefs);
    assert_eq!(expected.parts[1].staves[0].transpose_semitones, 2);
    assert_eq!(actual.parts[1].staves[0].transpose_semitones, 2);
    let playback = |score: &Score| {
        acorde_core::to_playback_events(score, &acorde_core::PlaybackOptions::default())
    };
    assert_eq!(playback(&actual), playback(&expected));
}

#[test]
fn self_closing_empty_voice_keeps_following_tied_voice_slot_and_playback() {
    let explicit = simple_mscx(
        r#"
      <Measure number="1">
        <voice><Rest><durationType>quarter</durationType></Rest></voice>
        <voice></voice>
        <voice><Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc><Spanner type="Tie"><next/></Spanner></Note></Chord></voice>
      </Measure>
      <Measure number="2">
        <voice><Rest><durationType>quarter</durationType></Rest></voice>
        <voice></voice>
        <voice><Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc><Spanner type="Tie"><prev/></Spanner></Note></Chord></voice>
      </Measure>"#,
    );
    let self_closing = explicit.replace("<voice></voice>", "<voice/>");
    let expected = parse_mscz(&zipped_mscx(&explicit)).expect("explicit empty voices parse");
    let actual = parse_mscz(&zipped_mscx(&self_closing)).expect("self-closing empty voices parse");
    for score in [&expected, &actual] {
        for measure in &score.parts[0].staves[0].measures {
            assert_eq!(
                std::array::from_fn(|slot| measure.voices[slot].len()),
                [1, 0, 1, 0]
            );
        }
    }
    let expected_notes = &expected.parts[0].staves[0].measures;
    let actual_notes = &actual.parts[0].staves[0].measures;
    assert!(expected_notes[0].voices[2][0].tie_start);
    assert!(expected_notes[1].voices[2][0].tie_end);
    assert_eq!(
        expected_notes[0].voices[2][0].tie_start,
        actual_notes[0].voices[2][0].tie_start
    );
    assert_eq!(
        expected_notes[1].voices[2][0].tie_end,
        actual_notes[1].voices[2][0].tie_end
    );
    let options = acorde_core::PlaybackOptions::default();
    let expected_events = acorde_core::to_playback_events(&expected, &options);
    assert_eq!(expected_events.len(), 1, "the tie must keep one attack");
    assert_eq!(
        expected_events,
        acorde_core::to_playback_events(&actual, &options)
    );
}

#[test]
fn archive_paths_reject_traversal_and_backslashes() {
    assert!(validate_archive_entry_path("../score.mscx").is_err());
    assert!(validate_archive_entry_path(r"folder\..\score.mscx").is_err());
    assert!(validate_archive_entry_path("/absolute/score.mscx").is_err());
    assert!(validate_archive_entry_path("score.mscx").is_ok());
}

#[test]
fn mscx_of_an_old_musescore_swaps_its_mordent_names() {
    let measure = "<Measure number=\"1\"><Chord><durationType>quarter</durationType><Articulation><subtype>ornamentMordent</subtype></Articulation><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></Measure>";
    let old =
        simple_mscx(measure).replace("<Score>", "<programVersion>3.2.3</programVersion><Score>");
    let score = parse_mscx(&old).unwrap();
    assert!(
        score.parts[0].staves[0].measures[0].voices[0][0]
            .articulations
            .contains(&Articulation::InvertedMordent)
    );
}

#[test]
fn mscx_volta_without_a_hook_stays_open_ended() {
    let measure = "<Measure><voice><Spanner type=\"Volta\"><Volta><beginText>2.</beginText><endings>2</endings></Volta><next><location><measures>1</measures></location></next></Spanner><Rest><durationType>measure</durationType></Rest></voice></Measure><Measure><voice><Spanner type=\"Volta\"><prev><location><measures>-1</measures></location></prev></Spanner><Rest><durationType>measure</durationType></Rest></voice></Measure>";
    let score = parse_mscx(&simple_mscx(measure)).unwrap();
    assert!(score.parts[0].staves[0].measures[0].volta_discontinue);
    let again = parse_mscx(&serialize_mscx(&score).unwrap()).unwrap();
    assert!(again.parts[0].staves[0].measures[0].volta_discontinue);
}

#[test]
fn mscx_multi_measure_rest_is_not_an_extra_bar() {
    let rest = "<Rest><durationType>measure</durationType></Rest>";
    let measures = format!(
        "<Measure number=\"1\">{rest}</Measure><Measure number=\"1\" len=\"8/4\"><multiMeasureRest>2</multiMeasureRest>{rest}</Measure><Measure number=\"2\">{rest}</Measure>"
    );
    let score = parse_mscx(&simple_mscx(&measures)).unwrap();
    let bars = &score.parts[0].staves[0].measures;
    assert_eq!(bars.len(), 2);
    assert_eq!(bars[1].number, 2);
}

#[test]
fn mscx_string_number_fingerings_are_string_numbers() {
    let xml = r#"<museScore version="4.50"><Score><Staff id="1"><Measure><voice><Chord><durationType>whole</durationType><Note><Fingering><style>string_number</style><text>3</text></Fingering><pitch>60</pitch><tpc>14</tpc></Note><Note><Fingering><text>4</text></Fingering><pitch>64</pitch><tpc>18</tpc></Note></Chord></voice></Measure></Staff></Score></museScore>"#;
    let score = parse_mscx(xml).expect("string number parses");
    let note = |score: &Score| score.parts[0].staves[0].measures[0].voices[0][0].clone();
    assert_eq!(note(&score).string_number, Some(3));
    assert_eq!(note(&score).fingerings, vec![4]);
    let again = parse_mscx(&serialize_mscx(&score).expect("writes")).expect("reads back");
    assert_eq!(note(&again).string_number, Some(3));
    assert_eq!(note(&again).pitch_fingerings, vec![None, Some(4)]);
}
