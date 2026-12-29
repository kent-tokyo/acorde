use super::*;

impl MscxReader {
    /// A closing tag.
    pub(crate) fn on_end(&mut self, e: &quick_xml::events::BytesEnd<'_>) -> Result<(), Error> {
        let name = local_name_str(e.local_name().as_ref());
        let raw = std::mem::take(&mut self.text);
        let t = raw.trim();
        let closing_depth = self.element_depth;
        self.element_depth = self.element_depth.saturating_sub(1);
        if let Some(ignored_depth) = self.ignored_score_depth {
            if closing_depth == ignored_depth {
                self.ignored_score_depth = None;
            }
            return Ok(());
        }
        if name == "visible" && t == "0" {
            if self.note.in_note_elem && closing_depth == self.note.note_depth + 1 {
                self.note.note_hidden = true;
            } else if self.chord.in_rest_elem
                && !self.chord.in_chord
                && closing_depth == self.chord.rest_depth + 1
            {
                self.chord.rest_hidden = true;
            }
        }

        if (self.marks.in_text_element
            || self.marks.in_rehearsal
            || self.marks.in_lyrics_elem
            || self.signature.in_tempo_elem)
            && matches!(
                name.as_str(),
                "b" | "i" | "u" | "s" | "sub" | "sup" | "font"
            )
        {
            // Untrimmed: the space between two differently formatted words belongs to one.
            self.marks.rich_text.push_str(&raw);
            self.marks.rich_breaks.push(self.marks.rich_text.len());
        }
        let mut rich_whole = None;
        let t = if name == "text" && !self.marks.rich_text.is_empty() {
            let rich = format!("{}{raw}", std::mem::take(&mut self.marks.rich_text));
            rich_whole.insert(rich).as_str().trim()
        } else {
            t
        };
        match name.as_str() {
            "up" if self.spanner.in_chord_slur_spanner && !self.spanner.chord_slur_in_next => {
                self.spanner.chord_slur_location.placement = match t {
                    "up" => Some("above".into()),
                    "down" => Some("below".into()),
                    _ => None,
                };
            }
            "voices" if self.spanner.in_chord_slur_spanner && self.spanner.chord_slur_in_next => {
                if let Ok(value) = t.parse() {
                    self.spanner.chord_slur_location.voice_delta = value;
                } else {
                    self.spanner.chord_slur_location.invalid = true;
                }
            }
            "staves" if self.spanner.in_chord_slur_spanner && self.spanner.chord_slur_in_next => {
                if let Ok(value) = t.parse() {
                    self.spanner.chord_slur_location.staff_delta = value;
                } else {
                    self.spanner.chord_slur_location.invalid = true;
                }
            }
            "measures" if self.spanner.in_chord_slur_spanner && self.spanner.chord_slur_in_next => {
                if let Ok(value) = t.parse() {
                    self.spanner.chord_slur_location.measure_delta = value;
                } else {
                    self.spanner.chord_slur_location.invalid = true;
                }
            }
            "fractions"
                if self.spanner.in_chord_slur_spanner && self.spanner.chord_slur_in_next =>
            {
                if let Some((n, d)) = t.split_once('/')
                    && let (Ok(n), Ok(d)) = (n.parse::<i32>(), d.parse::<u32>())
                    && d != 0
                {
                    self.spanner.chord_slur_location.beat_delta = f64::from(n) * 4.0 / f64::from(d);
                } else {
                    self.spanner.chord_slur_location.invalid = true;
                }
            }
            "next" if self.spanner.in_chord_slur_spanner => {
                self.spanner.chord_slur_in_next = false;
            }
            "fractions"
                if self
                    .measure
                    .voice_location_depth
                    .is_some_and(|depth| closing_depth == depth + 1) =>
            {
                // MuseScore writes a whole number of whole notes (and zero)
                // without a denominator.
                let (numerator, denominator) = t
                    .split_once('/')
                    .or_else(|| t.trim().parse::<i64>().ok().map(|_| (t, "1")))
                    .ok_or_else(|| Error::Xml("invalid MSCX voice location fraction".into()))?;
                let numerator: i64 = numerator
                    .trim()
                    .parse()
                    .map_err(|_| Error::Xml("unsupported MSCX voice location offset".into()))?;
                let denominator: u32 = denominator
                    .trim()
                    .parse()
                    .map_err(|_| Error::Xml("invalid MSCX voice location denominator".into()))?;
                if denominator == 0 {
                    return Err(Error::Xml("invalid MSCX voice location denominator".into()));
                }
                if numerator < 0 || self.measure.voice_has_backward_location {
                    self.measure.voice_backward = whole_fraction_add(
                        self.measure.voice_backward,
                        (i128::from(numerator), i128::from(denominator)),
                    )?;
                    self.measure.voice_backward_beats = self.measure.voice_backward.0 as f64 * 4.0
                        / self.measure.voice_backward.1 as f64;
                    self.measure.voice_has_backward_location = self.measure.voice_backward.0 != 0;
                    if !self.measure.voice_has_backward_location {
                        self.measure.backward_base = None;
                    }
                    // MuseScore may visit several earlier directions before
                    // returning to the note cursor; a partial forward step
                    // is not a new rhythmic gap. A cursor still behind the
                    // voice places the next chord or rest in another voice,
                    // and one past it leaves a gap in this voice.
                    if self.measure.voice_backward.0 > 0 {
                        append_mscx_gap(
                            &mut self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                            self.measure.voice_backward,
                        )?;
                        self.measure.voice_backward = (0, 1);
                        self.measure.backward_base = None;
                        self.measure.voice_backward_beats = 0.0;
                        self.measure.voice_has_backward_location = false;
                    }
                } else {
                    let ticks = u32::try_from(numerator)
                        .ok()
                        .and_then(|n| n.checked_mul(4))
                        .ok_or_else(|| Error::Xml("MSCX voice location overflow".into()))?;
                    crate::gap::append_gap_rests(
                        &mut self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                        ticks,
                        denominator,
                    )?;
                }
            }
            "location" if self.measure.voice_location_depth == Some(closing_depth) => {
                self.measure.voice_location_depth = None;
            }
            // Voice-level line spanners (HairPin, Pedal, MuseScore 3.x Slur)
            "subtype" if self.spanner.in_line_body && !self.spanner.in_line_segment => {
                self.spanner.line_subtype = Some(t.to_string());
            }
            "placement"
                if self.spanner.in_line_body
                    && !self.spanner.in_line_segment
                    && matches!(self.spanner.line_spanner, Some(MscxLineKind::HairPin)) =>
            {
                self.spanner.line_hairpin_above = match t {
                    "above" => Some(true),
                    "below" => Some(false),
                    _ => None,
                };
            }
            "Segment" if self.spanner.in_line_segment => {
                self.spanner.in_line_segment = false;
            }
            "beginText" if self.spanner.in_line_body && !self.spanner.in_line_segment => {
                self.spanner.line_begin_text = t.to_string();
            }
            "lineStyle" if self.spanner.in_line_body && !self.spanner.in_line_segment => {
                self.spanner.line_dashed = matches!(t, "2" | "dashed");
            }
            "beginHookType" | "endHookType"
                if self.spanner.in_line_body && !self.spanner.in_line_segment =>
            {
                self.spanner.line_hooked |= t != "0";
            }
            "HairPin" | "Pedal" | "Slur" | "Ottava" | "Trill" | "TextLine"
                if self.spanner.in_line_body =>
            {
                self.spanner.in_line_body = false;
            }
            "Spanner" if self.spanner.line_spanner.is_some() && !self.spanner.in_line_body => {
                self.end_spanner_2()?;
            }
            "subtype" if self.measure.in_measure_repeat_elem => {
                if let Ok(count) = t.parse::<u8>() {
                    self.measure.cur_measure_repeat = Some(count);
                }
            }
            "RepeatMeasure" | "MeasureRepeat" if self.measure.in_measure_repeat_elem => {
                self.measure.in_measure_repeat_elem = false;
            }
            "measureRepeatCount" if self.measure.in_measure => {
                if let Ok(count) = t.parse::<u8>() {
                    self.measure.cur_measure_repeat = Some(count);
                }
            }
            "subtype" if self.measure.in_layout_break => match t {
                "line" => self.measure.cur_system_break = true,
                "page" => self.measure.cur_page_break = true,
                "section" => self.measure.cur_section_break = true,
                _ => {}
            },
            "LayoutBreak" if self.measure.in_layout_break => {
                self.measure.in_layout_break = false;
            }
            "subtype" if self.measure.in_barline_elem => {
                if let Some(barline) = mscx_barline(t) {
                    self.measure.cur_barline_right = barline;
                }
            }
            "staffMove" | "move" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.chord_staff_move = t.trim().parse::<i64>().unwrap_or(0).clamp(-8, 8);
            }
            "visible" if self.measure.in_barline_elem && t.trim() == "0" => {
                self.measure.cur_barline_right = Barline::Invisible;
            }
            "BarLine" if self.measure.in_barline_elem => {
                self.measure.in_barline_elem = false;
            }
            // Metadata
            "metaTag" if self.marks.in_meta_tag => {
                match self.marks.meta_tag_name.as_str() {
                    // An empty title keeps the default, as `<metaTag name="workTitle"/>` does.
                    "workTitle" | "title" if !t.is_empty() => self.metadata.title = t.to_string(),
                    "composer" => self.metadata.composer = t.to_string(),
                    "lyricist" => self.metadata.lyricist = t.to_string(),
                    "copyright" => self.metadata.copyright = t.to_string(),
                    "workNumber" => self.metadata.work_number = t.to_string(),
                    "movementTitle" => self.metadata.movement_title = t.to_string(),
                    _ => {}
                }
                self.marks.in_meta_tag = false;
            }

            // Part
            "trackName" if self.part.in_part => {
                self.part.cur_part_name = t.to_string();
            }
            "defaultClef" if self.part.in_part => {
                if let Some(slot) = self.part.cur_part_default_clefs.last_mut() {
                    *slot = Some(mscz_clef_type(t.trim()));
                }
            }
            "name" if self.part.cur_drum.is_some() => {
                if let Some(d) = self.part.cur_drum.as_mut() {
                    d.name = Some(t.to_string());
                }
            }
            "line" if self.part.cur_drum.is_some() => {
                let line = t
                    .parse::<i16>()
                    .map_err(|_| Error::Xml("invalid drum staff line".into()))?;
                let position = 4_i16
                    .checked_sub(line)
                    .and_then(|p| i8::try_from(p).ok())
                    .ok_or_else(|| Error::Xml("drum staff line out of range".into()))?;
                if let Some(d) = self.part.cur_drum.as_mut() {
                    d.staff_position = Some(position);
                }
            }
            "voice" if self.part.cur_drum.is_some() => {
                let voice = t
                    .parse::<u8>()
                    .ok()
                    .filter(|v| *v < 4)
                    .ok_or_else(|| Error::Xml("invalid drum voice".into()))?;
                if let Some(d) = self.part.cur_drum.as_mut() {
                    d.preferred_voice = Some(voice + 1);
                }
            }
            "head" if self.part.cur_drum.is_some() => {
                if let Some(d) = self.part.cur_drum.as_mut() {
                    d.notehead = Some(mscx_note_head(t));
                }
            }
            "Drum" if self.part.in_instrument => {
                if let Some(d) = self.part.cur_drum.take() {
                    self.part.cur_drums.push(d);
                }
            }
            "clef" if self.part.in_instrument => {
                self.part
                    .instrument_clefs
                    .push((self.part.instrument_clef_staff, mscz_clef_type(t.trim())));
                self.part.instrument_clef_staff = 1;
            }
            "shortName" if self.part.in_part => {
                self.part.cur_part_short_name = t.to_string();
            }
            "transposeChromatic" if self.part.in_instrument => {
                self.part.cur_part_transpose = t.trim().parse().unwrap_or(0);
            }
            "Instrument" if self.part.in_part => {
                self.part.in_instrument = false;
            }
            "Channel" if self.part.in_instrument => {
                if self.part.candidate_channel_priority > self.part.selected_channel_priority {
                    self.part.selected_channel_priority = self.part.candidate_channel_priority;
                    self.part.cur_part_program = self.part.candidate_channel_program;
                    self.part.cur_part_channel = self.part.candidate_midi_channel;
                }
                if !self.part.candidate_channel_name.is_empty() {
                    self.part
                        .cur_named_channels
                        .push(acorde_core::NamedInstrumentChannel {
                            name: self.part.candidate_channel_name.clone(),
                            program: self.part.candidate_channel_program,
                            midi_channel: self.part.candidate_midi_channel,
                        });
                }
                self.part.in_channel = false;
            }
            "midiChannel" if self.part.in_channel => {
                self.part.candidate_midi_channel = t.parse::<u8>().unwrap_or(0).min(15);
            }
            "barLineSpan" if self.part.in_bar_line_span => {
                if let Some(spec) = self.part.cur_part_staff_group_specs.last_mut() {
                    spec.barlines_connect = matches!(t, "1" | "true" | "yes");
                }
                self.part.in_bar_line_span = false;
            }
            "Part" if self.part.in_part => {
                self.end_part()?;
            }

            // Staff close
            // A tab StaffType's tablature is recorded when the StaffType closes.
            "Staff" if self.measure.current_staff_id.is_some() && !self.measure.in_measure => {
                self.measure.current_staff_id = None;
            }

            // Measure close
            "Measure" if self.measure.in_measure => {
                self.end_measure()?;
            }

            // KeySig
            "accidental" | "concertKey" if self.signature.in_keysig => {
                self.signature.keysig_accidental = t.parse().unwrap_or(0);
            }
            "actualKey" if self.signature.in_keysig => {
                self.signature.keysig_actual = t.parse().ok();
            }
            "mode" if self.signature.in_keysig => {
                self.signature.keysig_mode = t.to_string();
            }
            "KeySig" if self.signature.in_keysig => {
                let mode = if self.signature.keysig_mode.is_empty() {
                    "major"
                } else {
                    self.signature.keysig_mode.as_str()
                };
                self.measure.cur_key = Some(KeySignature {
                    fifths: self
                        .signature
                        .keysig_actual
                        .unwrap_or(self.signature.keysig_accidental),
                    mode: mode.to_string(),
                });
                self.signature.in_keysig = false;
            }

            // TimeSig
            "subtype" if self.signature.in_timesig => {
                self.signature.timesig_subtype = t.parse().unwrap_or(0);
            }
            "visible" if self.signature.in_timesig => {
                self.signature.timesig_hidden = t == "0";
            }
            "sigN" if self.signature.in_timesig => {
                self.signature.timesig_n = t.parse().unwrap_or(4);
            }
            "sigD" if self.signature.in_timesig => {
                self.signature.timesig_d = t.parse().unwrap_or(4);
            }
            "TimeSig" if self.signature.in_timesig => {
                self.measure.cur_time_symbol = match (
                    self.signature.timesig_subtype,
                    self.signature.timesig_n,
                    self.signature.timesig_d,
                ) {
                    (1, 4, 4) => Some(TimeSymbol::Common),
                    (2, 2, 2) | (2, 4, 2) => Some(TimeSymbol::Cut),
                    _ => None,
                };
                self.measure.cur_time = Some(TimeSignature {
                    numerator: self.signature.timesig_n,
                    denominator: self.signature.timesig_d,
                });
                self.signature.in_timesig = false;
            }

            // Clef
            "concertClefType" | "clefType" if self.signature.in_clef_elem => {
                self.signature.clef_type_str = t.to_string();
            }
            "Clef" if self.signature.in_clef_elem => {
                let voice = if self.measure.in_measure_voice_wrapper {
                    self.measure.measure_voice_index.min(3)
                } else {
                    0
                };
                // A `<location>` before the clef steps back from the voice's end.
                let offset = (self.measure.cur_voices[voice]
                    .iter()
                    .filter(|note| !note.is_grace)
                    .map(Note::beats)
                    .sum::<f64>()
                    + self.measure.voice_backward_beats)
                    .max(0.0);
                self.measure.cur_clef_events.push((
                    voice,
                    offset,
                    mscz_clef_type(&self.signature.clef_type_str),
                ));
                let sid = self.measure.current_staff_id.unwrap_or(1);
                if offset == 0.0
                    && self.signature.clef_type_str.starts_with("TAB")
                    && self.staff_measures.get(&sid).is_none_or(Vec::is_empty)
                {
                    self.tab_clef_staves.push(sid);
                }
                self.signature.in_clef_elem = false;
            }

            // Tempo: MuseScore stores quarter-notes-per-second
            "tempo" if self.signature.in_tempo_elem => {
                let qps: f64 = t.parse().unwrap_or(2.0);
                self.measure.tempo_qpm = Some(qps * 60.0);
            }
            "sym" if self.signature.in_tempo_elem => {
                self.measure.tempo_symbols.push(t.to_string());
            }
            "text" if self.signature.in_tempo_elem => {
                self.measure.tempo_tail = t.to_string();
            }
            "visible" if self.signature.in_tempo_elem => {
                self.measure.cur_tempo_hidden = t.trim() == "0";
            }
            "Tempo" if self.signature.in_tempo_elem => {
                self.signature.in_tempo_elem = false;
                self.end_tempo();
            }
            "text" if self.marks.in_rehearsal => {
                self.marks.mark_text = t.trim().to_string();
            }
            "RehearsalMark" if self.marks.in_rehearsal => {
                if !self.marks.mark_text.is_empty() {
                    let text = std::mem::take(&mut self.marks.mark_text);
                    // Inside the bar, a text entry keeps where it stands.
                    let at = self.measure.cur_voices[0]
                        .iter()
                        .filter(|note| !note.is_grace)
                        .map(Note::beats)
                        .sum::<f64>();
                    if at > 1e-9 {
                        let mut value = StyledText::new(TextStyle::RehearsalMark, text.clone());
                        value.position_beats = Some(at);
                        self.measure.cur_texts.push(value);
                    }
                    self.measure.cur_rehearsal = Some(text);
                }
                self.marks.in_rehearsal = false;
            }
            "label" if self.marks.in_marker => {
                self.marks.marker_label = t.trim().to_ascii_lowercase();
            }
            "Marker" if self.marks.in_marker => {
                let mark = match self.marks.marker_label.as_str() {
                    "segno" | "varsegno" => Some("Segno"),
                    "codab" | "varcoda" | "codetta" => Some("Coda"),
                    "fine" => Some("Fine"),
                    "coda" | "tocoda" | "tocodasym" => Some("ToCoda"),
                    _ => None,
                };
                if let Some(mark) = mark {
                    self.measure
                        .cur_navigation
                        .get_or_insert_with(|| mark.to_string());
                }
                self.marks.in_marker = false;
            }
            "jumpTo" if self.marks.in_jump => {
                self.marks.jump_fields[0] = t.trim().to_ascii_lowercase()
            }
            "playUntil" if self.marks.in_jump => {
                self.marks.jump_fields[1] = t.trim().to_ascii_lowercase()
            }
            "continueAt" if self.marks.in_jump => {
                self.marks.jump_fields[2] = t.trim().to_ascii_lowercase()
            }
            "Jump" if self.marks.in_jump => {
                // A jump back to the start or a segno, playing until the end, the fine or
                // a coda (then continuing at the coda).
                let from_segno = self.marks.jump_fields[0].contains("segno");
                let mark = match (from_segno, self.marks.jump_fields[1].as_str()) {
                    (false, "fine") => "DaCapoAlFine",
                    (false, until) if until.contains("coda") => "DaCapoAlCoda",
                    (false, _) => "DaCapo",
                    (true, "fine") => "DalSegnoAlFine",
                    (true, until) if until.contains("coda") => "DalSegnoAlCoda",
                    (true, _) => "DalSegno",
                };
                if self.measure.cur_navigation.is_none() {
                    self.measure.cur_navigation = Some(mark.to_string());
                } else {
                    // A bar holds one navigation mark; a jump beside a segno or
                    // coda stays as its printed words.
                    let words = if from_segno { "D.S." } else { "D.C." };
                    self.measure.jump_words = Some(words);
                }
                self.marks.in_jump = false;
            }
            "symbol" if self.marks.in_breath => {
                self.marks.breath_symbol = t.trim().to_string();
            }
            "Breath" if self.marks.in_breath => {
                let articulation = if self
                    .marks
                    .breath_symbol
                    .to_ascii_lowercase()
                    .contains("caesura")
                {
                    Articulation::Caesura
                } else {
                    Articulation::BreathMark
                };
                if let Some(note) =
                    self.measure.cur_voices[self.measure.measure_voice_index.min(3)].last_mut()
                    && !note.articulations.contains(&articulation)
                {
                    note.articulations.push(articulation);
                }
                self.marks.in_breath = false;
            }

            // MuseScore harmony labels remain available as display text while the
            // bounded harmonyInfo fields are projected into canonical ChordSymbol data.
            "name" if self.marks.in_harmony => {
                self.marks.harmony_name = t.to_string();
            }
            "root" if self.marks.in_harmony => {
                self.marks.harmony_root = t
                    .trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|value| (MIN_HARMONY_TPC..=MAX_HARMONY_TPC).contains(value));
            }
            "base" | "bass" if self.marks.in_harmony => {
                self.marks.harmony_bass = t
                    .trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|value| (MIN_HARMONY_TPC..=MAX_HARMONY_TPC).contains(value));
            }
            "placement" if self.marks.in_harmony => {
                self.marks.harmony_placement = Some(t.trim().to_string());
            }
            "function" if self.marks.in_harmony => {
                let value = t.trim();
                self.marks.harmony_function = (!value.is_empty()).then(|| value.to_string());
            }
            "Harmony" if self.marks.in_harmony => {
                if let Some(root) = self.marks.harmony_root {
                    self.marks.pending_chord_symbol = Some(mscx_chord_symbol(
                        root,
                        &self.marks.harmony_name,
                        self.marks.harmony_bass,
                        self.marks.harmony_placement.take(),
                        self.marks.harmony_function.take(),
                    ));
                }
                // Without a root the chord cannot be a symbol; keep its text.
                if self.marks.harmony_root.is_none() && !self.marks.harmony_name.trim().is_empty() {
                    self.measure.cur_texts.push({
                        let mut value = StyledText::new(
                            TextStyle::ChordSymbol,
                            self.marks.harmony_name.trim().to_string(),
                        );
                        value.placement = self.marks.harmony_placement.clone();
                        value
                    });
                }
                self.marks.in_harmony = false;
            }
            "style" if self.marks.in_text_element => {
                let style = t.to_ascii_lowercase();
                self.marks.mscx_text_style_name = t.trim().to_string();
                self.marks.mscx_text_style = if style.contains("chord") {
                    TextStyle::ChordSymbol
                } else if style.contains("rehearsal") {
                    TextStyle::RehearsalMark
                } else if style.contains("technique") {
                    TextStyle::Technique
                } else if style.contains("lyric") {
                    TextStyle::Lyrics
                } else if style.contains("figured") {
                    TextStyle::FiguredBass
                } else if style.contains("expression") || style.contains("tempo") {
                    TextStyle::Expression
                } else {
                    TextStyle::Generic
                };
            }
            "text" if self.marks.in_text_element => {
                self.marks.mscx_text_value = t.to_string();
                // Where the formatting changes, counted within the trimmed text.
                let lead = rich_whole
                    .as_deref()
                    .map_or(0, |whole| whole.len() - whole.trim_start().len());
                self.marks.mscx_text_breaks = self
                    .marks
                    .rich_breaks
                    .drain(..)
                    .filter_map(|at| at.checked_sub(lead))
                    .collect();
            }
            "Text" if self.marks.in_text_element => {
                if !self.marks.mscx_text_value.trim().is_empty() {
                    let styled = StyledText::new(
                        self.marks.mscx_text_style,
                        self.marks.mscx_text_value.trim().to_string(),
                    );
                    let slot = (self.marks.mscx_text_is_score_level && self.marks.in_title_frame)
                        .then_some(&self.marks.mscx_text_style_name)
                        .and_then(|style| self.marks.title_frame.slot(style));
                    if let Some(slot) = slot {
                        slot.push(styled.text);
                    } else if self.marks.mscx_text_is_score_level {
                        self.marks.score_texts.push(styled);
                    } else {
                        self.measure.cur_texts.push(styled);
                    }
                }
                self.marks.in_text_element = false;
                self.marks.mscx_text_is_score_level = false;
            }
            "StaffText" | "Expression" | "SystemText" if self.marks.in_text_element => {
                if !self.marks.mscx_text_value.trim().is_empty() {
                    let styled = {
                        let mut value = StyledText::new(
                            self.marks.mscx_text_style,
                            self.marks.mscx_text_value.trim().to_string(),
                        );
                        value.offset_x = self.marks.mscx_text_offset_x;
                        value.position_beats = (self.marks.mscx_text_position > 1e-9)
                            .then_some(self.marks.mscx_text_position);
                        value.offset_y = self.marks.mscx_text_offset_y;
                        value.runs = text_runs(&value.text, &self.marks.mscx_text_breaks);
                        value
                    };
                    if self.marks.mscx_text_is_score_level {
                        self.marks.score_texts.push(styled);
                    } else {
                        self.measure.cur_texts.push(styled);
                    }
                }
                self.marks.in_text_element = false;
                self.marks.mscx_text_is_score_level = false;
            }
            "VBox" => {
                self.marks.in_vbox = false;
            }
            "digit" if self.marks.in_figured_bass_item => {
                self.marks.figured_bass_number = t.to_string();
            }
            "prefix" if self.marks.in_figured_bass_item => {
                self.marks.figured_bass_prefix = mscx_figured_bass_modifier(t);
            }
            "suffix" if self.marks.in_figured_bass_item => {
                self.marks.figured_bass_suffix = mscx_figured_bass_modifier(t);
            }
            "continuationLine" if self.marks.in_figured_bass_item => {
                self.marks.figured_bass_extender = matches!(t.trim(), "1" | "true");
            }
            "FiguredBassItem" if self.marks.in_figured_bass_item => {
                if !self.marks.figured_bass_number.is_empty() {
                    self.measure.cur_figured_bass.push({
                        let mut value = FiguredBassFigure::default();
                        value.number = self.marks.figured_bass_number.clone();
                        value.prefix = self.marks.figured_bass_prefix.clone();
                        value.suffix = self.marks.figured_bass_suffix.clone();
                        value.extender = self.marks.figured_bass_extender;
                        value
                    });
                }
                self.marks.in_figured_bass_item = false;
            }
            "FiguredBass" if self.marks.in_figured_bass => {
                if !self.measure.cur_figured_bass.is_empty() {
                    let display = self
                        .measure
                        .cur_figured_bass
                        .iter()
                        .map(|figure| {
                            format!(
                                "{}{}{}",
                                mscx_figured_bass_display_modifier(figure.prefix.as_deref()),
                                figure.number,
                                mscx_figured_bass_display_modifier(figure.suffix.as_deref())
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.measure
                        .cur_texts
                        .push(StyledText::new(TextStyle::FiguredBass, display));
                }
                self.marks.in_figured_bass = false;
            }

            // Chord content
            "durationType" if self.chord.in_chord || self.chord.in_rest_elem => {
                self.chord.chord_duration = Some(mscz_duration_type(t));
            }
            "dots" if self.chord.in_chord || self.chord.in_rest_elem => {
                self.chord.chord_dots = t.parse().unwrap_or(0);
            }
            // MuseScore 3.x: <voice> is a text element inside Chord/Rest
            "voice"
                if (self.chord.in_chord || self.chord.in_rest_elem) && !self.note.in_note_elem =>
            {
                let v: usize = t.parse().unwrap_or(1);
                self.chord.chord_voice = v.saturating_sub(1).min(3);
            }
            // Feature M: MuseScore 4.x voice wrapper end
            "voice"
                if self.measure.in_measure_voice_wrapper
                    && !self.chord.in_chord
                    && !self.chord.in_rest_elem =>
            {
                self.measure.in_measure_voice_wrapper = false;
                self.measure.voice_has_backward_location = false;
                self.measure.voice_backward_beats = 0.0;
                self.measure.voice_backward = (0, 1);
                self.measure.backward_base = None;
                self.measure.backward_event_onset = None;
                self.measure.measure_voice_index += 1;
            }

            // Note fields
            "pitch" if self.note.in_note_elem => {
                self.note.note_midi = t.parse().unwrap_or(60);
            }
            "tpc" if self.note.in_note_elem => {
                self.note.note_tpc = t.parse().unwrap_or(14);
            }
            "hideInstrumentNameIfOneInstrument" => {
                self.marks.hide_lone_instrument_name = t.trim() != "0";
            }
            "createMultiMeasureRests" => {
                self.create_multi_measure_rests = t.trim() == "1";
            }
            "tpc2" if self.note.in_note_elem => {
                self.note.note_tpc2 = t.parse().ok();
            }
            "ghost" if self.note.in_note_elem => {
                self.note.note_ghost = t.trim() == "1";
            }
            "subtype" if self.note.in_accidental => {
                self.note.note_microtone_cents = match t {
                    "quarter-sharp" | "quartersharp" | "qs" => 50,
                    "quarter-flat" | "quarterflat" | "qf" => -50,
                    _ => 0,
                };
            }
            // `<bracket>` 1–3: parentheses, brackets or braces; `<role>1`: placed by the
            // user (a cautionary accidental).
            "bracket" if self.note.in_accidental => {
                if t != "0" {
                    self.note.note_accidental_display = AccidentalDisplay::Parenthesized;
                }
            }
            "role" if self.note.in_accidental => {
                if t == "1" && self.note.note_accidental_display == AccidentalDisplay::Auto {
                    self.note.note_accidental_display = AccidentalDisplay::Cautionary;
                }
            }
            "string" if self.note.in_note_elem => {
                self.note.note_tab_string = t.parse::<u8>().ok();
            }
            "fret" if self.note.in_note_elem => {
                self.note.note_tab_fret = t.parse::<u8>().ok();
            }
            // MuseScore writes `<Fingering><text>2</text></Fingering>`; older acorde
            // files hold the digit directly.
            "style" if self.note.in_fingering => {
                self.note.fingering_is_string = t.trim() == "string_number";
            }
            "text" if self.note.in_fingering => {
                self.note.fingering_text = t.to_string();
            }
            "Fingering" if self.note.in_note_elem => {
                let value = if self.note.fingering_text.is_empty() {
                    t
                } else {
                    self.note.fingering_text.trim()
                };
                if let Ok(fingering) = value.parse::<u8>() {
                    // A chord keeps one string number; a further one stays a plain figure.
                    if self.note.fingering_is_string
                        && self.note.note_string_number.is_none()
                        && self.chord.chord_string_number.is_none()
                    {
                        self.note.note_string_number = Some(fingering);
                    } else {
                        self.note.note_fingerings.push(fingering);
                        self.note
                            .note_fingering_offsets
                            .push(self.note.fingering_offset.take());
                    }
                }
                self.note.in_fingering = false;
                self.note.fingering_text.clear();
            }
            "lines" if self.signature.in_staff_type => {
                if let Ok(lines) = t.parse::<u8>() {
                    self.signature.staff_type_lines = lines;
                }
            }
            "string"
                if self.signature.in_string_data
                    && self.signature.in_staff_type
                    && self.signature.staff_type_is_tab =>
            {
                if let Ok(tuning) = t.parse::<i16>() {
                    self.signature.staff_tuning.push(tuning);
                }
            }
            "StringData" if self.signature.in_string_data => {
                self.signature.in_string_data = false;
            }
            "StaffType" if self.signature.in_staff_type => {
                // MuseScore describes a staff's type on its `<Part>` declaration.
                let in_part_staff = self.measure.current_staff_id.is_none();
                let sid = self
                    .measure
                    .current_staff_id
                    .or_else(|| self.part.cur_part_staff_ids.last().copied().flatten())
                    .unwrap_or(1);
                let lines = self.signature.staff_type_lines.max(1);
                self.staff_presentation_lines.insert(sid, lines);
                if self.signature.staff_type_is_tab && !in_part_staff {
                    let mut tuning = std::mem::take(&mut self.signature.staff_tuning);
                    tuning.truncate(lines as usize);
                    if tuning.len() < lines as usize {
                        tuning.resize(lines as usize, 0);
                    }
                    self.staff_tablature.insert(
                        sid,
                        TablatureConfig {
                            lines,
                            tuning_midi: tuning,
                            capo: 0,
                        },
                    );
                }
                self.signature.in_staff_type = false;
                self.signature.staff_type_is_tab = false;
            }
            "Accidental" if self.note.in_accidental => {
                self.note.in_accidental = false;
                // MuseScore writes the element for each accidental it prints.
                if self.note.note_accidental_display == AccidentalDisplay::Auto {
                    self.note.note_accidental_display = AccidentalDisplay::Explicit;
                }
            }

            "measures" | "staves" | "voices" if self.note.in_tie_prev_location => {
                if let Some(location) = self.note.note_tie_source.as_mut() {
                    let (number, invalid) = match name.as_str() {
                        "measures" => (&mut location.measures, &mut location.invalid_measures),
                        "staves" => (&mut location.staves, &mut location.invalid_staves),
                        "voices" => (&mut location.voices, &mut location.invalid_voices),
                        _ => unreachable!(),
                    };
                    match t.trim().parse::<i32>() {
                        Ok(value) => {
                            *number = value;
                            *invalid = None;
                        }
                        Err(_) => {
                            *number = 0;
                            *invalid = Some(t.trim().to_string());
                        }
                    }
                }
            }
            "fractions" if self.note.in_tie_prev_location => {
                if let Some(location) = self.note.note_tie_source.as_mut() {
                    location.fractions = Some(t.trim().to_string());
                }
            }
            "location" if self.note.in_tie_prev_location => self.note.in_tie_prev_location = false,
            "prev" if self.note.in_tie_prev => self.note.in_tie_prev = false,
            "partialSpannerDirection" if self.note.in_partial_tie => {
                self.note.note_partial_incoming = t.trim() == "incoming";
            }
            "PartialTie" if self.note.in_partial_tie => self.note.in_partial_tie = false,
            // Note-level Spanner/Tie
            "next" if self.spanner.in_spanner => {}
            "Spanner" if self.spanner.in_spanner => {
                if self.spanner.spanner_is_tie {
                    self.chord.chord_tie_start |= self.spanner.spanner_has_next;
                    self.chord.chord_tie_end |= self.spanner.spanner_has_prev;
                    self.note.note_tie_start |= self.spanner.spanner_has_next;
                    self.note.note_tie_end |= self.spanner.spanner_has_prev;
                }
                if self.spanner.spanner_is_glissando {
                    self.spanner.chord_glissando.0 |= self.spanner.spanner_has_next;
                    self.spanner.chord_glissando.1 |= self.spanner.spanner_has_prev;
                }
                self.spanner.spanner_is_glissando = false;
                self.spanner.in_spanner = false;
                self.note.in_tie_prev = false;
                self.note.in_tie_prev_location = false;
                self.spanner.spanner_is_tie = false;
                self.spanner.spanner_has_next = false;
                self.spanner.spanner_has_prev = false;
            }

            // Feature L: Chord-level Slur Spanner
            "Spanner" if self.spanner.in_chord_slur_spanner => {
                if self.spanner.chord_slur_has_next {
                    self.spanner.chord_slur_start = true;
                    if !self.spanner.chord_slur_location.invalid
                        && (self.spanner.chord_slur_location.voice_delta != 0
                            || self.spanner.chord_slur_location.staff_delta != 0)
                    {
                        self.spanner
                            .chord_cross_slurs
                            .push(self.spanner.chord_slur_location.clone());
                    }
                }
                if self.spanner.chord_slur_has_prev {
                    self.spanner.chord_slur_end = true;
                }
                self.spanner.in_chord_slur_spanner = false;
            }

            // Feature J: Volta Spanner
            "beginText" | "text" if self.spanner.in_volta_spanner => {
                self.spanner.volta_text = t.to_string();
            }
            "endHookType" if self.spanner.in_volta_spanner => {
                self.spanner.volta_hooked = t.trim() != "0";
            }
            "endings" if self.spanner.in_volta_spanner => {
                self.spanner.volta_endings = t.to_string();
            }
            "measures" if self.spanner.in_volta_spanner && self.spanner.volta_in_prev => {
                self.spanner.volta_prev_is_prior_measure =
                    t.trim().parse::<i32>().is_ok_and(|n| n < 0);
            }
            "prev" if self.spanner.in_volta_spanner => {
                self.spanner.volta_in_prev = false;
            }
            "Spanner" if self.spanner.in_volta_spanner => {
                self.end_spanner()?;
            }

            // Feature J: endRepeat barline
            "endRepeat" if self.measure.in_measure => {
                self.measure.cur_barline_right = Barline::RepeatEnd;
            }

            // Feature K: Dynamic
            "subtype" if self.marks.in_dynamic_elem => {
                // Only one dynamic fits on a note; an earlier one at the same place
                // stays as a direction of its own.
                if let Some(earlier) = self.marks.pending_dynamic.take() {
                    let position_beats = self.measure.cur_voices[self.chord.chord_voice.min(3)]
                        .iter()
                        .filter(|note| !note.is_grace)
                        .map(Note::beats)
                        .sum::<f64>();
                    self.measure
                        .cur_timed_dynamics
                        .push(acorde_core::TimedDynamicDirection {
                            position_beats,
                            dynamic: earlier,
                            above: None,
                            components: Vec::new(),
                        });
                }
                self.marks.pending_dynamic = parse_dynamic_str(t);
            }
            "Dynamic" if self.marks.in_dynamic_elem => {
                self.marks.in_dynamic_elem = false;
                self.marks.pending_dynamic_offset = self.marks.dynamic_offset.take();
            }

            // Feature K: Lyrics
            "text" if self.marks.in_lyrics_elem => {
                self.marks.lyrics_text = t.to_string();
            }
            "syllabic" if self.marks.in_lyrics_elem => {
                self.marks.lyrics_syllabic = t.to_string();
            }
            // A lyric spanning more than its own chord carries an extender line.
            "ticks" | "ticks_f" if self.marks.in_lyrics_elem => {
                self.marks.lyrics_extend = t
                    .trim()
                    .split('/')
                    .next()
                    .and_then(|value| value.parse::<i64>().ok())
                    .is_some_and(|value| value != 0);
            }
            "no" if self.marks.in_lyrics_elem => {
                self.marks.lyrics_no = t
                    .trim()
                    .parse::<u8>()
                    .ok()
                    .and_then(|index| index.checked_add(1))
                    .filter(|verse| *verse <= acorde_core::VerseLyric::MAX_VERSE);
            }
            "Lyrics" if self.marks.in_lyrics_elem => {
                self.marks.in_lyrics_elem = false;
                if !self.marks.lyrics_text.is_empty() {
                    self.marks.chord_lyrics.push((
                        Some(self.marks.lyrics_no.unwrap_or(1)),
                        Lyric {
                            placement_above: None,
                            text: std::mem::take(&mut self.marks.lyrics_text),
                            syllabic: if self.marks.lyrics_syllabic.is_empty() {
                                "single".to_string()
                            } else {
                                self.marks.lyrics_syllabic.clone()
                            },
                            extend: self.marks.lyrics_extend,
                        },
                    ));
                }
            }
            "subtype" if self.chord.in_arpeggio => {
                self.chord.chord_arpeggiate = Some(!matches!(
                    t.trim().to_ascii_lowercase().as_str(),
                    "down" | "downward"
                ));
            }
            "Arpeggio" if self.chord.in_arpeggio => {
                self.chord.in_arpeggio = false;
            }
            "subtype" if self.chord.in_tremolo => {
                self.chord.chord_tremolo = Some(mscx_tremolo_level(t));
                self.chord.chord_tremolo_pair = t.trim().to_ascii_lowercase().starts_with('c');
            }
            "Tremolo" if self.chord.in_tremolo => {
                self.chord.in_tremolo = false;
            }
            "subtype" if self.chord.in_chord_line => {
                self.chord.chord_line_subtype = t.trim().to_string();
            }
            "ChordLine" if self.chord.in_chord_line => {
                let articulation = match self.chord.chord_line_subtype.as_str() {
                    "1" | "fall" => Some(Articulation::Falloff),
                    "2" | "doit" => Some(Articulation::Doit),
                    "3" | "plop" => Some(Articulation::Plop),
                    "4" | "scoop" => Some(Articulation::Scoop),
                    _ => None,
                };
                if let Some(articulation) = articulation {
                    self.chord.chord_articulations.push(articulation);
                }
                self.chord.in_chord_line = false;
            }
            "subtype" if self.chord.in_articulation => {
                self.chord.articulation_subtype = t.to_string();
            }
            "head" if self.note.in_note_elem => {
                self.note.note_head = mscx_note_head(t);
            }
            "stemDirection" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.chord_stem_up = match t.trim().to_ascii_lowercase().as_str() {
                    "up" => Some(true),
                    "down" => Some(false),
                    "auto" => None,
                    _ => None,
                };
            }
            "StemDirection" if self.chord.in_beam => {
                self.chord.beam_stem_up = match t.trim().to_ascii_lowercase().as_str() {
                    "up" => Some(true),
                    "down" => Some(false),
                    "auto" => None,
                    _ => None,
                };
            }
            "BeamMode" if self.chord.in_chord && !self.note.in_note_elem => {
                self.chord.chord_explicit_unbeamed = t.trim().eq_ignore_ascii_case("no");
                self.chord.chord_beam = match t.trim().to_ascii_lowercase().as_str() {
                    "begin" => BeamState::Begin,
                    "continue" | "mid" => BeamState::Continue,
                    "end" => BeamState::End,
                    _ => BeamState::None,
                };
            }
            "Beam" if self.chord.in_beam => {
                if let Some(stem_up) = self.chord.beam_stem_up {
                    let voice = self.chord.last_voice_index.min(3);
                    let start = self.chord.beam_group_starts[voice]
                        .min(self.measure.cur_voices[voice].len());
                    for note in &mut self.measure.cur_voices[voice][start..] {
                        note.stem_up = Some(stem_up);
                    }
                }
                self.chord.beam_group_starts[self.chord.last_voice_index.min(3)] =
                    self.measure.cur_voices[self.chord.last_voice_index.min(3)].len();
                self.chord.in_beam = false;
            }
            "subtype" if self.chord.in_fermata => {
                self.chord.fermata_inverted = t.ends_with("Below");
            }
            "programVersion" => {
                let mut parts = t.split('.').map(|part| part.trim().parse::<u32>().ok());
                let version = (parts.next().flatten(), parts.next().flatten());
                self.marks.legacy_mordents =
                    matches!(version, (Some(2), _) | (Some(3), Some(0..=5)));
            }
            "Fermata" if self.chord.in_fermata => self.chord.in_fermata = false,
            "Articulation" | "Ornament" if self.chord.in_articulation => {
                let subtype = self.chord.articulation_subtype.as_str();
                if subtype.starts_with("articTenutoStaccato") {
                    self.chord.detached_legato = true;
                    self.chord
                        .chord_articulations
                        .extend([Articulation::Staccato, Articulation::Tenuto]);
                } else if let Some(mut articulation) = mscx_articulation(subtype) {
                    if self.marks.legacy_mordents && subtype.starts_with("ornamentMordent") {
                        articulation = if subtype == "ornamentMordent" {
                            Articulation::InvertedMordent
                        } else {
                            Articulation::Mordent
                        };
                    }
                    self.chord.marcato_down |=
                        articulation == Articulation::Marcato && subtype.ends_with("Below");
                    self.chord.chord_articulations.push(articulation);
                }
                self.chord.in_articulation = false;
            }
            "actualNotes" if self.chord.in_tuplet => {
                self.chord.tuplet_actual_notes = t.parse::<u8>().ok();
            }
            "normalNotes" if self.chord.in_tuplet => {
                self.chord.tuplet_normal_notes = t.parse::<u8>().ok();
            }
            "Tuplet" if self.chord.in_tuplet => {
                if let (Some(actual_notes), Some(normal_notes)) = (
                    self.chord.tuplet_actual_notes.filter(|value| *value > 0),
                    self.chord.tuplet_normal_notes.filter(|value| *value > 0),
                ) {
                    self.chord.current_tuplet = Some(TupletInfo {
                        actual_notes,
                        normal_notes,
                    });
                }
                self.chord.in_tuplet = false;
            }

            // Note close
            "Note" if self.note.in_note_elem => {
                self.end_note()?;
            }

            // Chord close
            "Chord" if self.chord.in_chord => {
                self.end_chord()?;
            }

            // Rest close
            "Rest" if self.chord.in_rest_elem => {
                self.end_rest()?;
            }

            _ => {}
        }
        Ok(())
    }

    /// A closed `<Tempo>`: the bar's opening tempo, or a later change inside the bar, with the
    /// metronome equation it prints.
    fn end_tempo(&mut self) {
        let Some(qpm) = self.measure.tempo_qpm.take() else {
            return;
        };
        let position = self.measure.tempo_position;
        let later = position > 1e-9;
        // Without a note symbol the whole text is wording; with one, what stands
        // before it. A bare "= 90" is not.
        // "Allegro (♩ = 112)": the parentheses belong to the metronome equation.
        let tail = self.measure.tempo_tail.trim();
        let parenthesised = !self.measure.tempo_symbols.is_empty()
            && self.marks.tempo_words.trim_end().ends_with('(')
            && tail.ends_with(')');
        let words = if self.measure.tempo_symbols.is_empty() {
            tail
        } else if parenthesised {
            let words = self.marks.tempo_words.trim();
            words[..words.len() - 1].trim_end()
        } else {
            self.marks.tempo_words.trim()
        };
        if !self.measure.cur_tempo_hidden && !words.is_empty() && !words.starts_with('=') {
            let mut text = StyledText::new(TextStyle::Generic, words.to_string());
            text.position_beats = later.then_some(position);
            if !later && self.measure.tempo_symbols.is_empty() {
                self.measure.cur_tempo_text = Some(words.to_string());
            }
            self.measure.cur_texts.push(text);
        }
        let symbols = &self.measure.tempo_symbols;
        let beat_unit = symbols.iter().find_map(|sym| match sym.as_str() {
            "metNoteWhole" => Some(Duration::Whole),
            "metNoteHalfUp" => Some(Duration::Half),
            "metNoteQuarterUp" => Some(Duration::Quarter),
            "metNote8thUp" => Some(Duration::Eighth),
            "metNote16thUp" => Some(Duration::Sixteenth),
            _ => None,
        });
        let tail = if parenthesised {
            tail[..tail.len() - 1].trim_end()
        } else {
            tail
        };
        let per_minute = tail
            .strip_prefix('=')
            .and_then(|value| value.trim().parse::<u16>().ok());
        if let (Some(beat_unit), Some(per_minute)) = (beat_unit, per_minute) {
            let mut mark = acorde_core::MetronomeMark::new(beat_unit, per_minute);
            mark.beat_unit_dots = symbols
                .iter()
                .filter(|sym| *sym == "metAugmentationDot")
                .count()
                .min(4) as u8;
            mark.position_beats = later.then_some(position);
            mark.parentheses = parenthesised;
            if self.measure.cur_metronome.is_none() {
                self.measure.cur_metronome = Some(mark);
            } else {
                let mut text = StyledText::new(TextStyle::Generic, "");
                text.position_beats = Some(position);
                text.metronome = Some(mark);
                self.measure.cur_texts.push(text);
            }
        }
        if later {
            self.measure
                .cur_tempo_changes
                .push(acorde_core::TempoChange::new(position, qpm));
        } else {
            self.measure.cur_tempo = Some(qpm.round() as u16);
        }
    }
}

/// The stretches of a text MuseScore exports as separate `<words>`: one per formatting
/// change and per line. Together they are exactly `text`; a single stretch is no run.
fn text_runs(text: &str, breaks: &[usize]) -> Vec<String> {
    let mut ends: Vec<usize> = breaks
        .iter()
        .copied()
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .filter(|&at| at > 0 && at < text.len() && text.is_char_boundary(at))
        .collect();
    ends.push(text.len());
    ends.sort_unstable();
    ends.dedup();
    let mut runs: Vec<String> = Vec::new();
    let mut from = 0;
    for end in ends {
        let run = &text[from..end];
        // A stretch of blanks belongs to the words before it.
        match runs.last_mut() {
            Some(last) if run.trim().is_empty() => last.push_str(run),
            _ => runs.push(run.to_string()),
        }
        from = end;
    }
    if runs.len() < 2 {
        runs.clear();
    }
    runs
}
