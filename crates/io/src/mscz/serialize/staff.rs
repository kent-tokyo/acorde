//! The parts of one `<Staff>`: its type, each bar's opening, signatures and voices.

use super::*;

/// `<StaffType>` for tablature and for a staff without five lines.
pub(super) fn write_staff_type(xml: &mut String, staff: &Staff) -> Result<(), Error> {
    if let Some(tab) = &staff.tablature {
        write!(
            xml,
            "<StaffType group=\"tab\"><lines>{}</lines><StringData>",
            tab.lines
        )
        .map_err(fmt_error)?;
        for tuning in tab.tuning_midi.iter().take(tab.lines as usize) {
            write!(xml, "<string>{tuning}</string>").map_err(fmt_error)?;
        }
        xml.push_str("</StringData></StaffType>");
    } else if staff.presentation.lines != 5 {
        write!(
            xml,
            "<StaffType group=\"pitched\"><lines>{}</lines></StaffType>",
            staff.presentation.lines
        )
        .map_err(fmt_error)?;
    }
    Ok(())
}

/// The `<Measure>` start tag and its layout breaks.
pub(super) fn open_measure(
    xml: &mut String,
    measure: &acorde_core::Measure,
    measure_index: usize,
) -> Result<(), Error> {
    // A short opening measure numbered 0 is an authored pickup. Other zeroes
    // can come from unnumbered Measure::empty values and remain sequential.
    let number = if measure.number == 0 && (measure_index != 0 || measure.actual_length.is_none()) {
        measure_index as u32 + 1
    } else {
        measure.number
    };
    match measure
        .actual_length
        .filter(|length| length.beats().is_some())
    {
        // MuseScore stores a pickup or irregular bar length as `len="n/d"`.
        Some(length) => write!(
            xml,
            "<Measure number=\"{number}\" len=\"{}/{}\">",
            length.numerator, length.denominator
        )
        .map_err(fmt_error)?,
        None => write!(xml, "<Measure number=\"{number}\">").map_err(fmt_error)?,
    }
    for (present, subtype) in [
        (measure.system_break, "line"),
        (measure.page_break, "page"),
        (measure.section_break, "section"),
    ] {
        if present {
            write!(
                xml,
                "<LayoutBreak><subtype>{subtype}</subtype></LayoutBreak>"
            )
            .map_err(fmt_error)?;
        }
    }
    Ok(())
}

/// Repeat barlines and the measure-repeat count.
pub(super) fn write_repeats(xml: &mut String, measure: &acorde_core::Measure) -> Result<(), Error> {
    // Repeat barlines are measure properties in MuseScore.
    if matches!(
        measure.barline_left,
        acorde_core::Barline::RepeatStart | acorde_core::Barline::RepeatBoth
    ) {
        xml.push_str("<startRepeat/>");
    }
    if matches!(
        measure.barline_right,
        acorde_core::Barline::RepeatEnd | acorde_core::Barline::RepeatBoth
    ) {
        xml.push_str("<endRepeat>2</endRepeat>");
    }
    if let Some(count) = measure.measure_repeat {
        write!(xml, "<measureRepeatCount>{count}</measureRepeatCount>").map_err(fmt_error)?;
    }
    Ok(())
}

/// The volta that begins at this bar.
pub(super) fn write_volta_start(
    xml: &mut String,
    staff: &Staff,
    volta_spans: &[(usize, usize, u8)],
    measure_index: usize,
) -> Result<(), Error> {
    if let Some(&(start, end, number)) = volta_spans
        .iter()
        .find(|(start, _, _)| *start == measure_index)
    {
        // A one-bar completed ending in the last bar has no following bar to close it.
        // An open `begin` in that bar still needs `<next>` so it does not reparse as
        // `begin_end` (the target bar need not exist in this staff).
        let completed_last_bar = start == end
            && end + 1 == staff.measures.len()
            && staff.measures[start]
                .volta
                .as_ref()
                .is_some_and(|volta| volta.kind == "begin_end");
        let next = if completed_last_bar {
            String::new()
        } else {
            format!(
                "<next><location><measures>{}</measures></location></next>",
                end + 1 - start
            )
        };
        // An ending for several passes: `1.–3.` over `<endings>1,2,3</endings>`.
        let passes = staff.measures[start]
            .volta
            .as_ref()
            .map_or_else(|| vec![number], acorde_core::VoltaBracket::passes);
        let endings = passes
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let text = passes
            .iter()
            .map(|pass| format!("{pass}."))
            .collect::<Vec<_>>()
            .join(" ");
        let hook = if staff.measures.get(end).is_some_and(|m| m.volta_discontinue) {
            ""
        } else {
            "<endHookType>1</endHookType>"
        };
        write!(
            xml,
            "<Spanner type=\"Volta\"><Volta>{hook}<beginText>{text}</beginText><endings>{endings}</endings></Volta>{next}</Spanner>"
        )
        .map_err(fmt_error)?;
    }
    Ok(())
}

