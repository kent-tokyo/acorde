//! One line of a tune body.
use super::*;

pub(super) struct AbcBodyContext<'a> {
    pub(super) score: &'a mut Score,
    pub(super) unit_den: &'a mut u32,
    pub(super) time: &'a mut TimeSignature,
    pub(super) current_measure_number: &'a mut u32,
    pub(super) note_count: &'a mut usize,
    pub(super) pending_tie_end: &'a mut bool,
    pub(super) pending_slur_start: &'a mut bool,
    pub(super) grace_group_active: &'a mut bool,
    pub(super) part_index: usize,
    pub(super) key_state: &'a mut AbcPartParseState,
}

pub(super) struct AbcPartParseState {
    pub(super) key_signature: KeySignature,
    pub(super) accidentals: [AbcAccidentalScope; 4],
    /// A tie left open when the music moved to another voice.
    pub(super) open_tie: bool,
}

impl AbcPartParseState {
    pub(super) fn new(key_signature: KeySignature) -> Self {
        Self {
            key_signature,
            accidentals: std::array::from_fn(|_| AbcAccidentalScope::default()),
            open_tie: false,
        }
    }

    pub(super) fn set_key(&mut self, key_signature: KeySignature) {
        self.key_signature = key_signature;
        self.clear_accidentals();
    }

    pub(super) fn clear_accidentals(&mut self) {
        for scope in &mut self.accidentals {
            scope.clear();
        }
    }
}

pub(super) struct AbcRestTiming {
    pub(super) unit_den: u32,
    pub(super) measure_beats: f64,
}

pub(super) struct AbcPendingNoteState<'a> {
    pub(super) note_count: &'a mut usize,
    pub(super) pending_tie_end: &'a mut bool,
    pub(super) pending_slur_start: &'a mut bool,
    pub(super) pending_articulations: &'a mut Vec<acorde_core::Articulation>,
    pub(super) pending_tuplet: &'a mut PendingAbcTuplet,
    pub(super) key_signature: &'a KeySignature,
    pub(super) accidentals: &'a mut AbcAccidentalScope,
}

/// The current adjacent, explicitly beamed ABC note run in voice zero.
///
/// ABC whitespace is semantic for beaming: adjacent short notes belong to a group, while a
/// space closes it. The parser keeps the active overlay in voice zero and always closes a run
/// before swapping voices or measures, so note indices remain stable here.
#[derive(Default)]
pub(super) struct AbcBeamRun {
    pub(super) measure: Option<usize>,
    pub(super) note_indices: Vec<usize>,
}

pub(super) fn clear_abc_beam_run(run: &mut AbcBeamRun) {
    run.measure = None;
    run.note_indices.clear();
}

/// Extend the active explicit ABC beam group with the last note in voice zero, or close it when
/// that note is a rest or has a non-beamable duration.
pub(super) fn update_abc_beam_run(staff: &mut Staff, run: &mut AbcBeamRun) {
    let Some(measure_index) = staff.measures.len().checked_sub(1) else {
        clear_abc_beam_run(run);
        return;
    };
    let Some(note_index) = staff.measures[measure_index]
        .voices
        .first()
        .and_then(|voice| voice.len().checked_sub(1))
    else {
        clear_abc_beam_run(run);
        return;
    };

    if !abc_note_is_beamable(&staff.measures[measure_index].voices[0][note_index]) {
        staff.measures[measure_index].voices[0][note_index].beam = BeamState::None;
        clear_abc_beam_run(run);
        return;
    }

    if run.measure != Some(measure_index) {
        clear_abc_beam_run(run);
        run.measure = Some(measure_index);
    }

    if let Some(previous_index) = run.note_indices.last().copied() {
        let voice = &mut staff.measures[measure_index].voices[0];
        voice[previous_index].beam = if run.note_indices.len() == 1 {
            BeamState::Begin
        } else {
            BeamState::Continue
        };
        voice[note_index].beam = BeamState::End;
    }
    run.note_indices.push(note_index);
}

