use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct NoteExportOptions<'a> {
    pub(super) measure_ticks: u32,
    pub(super) auto_beam_unmarked_voices: bool,
    pub(super) spanner_index: &'a SpannerIndex<'a>,
}

pub(super) fn serialize_note(
    xml: &mut String,
    note: &Note,
    voice_number: u32,
    staff_number: usize,
    options: NoteExportOptions<'_>,
    score: &Score,
    address: &NoteAddr,
) {
    let NoteExportOptions {
        measure_ticks,
        auto_beam_unmarked_voices,
        spanner_index,
    } = options;
    let tab_lines = score
        .parts
        .get(address.part)
        .and_then(|part| part.staves.get(address.staff))
        .and_then(|staff| staff.tablature.as_ref())
        .map(|tab| tab.lines);
    let musicxml_tab_string = |string: u8| {
        score
            .parts
            .get(address.part)
            .and_then(|part| part.staves.get(address.staff))
            .and_then(|staff| staff.tablature.as_ref())
            .and_then(|tab| (string != 0 && string <= tab.lines).then_some(tab.lines + 1 - string))
            .unwrap_or(string)
    };
    let typed_spanners = spanner_index.at(address);
    // Direction spanners start before their first note and stop after their last one (after
    // its chord members), where MusicXML import reads them back.
    serialize_typed_direction_spanners(xml, score, typed_spanners, address, "start");
    let has_typed_endpoint =
        |kind: NotationSpannerKind| typed_spanners.iter().any(|spanner| spanner.kind == kind);

    let timed_pedal_here = |down| {
        score
            .parts
            .get(address.part)
            .and_then(|part| part.staves.get(address.staff))
            .and_then(|staff| staff.measures.get(address.measure))
            .and_then(|measure| {
                measure
                    .voices
                    .get(address.voice)
                    .map(|voice| (measure, voice))
            })
            .is_some_and(|(measure, voice)| {
                let onset: f64 = voice.iter().take(address.note).map(Note::beats).sum();
                measure
                    .timed_pedals
                    .iter()
                    .any(|pedal| pedal.down == down && (pedal.position_beats - onset).abs() < 1e-9)
            })
    };

    // Pedal start
    if note.pedal_start
        && !timed_pedal_here(true)
        && !has_typed_endpoint(NotationSpannerKind::Pedal)
    {
        xml.push_str("      <direction placement=\"below\">\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str("          <pedal type=\"start\" line=\"no\"/>\n");
        xml.push_str("        </direction-type>\n");
        xml.push_str("      </direction>\n");
    }

    // Ottava start
    if let Some(ok) = &note.ottava_start
        && !has_typed_endpoint(NotationSpannerKind::Ottava)
    {
        xml.push_str("      <direction placement=\"above\">\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str(&format!(
            "          <octave-shift type=\"{}\" size=\"{}\" number=\"1\"/>\n",
            ok.musicxml_type(),
            ok.musicxml_size()
        ));
        xml.push_str("        </direction-type>\n");
        xml.push_str("      </direction>\n");
    }

    // Chord symbol
    if let Some(cs) = &note.chord_symbol {
        let (root_step, root_alter) = split_note_name(&cs.root);
        xml.push_str("      <harmony");
        if let Some(placement) = &cs.placement {
            xml.push_str(&format!(" placement=\"{}\"", escape_xml(placement)));
        }
        xml.push_str(">\n");
        let written = cs.written.as_ref();
        if let Some(numeral) = written.and_then(|w| w.numeral.as_ref()) {
            xml.push_str("        <numeral>\n          <numeral-root");
            if let Some(text) = &numeral.text {
                xml.push_str(&format!(" text=\"{}\"", escape_xml(text)));
            }
            xml.push_str(&format!(">{}</numeral-root>\n", numeral.root));
            if numeral.alter != 0.0 {
                xml.push_str(&format!(
                    "          <numeral-alter>{}</numeral-alter>\n",
                    numeral.alter
                ));
            }
            if let Some(key) = &numeral.key {
                xml.push_str(&format!("          <numeral-key><numeral-fifths>{}</numeral-fifths><numeral-mode>{}</numeral-mode></numeral-key>\n", key.fifths, escape_xml(&key.mode)));
            }
            xml.push_str("        </numeral>\n");
        } else {
            xml.push_str("        <root>\n          <root-step");
            if let Some(text) = written.and_then(|w| w.root_text.as_ref()) {
                xml.push_str(&format!(" text=\"{}\"", escape_xml(text)));
            }
            xml.push_str(&format!(">{}</root-step>\n", escape_xml(root_step)));
            if root_alter != 0 {
                xml.push_str(&format!(
                    "          <root-alter>{}</root-alter>\n",
                    root_alter
                ));
            }
            xml.push_str("        </root>\n");
        }
        xml.push_str("        <kind");
        let kind_text = written
            .and_then(|w| w.kind_text.as_deref())
            .or(match cs.kind.as_str() {
                "major-add9" => Some("add9"),
                "minor-add9" => Some("madd9"),
                _ => None,
            });
        if let Some(text) = kind_text {
            xml.push_str(&format!(" text=\"{}\"", escape_xml(text)));
        }
        xml.push_str(&format!(
            ">{}</kind>\n",
            escape_xml(&musicxml_harmony_kind(&cs.kind))
        ));
        if let Some(inversion) = written.and_then(|w| w.inversion) {
            xml.push_str("        <inversion");
            if let Some(text) = written.and_then(|w| w.inversion_text.as_ref()) {
                xml.push_str(&format!(" text=\"{}\"", escape_xml(text)));
            }
            xml.push_str(&format!(">{inversion}</inversion>\n"));
        }
        if let Some(function) = &cs.harmony_function {
            xml.push_str(&format!(
                "        <function>{}</function>\n",
                escape_xml(function)
            ));
        }
        if let Some(bass) = &cs.bass {
            let (bass_step, bass_alter) = split_note_name(bass);
            xml.push_str("        <bass>\n");
            xml.push_str(&format!(
                "          <bass-step>{}</bass-step>\n",
                escape_xml(bass_step)
            ));
            if bass_alter != 0 {
                xml.push_str(&format!(
                    "          <bass-alter>{}</bass-alter>\n",
                    bass_alter
                ));
            }
            xml.push_str("        </bass>\n");
        }
        for degree in &cs.degrees {
            xml.push_str("        <degree>\n");
            xml.push_str(&format!(
                "          <degree-value>{}</degree-value>\n",
                degree.value
            ));
            // <degree-value>, <degree-alter> and <degree-type> are all required.
            xml.push_str(&format!(
                "          <degree-alter>{}</degree-alter>\n",
                degree.alter
            ));
            let kind = if degree.kind.is_empty() {
                if degree.alter != 0 { "alter" } else { "add" }
            } else {
                degree.kind.as_str()
            };
            xml.push_str(&format!(
                "          <degree-type>{}</degree-type>\n",
                escape_xml(kind)
            ));
            xml.push_str("        </degree>\n");
        }
        xml.push_str("      </harmony>\n");
    }

    // Dynamic
    if let Some(dyn_val) = &note.dynamic {
        xml.push_str(match note.dynamic_above {
            Some(true) => "      <direction placement=\"above\">\n",
            Some(false) => "      <direction placement=\"below\">\n",
            None => "      <direction>\n",
        });
        xml.push_str("        <direction-type>\n");
        xml.push_str(&format!(
            "          <dynamics><{}/></dynamics>\n",
            dyn_val.to_musicxml_str()
        ));
        xml.push_str("        </direction-type>\n");
        // The dynamic belongs to this note's staff (a cross-staff note's written staff).
        let staff = note
            .cross_staff
            .as_ref()
            .map_or(staff_number, |cross| cross.target_staff.saturating_add(1));
        xml.push_str(&format!("        <staff>{staff}</staff>\n"));
        xml.push_str("      </direction>\n");
    }

    // A hairpin belongs to this note's staff (a cross-staff note's written staff).
    let direction_staff = format!(
        "        <staff>{}</staff>\n",
        note.cross_staff
            .as_ref()
            .map_or(staff_number, |cross| cross.target_staff.saturating_add(1))
    );

    // Hairpin start
    if let Some(hp) = &note.hairpin_start
        && !has_typed_endpoint(NotationSpannerKind::HairpinCrescendo)
        && !has_typed_endpoint(NotationSpannerKind::HairpinDecrescendo)
    {
        let wedge_type = match hp {
            HairpinKind::Crescendo => "crescendo",
            HairpinKind::Decrescendo => "diminuendo",
        };
        let placement = match note.hairpin_above {
            Some(true) => " placement=\"above\"",
            Some(false) => " placement=\"below\"",
            None => "",
        };
        xml.push_str(&format!("      <direction{placement}>\n"));
        xml.push_str("        <direction-type>\n");
        xml.push_str(&format!("          <wedge type=\"{}\"/>\n", wedge_type));
        xml.push_str("        </direction-type>\n");
        xml.push_str(&direction_staff);
        xml.push_str("      </direction>\n");
    }

    let lone = score
        .parts
        .get(address.part)
        .and_then(|part| part.staves.get(address.staff))
        .and_then(|staff| staff.measures.get(address.measure))
        .and_then(|measure| measure.voices.get(address.voice))
        .is_some_and(|voice| voice.len() == 1);
    let (dur_ticks, duration_type, dot_count, is_measure_rest) =
        serialized_note_timing(note, measure_ticks, lone);

    let voice_notes = score
        .parts
        .get(address.part)
        .and_then(|part| part.staves.get(address.staff))
        .and_then(|staff| staff.measures.get(address.measure))
        .map(|measure| {
            (
                measure.voices.get(address.voice).map(Vec::as_slice),
                measure
                    .time_sig
                    .clone()
                    .unwrap_or_else(|| score.settings.time_signature.clone()),
            )
        });
    // Preserve authored beam states by default. Display exports may add beat grouping when
    // the whole voice is unmarked, for readers that do not auto-beam.
    let beam = voice_notes.as_ref().and_then(|(voice, time)| {
        let voice = (*voice)?;
        let state = if auto_beam_unmarked_voices
            && voice
                .iter()
                .all(|note| note.beam == BeamState::None && !note.explicit_unbeamed)
        {
            compute_beams(voice, time).get(address.note).copied()?
        } else {
            voice.get(address.note)?.beam
        };
        beam_value(state)
    });
    // Authored sub-beams go out only with the primary beam they belong to, and no deeper
    // than the written value has flags.
    let beam_levels = match note.duration {
        Duration::Sixteenth => 2,
        Duration::ThirtySecond => 3,
        Duration::SixtyFourth => 4,
        Duration::HundredTwentyEighth => 5,
        _ => 1,
    };
    let push_beams = |xml: &mut String| {
        let Some(primary) = beam else { return };
        xml.push_str(&format!("        <beam number=\"1\">{primary}</beam>\n"));
        for (number, state) in (2..=beam_levels).zip(&note.secondary_beams) {
            if let Some(value) = beam_value(*state) {
                xml.push_str(&format!(
                    "        <beam number=\"{number}\">{value}</beam>\n"
                ));
            }
        }
    };
    let tuplet_marks =
        voice_notes
            .as_ref()
            .and_then(|(voice, _)| *voice)
            .map_or((false, false), |voice| {
                crate::tuplet_groups(voice).iter().fold(
                    (false, false),
                    |(start, stop), &(first, last)| {
                        (start || first == address.note, stop || last == address.note)
                    },
                )
            });

    // Elements follow the MusicXML <note> content order: grace/cue, chord, pitch|rest, duration,
    // tie, instrument, voice, type, dot, time-modification, stem, notehead, staff, beam,
    // notations, lyric.
    let push_time_modification = |xml: &mut String| {
        if let Some(tuplet) = &note.tuplet {
            xml.push_str("        <time-modification>\n");
            xml.push_str(&format!(
                "          <actual-notes>{}</actual-notes>\n",
                tuplet.actual_notes
            ));
            xml.push_str(&format!(
                "          <normal-notes>{}</normal-notes>\n",
                tuplet.normal_notes
            ));
            xml.push_str("        </time-modification>\n");
        }
    };
    let staff_element = match &note.cross_staff {
        Some(cross) => format!(
            "        <staff>{}</staff>\n",
            cross.target_staff.saturating_add(1)
        ),
        None => format!("        <staff>{staff_number}</staff>\n"),
    };

    if note.is_rest {
        xml.push_str(&format!("      <note{}>\n", note_placement_attrs(note)));
        if note.is_cue {
            xml.push_str("        <cue/>\n");
        }
        let measure_attribute = if is_measure_rest {
            " measure=\"yes\""
        } else {
            ""
        };
        if let Some(display) = &note.rest_display {
            xml.push_str(&format!(
                "        <rest{measure_attribute}><display-step>{}</display-step><display-octave>{}</display-octave></rest>\n",
                display.step.to_char(),
                display.octave
            ));
        } else {
            xml.push_str(&format!("        <rest{measure_attribute}/>\n"));
        }
        let rest_ticks = if note.is_cue {
            cue_written_ticks(note).max(1)
        } else {
            dur_ticks
        };
        xml.push_str(&format!("        <duration>{}</duration>\n", rest_ticks));
        xml.push_str(&format!("        <voice>{voice_number}</voice>\n"));
        xml.push_str(&format!("        <type>{}</type>\n", duration_type));
        for _ in 0..dot_count {
            xml.push_str("        <dot/>\n");
        }
        push_time_modification(xml);
        xml.push_str(&staff_element);
        push_beams(xml);
        serialize_notations(xml, note, typed_spanners, address, tab_lines, tuplet_marks);
        xml.push_str("      </note>\n");
        if note.is_cue {
            xml.push_str(&format!(
                "      <backup><duration>{rest_ticks}</duration></backup>\n"
            ));
        }
    } else if let Some(pitch) = note.pitches.first() {
        let push_pitch = |xml: &mut String, pitch: &acorde_core::Pitch| {
            if note.is_unpitched {
                xml.push_str("        <unpitched>\n");
                xml.push_str(&format!(
                    "          <display-step>{}</display-step>\n",
                    pitch.step.to_char()
                ));
                xml.push_str(&format!(
                    "          <display-octave>{}</display-octave>\n",
                    pitch.octave
                ));
                xml.push_str("        </unpitched>\n");
            } else {
                xml.push_str("        <pitch>\n");
                xml.push_str(&format!(
                    "          <step>{}</step>\n",
                    pitch.step.to_char()
                ));
                if pitch.alter != 0 || pitch.microtone_cents != 0 {
                    let alter = pitch.alter as f32 + pitch.microtone_cents as f32 / 100.0;
                    xml.push_str(&format!("          <alter>{alter}</alter>\n"));
                }
                xml.push_str(&format!("          <octave>{}</octave>\n", pitch.octave));
                xml.push_str("        </pitch>\n");
            }
        };
        // Everything up to and including <staff>, shared by the principal note and chord members.
        let push_head = |xml: &mut String,
                         pitch: &acorde_core::Pitch,
                         pitch_index: usize,
                         chord_member: bool| {
            xml.push_str(&format!("      <note{}>\n", note_placement_attrs(note)));
            if note.is_grace {
                if note.grace_slash {
                    xml.push_str("        <grace slash=\"yes\"/>\n");
                } else {
                    xml.push_str("        <grace/>\n");
                }
            }
            if note.is_cue {
                xml.push_str("        <cue/>\n");
            }
            if chord_member {
                xml.push_str("        <chord/>\n");
            }
            push_pitch(xml, pitch);
            if note.is_cue && !note.is_grace {
                xml.push_str(&format!(
                    "        <duration>{}</duration>\n",
                    cue_written_ticks(note).max(1)
                ));
            } else if !note.is_grace {
                xml.push_str(&format!("        <duration>{}</duration>\n", dur_ticks));
            }
            // The cue variant of <note> has no <tie> (the <tied> notation still is written).
            if note.pitch_tie_end(pitch_index) && !note.is_cue {
                xml.push_str("        <tie type=\"stop\"/>\n");
            }
            if note.pitch_tie_start(pitch_index) && !note.is_cue {
                xml.push_str("        <tie type=\"start\"/>\n");
            }
            if let Some(instrument_id) = &note.instrument_id {
                xml.push_str(&format!(
                    "        <instrument id=\"{}\"/>\n",
                    escape_xml(instrument_id)
                ));
            }
            xml.push_str(&format!("        <voice>{voice_number}</voice>\n"));
            xml.push_str(&format!(
                "        <type>{}</type>\n",
                note.duration.to_musicxml_type()
            ));
            for _ in 0..note.dot_count {
                xml.push_str("        <dot/>\n");
            }
            if !note.is_unpitched {
                push_accidental(xml, pitch, note.accidental_display(pitch_index));
            }
            if !note.is_grace {
                push_time_modification(xml);
            }
            if let Some(up) = note.stem_up {
                xml.push_str(&format!(
                    "        <stem>{}</stem>\n",
                    if up { "up" } else { "down" }
                ));
            }
            let parenthesized = note.is_parenthesized(pitch_index);
            if note.note_head != NoteHead::Normal || parenthesized || note.notehead_name.is_some() {
                let nh_str = match note.note_head {
                    NoteHead::Diamond => "diamond",
                    NoteHead::X => "x",
                    NoteHead::Slash => "slash",
                    NoteHead::Cross => "cross",
                    NoteHead::Triangle => "triangle",
                    NoteHead::Normal => "normal",
                    _ => "normal",
                };
                let nh_str = match &note.notehead_name {
                    Some(name) if note.note_head == NoteHead::Normal => escape_xml(name),
                    _ => nh_str.into(),
                };
                let attrs = if parenthesized {
                    " parentheses=\"yes\""
                } else {
                    ""
                };
                xml.push_str(&format!("        <notehead{attrs}>{nh_str}</notehead>\n"));
            }
            xml.push_str(&staff_element);
        };
        push_head(xml, pitch, 0, false);
        push_beams(xml);
        serialize_notations(xml, note, typed_spanners, address, tab_lines, tuplet_marks);
        let verses = note.lyric.iter().map(|lyric| (1, lyric)).chain(
            note.additional_lyrics
                .iter()
                .map(|entry| (entry.verse, &entry.lyric)),
        );
        for (verse, lyric) in verses {
            let placement = match lyric.placement_above {
                Some(true) => " placement=\"above\"",
                Some(false) => " placement=\"below\"",
                None => "",
            };
            xml.push_str(&format!("        <lyric number=\"{verse}\"{placement}>\n"));
            xml.push_str(&format!(
                "          <syllabic>{}</syllabic>\n",
                escape_xml(&lyric.syllabic)
            ));
            // Syllables elided onto one note (joined by ‿) are written as text, elision, text.
            for (index, syllable) in lyric.text.split('\u{203F}').enumerate() {
                if index > 0 {
                    xml.push_str("          <elision>\u{203F}</elision>\n");
                }
                xml.push_str(&format!(
                    "          <text>{}</text>\n",
                    escape_xml(syllable)
                ));
            }
            if lyric.extend {
                xml.push_str("          <extend/>\n");
            }
            xml.push_str("        </lyric>\n");
        }
        xml.push_str("      </note>\n");

        // Additional chord pitches carry the chord's timing, ties and their own tab position.
        for (pitch_idx, extra) in note.pitches.iter().skip(1).enumerate() {
            push_head(xml, extra, pitch_idx + 1, true);
            let tab = note.tab_positions.get(pitch_idx + 1);
            let (tie_start, tie_end) = (
                note.pitch_tie_start(pitch_idx + 1),
                note.pitch_tie_end(pitch_idx + 1),
            );
            let fingering = note.pitch_fingering(pitch_idx + 1);
            let arpeggiated = note.pitch_arpeggiated(pitch_idx + 1);
            if tie_start || tie_end || tab.is_some() || fingering.is_some() || arpeggiated {
                xml.push_str("        <notations>\n");
                if tie_end {
                    xml.push_str("          <tied type=\"stop\"/>\n");
                }
                if tie_start {
                    xml.push_str("          <tied type=\"start\"/>\n");
                }
                if arpeggiated {
                    write_arpeggiate(xml, note);
                }
                if tab.is_some() || fingering.is_some() {
                    xml.push_str("          <technical>\n");
                    if let Some(fingering) = fingering {
                        xml.push_str(&format!("            <fingering>{fingering}</fingering>\n"));
                    }
                    if let Some(tab) = tab {
                        xml.push_str(&format!(
                            "            <string>{}</string>\n",
                            musicxml_tab_string(tab.string)
                        ));
                        xml.push_str(&format!("            <fret>{}</fret>\n", tab.fret));
                    }
                    xml.push_str("          </technical>\n");
                }
                xml.push_str("        </notations>\n");
            }
            xml.push_str("      </note>\n");
        }
        if note.is_cue && !note.is_grace {
            xml.push_str(&format!(
                "      <backup><duration>{}</duration></backup>\n",
                cue_written_ticks(note).max(1)
            ));
        }
    }

    serialize_typed_direction_spanners(xml, score, typed_spanners, address, "stop");

    // Pedal stop
    if note.pedal_end && !timed_pedal_here(false) && !has_typed_endpoint(NotationSpannerKind::Pedal)
    {
        xml.push_str("      <direction placement=\"below\">\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str("          <pedal type=\"stop\" line=\"no\"/>\n");
        xml.push_str("        </direction-type>\n");
        xml.push_str("      </direction>\n");
    }

    // Ottava stop
    if note.ottava_end && !has_typed_endpoint(NotationSpannerKind::Ottava) {
        xml.push_str("      <direction>\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str("          <octave-shift type=\"stop\" number=\"1\"/>\n");
        xml.push_str("        </direction-type>\n");
        xml.push_str("      </direction>\n");
    }

    // Hairpin stop
    if note.hairpin_end
        && !has_typed_endpoint(NotationSpannerKind::HairpinCrescendo)
        && !has_typed_endpoint(NotationSpannerKind::HairpinDecrescendo)
    {
        xml.push_str("      <direction placement=\"below\">\n");
        xml.push_str("        <direction-type>\n");
        xml.push_str("          <wedge type=\"stop\"/>\n");
        xml.push_str("        </direction-type>\n");
        xml.push_str(&direction_staff);
        xml.push_str("      </direction>\n");
    }
}