/// Key, time and clef signatures, tempo, rehearsal mark, navigation and texts.
#[allow(clippy::too_many_arguments)]
pub(super) fn write_signatures(
    xml: &mut String,
    measure: &acorde_core::Measure,
    measure_index: usize,
    id: usize,
    default_time: &acorde_core::TimeSignature,
    score: &Score,
    clef_in_effect: &mut Clef,
    (bar_numerator, bar_denominator): (u32, u32),
) -> Result<(), Error> {
    if let Some(key) = &measure.key_sig {
        write!(
            xml,
            "<KeySig><accidental>{}</accidental><mode>{}</mode></KeySig>",
            key.fifths,
            escape(&key.mode)
        )
        .map_err(fmt_error)?;
    }
    if let Some(time) = measure.time_sig.as_ref().or_else(|| {
        (measure_index == 0 && (default_time.numerator != 4 || default_time.denominator != 4))
            .then_some(default_time)
    }) {
        write!(
            xml,
            "<TimeSig>{}{}<sigN>{}</sigN><sigD>{}</sigD></TimeSig>",
            if measure.time_sig_hidden {
                "<visible>0</visible>"
            } else {
                ""
            },
            match (measure.time_symbol, time.numerator, time.denominator) {
                (Some(acorde_core::TimeSymbol::Common), 4, 4) => "<subtype>1</subtype>",
                (Some(acorde_core::TimeSymbol::Cut), 2, 2)
                | (Some(acorde_core::TimeSymbol::Cut), 4, 2) => "<subtype>2</subtype>",
                _ => "",
            },
            time.numerator,
            time.denominator
        )
        .map_err(fmt_error)?;
    }
    if let Some(clef) = &measure.clef {
        *clef_in_effect = clef.clone();
        write!(
            xml,
            "<Clef><concertClefType>{}</concertClefType></Clef>",
            clef_name(clef)
        )
        .map_err(fmt_error)?;
    }
    let opening_mark = measure
        .metronome_mark
        .as_ref()
        .filter(|mark| mark.position_beats.is_none_or(|at| at <= 1e-9));
    // Words with only a playback tempo print as words (the StaffText below), not as a
    // metronome mark: the tempo stays hidden, as MusicXML's words with `<sound tempo>`.
    let words_only = opening_mark.is_none() && measure.tempo_text.is_some();
    if let Some(bpm) = measure
        .tempo
        .map(f64::from)
        .or_else(|| opening_mark.map(metronome_qpm))
    {
        if words_only {
            write!(
                xml,
                "<Tempo><tempo>{:.6}</tempo><visible>0</visible></Tempo>",
                bpm / 60.0
            )
            .map_err(fmt_error)?;
        } else {
            write_tempo(xml, bpm, opening_mark)?;
        }
    }
    // Without a first-bar tempo, the score tempo opens the first staff hidden, as
    // MusicXML's bare `<sound tempo>`; the parser restores it to the settings only.
    if id == 1 && measure_index == 0 && measure.tempo.is_none() {
        write!(
            xml,
            "<Tempo><tempo>{:.6}</tempo><visible>0</visible></Tempo>",
            score.settings.tempo_bpm as f64 / 60.0
        )
        .map_err(fmt_error)?;
    }
    if let Some(label) = &measure.rehearsal {
        write!(
            xml,
            "<RehearsalMark><text>{}</text></RehearsalMark>",
            escape(label)
        )
        .map_err(fmt_error)?;
    }
    if let Some(mark) = measure.navigation.as_deref()
        && !is_later(measure.navigation_position_beats)
    {
        xml.push_str(&mscx_navigation(mark));
    }
    for styled in &measure.texts {
        if styled.metronome.is_none() && !is_later(styled.position_beats) {
            write_styled_text(xml, styled)?;
        }
    }
    // MusicXML import keeps the first words both as the bar's expression text and as a
    // styled text; write them once.
    if let Some(text) = measure
        .expression_text
        .as_ref()
        .filter(|text| !measure.texts.iter().any(|styled| &styled.text == *text))
    {
        write_styled_text(
            xml,
            &acorde_core::StyledText::new(acorde_core::TextStyle::Expression, text.clone()),
        )?;
    }
    if let Some(count) = measure.measure_repeat {
        // MuseScore stores the repeat sign instead of the repeated notes.
        write!(
            xml,
            "<MeasureRepeat><subtype>{count}</subtype><durationType>measure</durationType><duration>{bar_numerator}/{bar_denominator}</duration></MeasureRepeat>"
        )
        .map_err(fmt_error)?;
    }
    Ok(())
}