pub(super) fn parse_body_line(line: &str, context: AbcBodyContext<'_>) -> Result<(), Error> {
    let AbcBodyContext {
        score,
        unit_den,
        time,
        current_measure_number,
        note_count,
        pending_tie_end,
        pending_slur_start,
        grace_group_active,
        part_index,
        key_state,
    } = context;
    let staff = match score
        .parts
        .get_mut(part_index)
        .and_then(|part| part.staves.first_mut())
    {
        Some(s) => s,
        None => return Ok(()),
    };

    // Ensure at least one measure exists
    if staff.measures.is_empty() {
        let mut m = Measure::empty(time.numerator, time.denominator);
        *current_measure_number += 1;
        m.number = *current_measure_number;
        m.voices[0].clear();
        m.time_sig = Some(time.clone());
        staff.measures.push(m);
    }

    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut pending_articulations = Vec::new();
    let mut pending_tuplet: PendingAbcTuplet = None;
    // Marks written before a note (chord symbols, dynamics, hairpin starts and ends) attach to
    // the next note or rest the line appends.
    let mut marks = AbcPendingMarks::default();
    let mut last_note = abc_last_note_position(staff);
    // `&` overlays another voice on the bar. The voice being written is kept in slot 0 (where
    // the note readers append) and swapped back into its own slot at the barline.
    let mut overlay = 0usize;
    let mut beam_run = AbcBeamRun::default();

    loop {
        let position = abc_last_note_position(staff);
        if position != last_note {
            last_note = position;
            marks.apply(staff);
        }
        if i >= chars.len() {
            break;
        }
        let ch = chars[i];

        if ch.is_whitespace() {
            clear_abc_beam_run(&mut beam_run);
            i += 1;
            continue;
        }

        if ch == '&' {
            clear_abc_beam_run(&mut beam_run);
            if let Some(measure) = staff.measures.last_mut()
                && overlay + 1 < measure.voices.len()
            {
                measure.voices.swap(0, overlay);
                overlay += 1;
                measure.voices.swap(0, overlay);
            }
            last_note = abc_last_note_position(staff);
            i += 1;
            continue;
        }

        // Quoted text: a chord symbol, or an annotation when it starts with ^ _ < > @.
        if ch == '"' {
            let Some(end) = chars[i + 1..]
                .iter()
                .position(|c| *c == '"')
                .map(|offset| i + 1 + offset)
            else {
                break;
            };
            let text: String = chars[i + 1..end].iter().collect();
            if let Some(annotation) = text.strip_prefix(['^', '_', '<', '>', '@']) {
                if let Some(measure) = staff.measures.last_mut()
                    && !annotation.trim().is_empty()
                {
                    measure.texts.push({
                        let mut value =
                            StyledText::new(TextStyle::Expression, annotation.trim().to_string());
                        value.placement = Some(
                            if text.starts_with('_') {
                                "below"
                            } else {
                                "above"
                            }
                            .to_string(),
                        );
                        value
                    });
                }
            } else if let Some(chord) = parse_abc_chord_symbol(&text) {
                marks.chord_symbol = Some(chord);
            }
            i = end + 1;
            continue;
        }

        // Broken rhythm: `a>b` dots the first note and halves the second, `a<b` the reverse;
        // `>>`/`<<` double it.
        if matches!(ch, '>' | '<') {
            let mut count = 0u8;
            while chars.get(i + usize::from(count)) == Some(&ch) {
                count += 1;
            }
            if let Some(note) = staff
                .measures
                .last_mut()
                .and_then(|measure| measure.voices[0].last_mut())
            {
                apply_abc_broken_rhythm(note, ch == '>', count);
                marks.broken = Some((ch == '<', count));
            }
            i += usize::from(count);
            continue;
        }

        if ch == '%' {
            break;
        }

        if ch == '('
            && let Some((tuplet, count, next_index)) = parse_abc_tuplet(&chars, i)
        {
            pending_tuplet = Some((tuplet, count, count));
            i = next_index;
            continue;
        }

        if ch == '(' {
            *pending_slur_start = true;
            i += 1;
            continue;
        }

        if ch == '{' {
            *grace_group_active = true;
            i += 1;
            continue;
        }
        if ch == '}' {
            *grace_group_active = false;
            i += 1;
            continue;
        }

        // ABC decorations use either !name! or the legacy +name+ spelling.
        // Only decorations with an exact canonical Articulation mapping are
        // consumed here; all others remain visible to loss_diagnostics().
        if (ch == '!' || ch == '+')
            && let Some(end) = chars[i + 1..]
                .iter()
                .position(|character| *character == ch)
                .map(|offset| i + offset + 1)
        {
            let value: String = chars[i + 1..end].iter().collect();
            if let Some(articulation) = abc_decoration_articulation(&value) {
                pending_articulations.push(articulation);
            } else if let Some(dynamic) = Dynamic::from_musicxml_str(value.trim()) {
                marks.dynamic = Some(dynamic);
            } else {
                match value.trim() {
                    "crescendo(" | "<(" => marks.hairpin = Some(HairpinKind::Crescendo),
                    "diminuendo(" | ">(" => marks.hairpin = Some(HairpinKind::Decrescendo),
                    "crescendo)" | "<)" | "diminuendo)" | ">)" => marks.hairpin_end = true,
                    _ => {}
                }
            }
            i = end + 1;
            continue;
        }

        // Bar line. Preserve the boundary on both adjacent measures so a system
        // break can still render a repeat marker at the start of the next row.
        if matches!(ch, '|' | ':')
            && let Some((right_barline, left_barline, next_index)) = parse_barline(&chars, i)
        {
            clear_abc_beam_run(&mut beam_run);
            i = next_index;
            if let Some(measure) = staff.measures.last_mut() {
                measure.voices.swap(0, std::mem::take(&mut overlay));
            }
            last_note = abc_last_note_position(staff);
            // A barline before any note of the bar (a voice opening with `|:`, a line
            // starting with the barline the last one ended with) only marks the bar's start.
            if let Some(m) = staff.measures.last_mut()
                && m.voices.iter().all(Vec::is_empty)
            {
                if !matches!(left_barline, Barline::Normal) {
                    m.barline_left = left_barline;
                }
                continue;
            }
            if let Some(m) = staff.measures.last_mut() {
                finish_abc_measure(m, time.total_beats());
                m.barline_right = right_barline;
            }
            // The next bar opens here even at the end of a line (a tune's next line continues
            // in it); a trailing empty bar is dropped once the tune is read.
            if chars.get(i) != Some(&']') {
                let mut m = Measure::empty(time.numerator, time.denominator);
                *current_measure_number += 1;
                m.number = *current_measure_number;
                m.voices[0].clear();
                m.barline_left = left_barline;
                staff.measures.push(m);
            }
            key_state.clear_accidentals();
            continue;
        }

        // Volta ending marker ([1, [2, ...). ABC commonly places it at the
        // beginning of the ending measure, after the preceding barline. Next to a barline the
        // bracket may be left out: `|1`, `:|2` (ABC 2.1 §4.9).
        let bracketed = ch == '[' && chars.get(i + 1).is_some_and(char::is_ascii_digit);
        let shorthand = ch.is_ascii_digit() && i > 0 && chars[i - 1] == '|';
        if bracketed || shorthand {
            // `[1`, or `[1,2` / `[1-3` for an ending played on several passes.
            let start = i + usize::from(bracketed);
            let mut cursor = start;
            while chars
                .get(cursor)
                .is_some_and(|ch| ch.is_ascii_digit() || matches!(ch, ',' | '-'))
            {
                cursor += 1;
            }
            let passes = acorde_core::VoltaBracket::parse_passes(
                &chars[start..cursor].iter().collect::<String>(),
            );
            if let Some(&number) = passes.first()
                && number > 0
            {
                if let Some(measure) = staff.measures.last_mut() {
                    measure.volta = Some(acorde_core::VoltaBracket {
                        number,
                        kind: "begin".to_string(),
                        numbers: if passes.len() > 1 { passes } else { Vec::new() },
                    });
                }
                i = cursor;
                continue;
            }
        }

        // Inline field [M:…] [L:…]
        if ch == '['
            && i + 1 < chars.len()
            && chars[i + 1] != '"'
            && let Some(rel) = chars[i..].iter().position(|&c| c == ']')
        {
            let end = i + rel;
            let field: String = chars[i + 1..end].iter().collect();
            if let Some(colon) = field.find(':') {
                let fval = field[colon + 1..].trim();
                match &field[..colon] {
                    "L" => {
                        if let Some(d) = fval.split('/').nth(1) {
                            *unit_den = parse_unit_denominator(d, *unit_den)?;
                        }
                    }
                    "M" => {
                        let (numerator, denominator) = parse_meter(fval)?;
                        *time = TimeSignature {
                            numerator,
                            denominator,
                        };
                        if let Some(measure) = staff.measures.last_mut() {
                            measure.time_sig = Some(time.clone());
                        }
                    }
                    "Q" => {
                        if let (Some(bpm), Some(measure)) =
                            (parse_abc_tempo(fval), staff.measures.last_mut())
                        {
                            measure.tempo = Some(bpm);
                        }
                    }
                    "K" => {
                        let (key_text, clef) = split_abc_clef(fval)?;
                        let (fifths, mode) = parse_key(&key_text);
                        key_state.set_key(KeySignature { fifths, mode });
                        if let Some(measure) = staff.measures.last_mut() {
                            measure.key_sig = Some(key_state.key_signature.clone());
                        }
                        if let Some(clef) = clef {
                            if let Some(measure) = staff.measures.last_mut() {
                                measure.clef = Some(clef);
                            } else {
                                staff.clef = clef;
                            }
                        }
                    }
                    _ => {}
                }
                i = end + 1;
                continue;
            }
            // No colon — not an inline field; fall through to chord handler
        }

        // Chord bracket [CEG]
        if ch == '['
            && append_abc_chord_note(
                &chars,
                &mut i,
                staff,
                *unit_den,
                *grace_group_active,
                note_count,
                pending_tie_end,
                pending_slur_start,
                &mut pending_articulations,
                &mut pending_tuplet,
                &key_state.key_signature,
                &mut key_state.accidentals[overlay],
            )?
        {
            update_abc_beam_run(staff, &mut beam_run);
            continue;
        }

        // Rest (`x`/`X` are invisible rests)
        if matches!(ch, 'z' | 'Z' | 'x' | 'X')
            && append_abc_rest_note(
                &chars,
                &mut i,
                staff,
                AbcRestTiming {
                    unit_den: *unit_den,
                    measure_beats: time.total_beats(),
                },
                note_count,
                &mut pending_articulations,
                &mut pending_tuplet,
            )?
        {
            update_abc_beam_run(staff, &mut beam_run);
            continue;
        }

        if append_abc_pitched_note(
            &chars,
            &mut i,
            staff,
            *unit_den,
            *grace_group_active,
            &mut AbcPendingNoteState {
                note_count,
                pending_tie_end,
                pending_slur_start,
                pending_articulations: &mut pending_articulations,
                pending_tuplet: &mut pending_tuplet,
                key_signature: &key_state.key_signature,
                accidentals: &mut key_state.accidentals[overlay],
            },
        )? {
            update_abc_beam_run(staff, &mut beam_run);
            continue;
        }
        i += 1;
    }
    if let Some(measure) = staff.measures.last_mut() {
        measure.voices.swap(0, overlay);
    }

    Ok(())
}

