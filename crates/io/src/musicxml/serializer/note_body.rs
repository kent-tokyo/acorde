use super::*;

/// What the note's own elements need besides the note.
pub(super) struct NoteParts<'a> {
    pub(super) note: &'a Note,
    pub(super) voice_number: u32,
    pub(super) staff_element: String,
    pub(super) dur_ticks: u32,
    pub(super) duration_type: &'a str,
    pub(super) dot_count: u8,
    pub(super) is_measure_rest: bool,
    pub(super) beam: Option<&'static str>,
    pub(super) tuplet_marks: (bool, bool),
    pub(super) typed_spanners: &'a [&'a NotationSpanner],
    pub(super) address: &'a NoteAddr,
    pub(super) tab_lines: Option<u8>,
}

impl NoteParts<'_> {
    fn push_beams(&self, xml: &mut String) {
        let note = self.note;
        // Authored sub-beams go out only with the primary beam they belong to, and no deeper
        // than the written value has flags.
        let beam_levels = match note.duration {
            Duration::Sixteenth => 2,
            Duration::ThirtySecond => 3,
            Duration::SixtyFourth => 4,
            Duration::HundredTwentyEighth => 5,
            _ => 1,
        };
        let Some(primary) = self.beam else { return };
        xml.push_str(&format!("        <beam number=\"1\">{primary}</beam>\n"));
        for (number, state) in (2..=beam_levels).zip(&note.secondary_beams) {
            if let Some(value) = beam_value(*state) {
                xml.push_str(&format!(
                    "        <beam number=\"{number}\">{value}</beam>\n"
                ));
            }
        }
    }

    fn push_notations(&self, xml: &mut String) {
        serialize_notations(
            xml,
            self.note,
            self.typed_spanners,
            self.address,
            self.tab_lines,
            self.tuplet_marks,
        );
    }

    fn push_time_modification(&self, xml: &mut String) {
        if let Some(tuplet) = &self.note.tuplet {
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
    }

    pub(super) fn push_rest(&self, xml: &mut String) {
        let &NoteParts {
            note,
            voice_number,
            dur_ticks,
            duration_type,
            dot_count,
            is_measure_rest,
            ..
        } = self;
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
        self.push_time_modification(xml);
        xml.push_str(&self.staff_element);
        self.push_beams(xml);
        self.push_notations(xml);
        push_lyrics(xml, note);
        xml.push_str("      </note>\n");
        if note.is_cue {
            xml.push_str(&format!(
                "      <backup><duration>{rest_ticks}</duration></backup>\n"
            ));
        }
    }

    fn push_pitch(&self, xml: &mut String, pitch: &acorde_core::Pitch) {
        let note = self.note;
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
    }

    /// Everything up to and including <staff>, shared by the principal note and chord members.
    fn push_head(
        &self,
        xml: &mut String,
        pitch: &acorde_core::Pitch,
        pitch_index: usize,
        chord_member: bool,
    ) {
        let &NoteParts {
            note,
            voice_number,
            dur_ticks,
            ..
        } = self;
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
        self.push_pitch(xml, pitch);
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
            self.push_time_modification(xml);
        }
        if let Some(up) = note.stem_up {
            xml.push_str(&format!(
                "        <stem>{}</stem>\n",
                if up { "up" } else { "down" }
            ));
        }
        let parenthesized = note.is_parenthesized(pitch_index);
        let member_head = per_pitch_notehead(note, pitch_index);
        if member_head.is_some()
            || note.note_head != NoteHead::Normal
            || parenthesized
            || note.notehead_name.is_some()
        {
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
            let nh_str = member_head.map_or(nh_str, escape_xml);
            let attrs = if parenthesized {
                " parentheses=\"yes\""
            } else {
                ""
            };
            xml.push_str(&format!("        <notehead{attrs}>{nh_str}</notehead>\n"));
        }
        xml.push_str(&self.staff_element);
    }

    /// The principal pitch, then the other pitches of its chord.
    pub(super) fn push_pitched(
        &self,
        xml: &mut String,
        pitch: &acorde_core::Pitch,
        tab_string: impl Fn(u8) -> u8,
    ) {
        let note = self.note;
        self.push_head(xml, pitch, 0, false);
        self.push_beams(xml);
        self.push_notations(xml);
        push_lyrics(xml, note);
        xml.push_str("      </note>\n");

        // Additional chord pitches carry the chord's timing, ties and their own tab position.
        for (pitch_idx, extra) in note.pitches.iter().skip(1).enumerate() {
            self.push_head(xml, extra, pitch_idx + 1, true);
            push_chord_member_notations(xml, note, pitch_idx + 1, &tab_string);
            xml.push_str("      </note>\n");
        }
        if note.is_cue && !note.is_grace {
            xml.push_str(&format!(
                "      <backup><duration>{}</duration></backup>\n",
                cue_written_ticks(note).max(1)
            ));
        }
    }
}

fn push_lyrics(xml: &mut String, note: &Note) {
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
}

fn push_chord_member_notations(
    xml: &mut String,
    note: &Note,
    pitch_index: usize,
    tab_string: &impl Fn(u8) -> u8,
) {
    let tab = note.tab_positions.get(pitch_index);
    let (tie_start, tie_end) = (
        note.pitch_tie_start(pitch_index),
        note.pitch_tie_end(pitch_index),
    );
    let fingering = note.pitch_fingering(pitch_index);
    let arpeggiated = note.pitch_arpeggiated(pitch_index);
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
                    tab_string(tab.string)
                ));
                xml.push_str(&format!("            <fret>{}</fret>\n", tab.fret));
            }
            xml.push_str("          </technical>\n");
        }
        xml.push_str("        </notations>\n");
    }
}

/// This pitch's own notehead, unless the note's head was edited after the import.
fn per_pitch_notehead(note: &acorde_core::Note, pitch_index: usize) -> Option<&str> {
    let heads = &note.pitch_note_heads;
    let chord_head = match note.note_head {
        NoteHead::Diamond => "diamond",
        NoteHead::X => "x",
        NoteHead::Slash => "slash",
        NoteHead::Cross => "cross",
        NoteHead::Triangle => "triangle",
        _ => "normal",
    };
    if heads.len() != note.pitches.len()
        || !heads
            .iter()
            .any(|head| head == chord_head || Some(head) == note.notehead_name.as_ref())
    {
        return None;
    }
    heads.get(pitch_index).map(String::as_str)
}