/// The chords and rests of one voice, with the marks, switches and clefs between them.
#[allow(clippy::too_many_arguments)]
pub(super) fn write_voice(
    xml: &mut String,
    staff: &Staff,
    measure: &acorde_core::Measure,
    (measure_index, voice_index): (usize, usize),
    voice: &[Note],
    staff_in_part: usize,
    clef_in_effect: &Clef,
    span_marks: &std::collections::HashMap<NoteKey, SpanMarks>,
    tie_locations: &std::collections::HashMap<TieNoteKey, TieLocations>,
    (score, part_index): (&Score, usize),
) -> Result<(), Error> {
    // Mid-bar clef changes go in the first voice before the note they precede.
    let mut clefs = if voice_index == 0 {
        measure.mid_clefs.iter().peekable()
    } else {
        [].iter().peekable()
    };
    let mut beats = 0.0;
    let mut switches: Vec<_> = measure
        .channel_switches
        .iter()
        .filter(|switch| switch.voice == voice_index && switch.position_beats.is_finite())
        .collect();
    switches.sort_by(|a, b| a.position_beats.total_cmp(&b.position_beats));
    let mut next_switch = 0;
    // MuseScore brackets a tuplet's chords and rests between `<Tuplet>` and
    // `<endTuplet/>`.
    let tuplets = crate::tuplet_groups(voice);
    let placed = if voice_index == 0 {
        placed_marks(measure)?
    } else {
        Vec::new()
    };
    let mut placed = placed.iter().peekable();
    // Acorde beams unmarked notes on import, as MuseScore does, so a voice with authored
    // beams has to say which of its short notes are flagged.
    let authored_beams = voice.iter().any(|note| note.beam != BeamState::None);
    for (note_index, note) in voice.iter().enumerate() {
        while let Some((at, markup)) =
            placed.next_if(|(at, _)| *at < beats + note.beats() - 1e-9 && !note.is_grace)
        {
            write_at(xml, markup, *at, beats);
        }
        while let Some(switch) = switches
            .get(next_switch)
            .filter(|switch| switch.position_beats <= beats + 1e-9)
        {
            write_channel_switch(xml, switch, beats)?;
            next_switch += 1;
        }
        if let Some(tuplet) = note
            .tuplet
            .as_ref()
            .filter(|_| tuplets.iter().any(|&(start, _)| start == note_index))
        {
            write!(
                xml,
                "<Tuplet><normalNotes>{}</normalNotes><actualNotes>{}</actualNotes><baseNote>{}</baseNote></Tuplet>",
                tuplet.normal_notes,
                tuplet.actual_notes,
                duration_name(&note.duration)
            )
            .map_err(fmt_error)?;
        }
        while let Some(change) =
            clefs.next_if(|change| change.offset.beats().unwrap_or(0.0) <= beats + 1e-9)
        {
            write!(
                xml,
                "<Clef><concertClefType>{}</concertClefType></Clef>",
                clef_name(&change.clef)
            )
            .map_err(fmt_error)?;
        }
        // MuseScore draws a verse-1 extender over the lyric's `ticks_f`: this
        // note and the following ones of the melisma within the bar.
        let melisma = note
            .lyric
            .as_ref()
            .filter(|lyric| lyric.extend)
            .and_then(|_| {
                let following: f64 = voice[note_index + 1..]
                    .iter()
                    .take_while(|next| !next.is_rest && next.lyric.is_none())
                    .map(Note::beats)
                    .sum();
                acorde_core::MeasureLength::from_beats(note.beats() + following)
            });
        let marks = span_marks.get(&(measure_index, voice_index, note_index));
        if let Some(marks) = marks {
            xml.push_str(&marks.before);
        }
        let flagged = authored_beams
            && note.beam == BeamState::None
            && !note.is_rest
            && !note.is_grace
            && !note.explicit_unbeamed
            && note.beats() < 1.0;
        let flagged_note;
        let written = if flagged {
            let mut copy = note.clone();
            copy.explicit_unbeamed = true;
            flagged_note = copy;
            &flagged_note
        } else {
            note
        };
        write_note(
            xml,
            written,
            melisma,
            marks,
            (staff_in_part, clef_middle_step(clef_in_effect)),
            (staff.transpose_semitones, &score.parts[part_index]),
            (
                (measure_index, voice_index, note_index, beats),
                tie_locations,
            ),
        )?;
        if tuplets.iter().any(|&(_, end)| end == note_index) {
            xml.push_str("<endTuplet/>");
        }
        if let Some(marks) = marks {
            xml.push_str(&marks.after);
        }
        if !note.is_grace {
            beats += note.beats();
        }
    }
    for (at, markup) in placed {
        write_at(xml, markup, *at, beats);
    }
    for switch in switches
        .iter()
        .skip(next_switch)
        .filter(|switch| switch.position_beats <= beats + 1e-9)
    {
        write_channel_switch(xml, switch, beats)?;
    }
    Ok(())
}