/// Marks read before a note, waiting for the note they belong to.
#[derive(Default)]
pub(super) struct AbcPendingMarks {
    pub(super) chord_symbol: Option<ChordSymbol>,
    pub(super) dynamic: Option<Dynamic>,
    pub(super) hairpin: Option<HairpinKind>,
    pub(super) hairpin_end: bool,
    /// The second note of a broken-rhythm pair: (lengthen, count).
    pub(super) broken: Option<(bool, u8)>,
}

impl AbcPendingMarks {
    pub(super) fn apply(&mut self, staff: &mut Staff) {
        let Some(note) = staff
            .measures
            .last_mut()
            .and_then(|measure| measure.voices[0].last_mut())
        else {
            return;
        };
        if let Some(chord) = self.chord_symbol.take() {
            note.chord_symbol = Some(chord);
        }
        if let Some(dynamic) = self.dynamic.take() {
            note.dynamic = Some(dynamic);
        }
        if std::mem::take(&mut self.hairpin_end) {
            note.hairpin_end = true;
        }
        if let Some(kind) = self.hairpin.take() {
            note.hairpin_start = Some(kind);
        }
        if let Some((lengthen, count)) = self.broken.take() {
            apply_abc_broken_rhythm(note, lengthen, count);
        }
    }
}