fn beam_value(state: BeamState) -> Option<&'static str> {
    match state {
        BeamState::Begin => Some("begin"),
        BeamState::Continue => Some("continue"),
        BeamState::End => Some("end"),
        BeamState::ForwardHook => Some("forward hook"),
        BeamState::BackwardHook => Some("backward hook"),
        _ => None,
    }
}

/// The typed spanners that start or end on each note, in score order, built once
/// so that writing a note does not search every spanner of the score.
pub(super) struct SpannerIndex<'a>(BTreeMap<[usize; 5], Vec<&'a NotationSpanner>>);

impl<'a> SpannerIndex<'a> {
    pub(super) fn new(score: &'a Score) -> Self {
        let key = |a: &NoteAddr| [a.part, a.staff, a.measure, a.voice, a.note];
        let mut map: BTreeMap<[usize; 5], Vec<&NotationSpanner>> = BTreeMap::new();
        for spanner in &score.spanners {
            map.entry(key(&spanner.start)).or_default().push(spanner);
            if spanner.end != spanner.start {
                map.entry(key(&spanner.end)).or_default().push(spanner);
            }
        }
        Self(map)
    }

    fn at(&self, a: &NoteAddr) -> &[&'a NotationSpanner] {
        self.0
            .get(&[a.part, a.staff, a.measure, a.voice, a.note])
            .map_or(&[], Vec::as_slice)
    }
}
