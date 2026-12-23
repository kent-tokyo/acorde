use super::*;

// ── serializer ────────────────────────────────────────────────────────────────

/// Serialize a [`Score`] to ABC Notation.
///
/// Only the first part and voice 0 are included.
/// Uses `L:1/4` (quarter note as unit length) throughout.
pub fn serialize_abc(score: &Score) -> Result<String, Error> {
    // Export reads span endpoints from note flags; include spans held only as typed spanners.
    let materialized = score.with_legacy_spanner_flags();
    let score: &Score = &materialized;
    let mut out = String::new();

    out.push_str("X:1\n");
    out.push_str(&format!("T:{}\n", score.metadata.title));
    if !score.metadata.composer.is_empty() {
        out.push_str(&format!("C:{}\n", score.metadata.composer));
    }
    let ts = &score.settings.time_signature;
    out.push_str(&format!("M:{}/{}\n", ts.numerator, ts.denominator));
    out.push_str("L:1/4\n");
    out.push_str(&format!("Q:1/4={}\n", score.settings.tempo_bpm));
    let key_name = fifths_to_abc_key(
        score.settings.key_signature.fifths,
        &score.settings.key_signature.mode,
    );
    out.push_str(&format!("K:{}\n", key_name));

    if score.parts.is_empty() {
        return Ok(out);
    }

    // Every staff is its own ABC voice; a single-staff score needs no `V:` field.
    let voice_count: usize = score.parts.iter().map(|part| part.staves.len()).sum();
    let mut voice_number = 0usize;

    for (i, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            voice_number += 1;
            if voice_count > 1 || !matches!(staff.clef, Clef::Treble) {
                out.push_str(&format!("V:{voice_number}"));
                if staff_index == 0 && !part.name.trim().is_empty() {
                    out.push_str(&format!(" name=\"{}\"", part.name.replace('"', "'")));
                }
                match &staff.clef {
                    Clef::Bass => out.push_str(" clef=bass"),
                    Clef::Alto => out.push_str(" clef=alto"),
                    Clef::Tenor => out.push_str(" clef=tenor"),
                    Clef::Soprano => out.push_str(" clef=soprano"),
                    Clef::MezzoSoprano => out.push_str(" clef=mezzosoprano"),
                    Clef::Baritone => out.push_str(" clef=baritone"),
                    // ABC's `treble-8` does not agree between tools on whether it moves the
                    // notes, so octave clefs are written plain (the pitches stay exact).
                    Clef::Bass8vb | Clef::Bass8va => out.push_str(" clef=bass"),
                    Clef::AbcMiddle { base, middle } => {
                        write_abc_clef_property(&mut out, base);
                        out.push_str(&format!(" middle={}", pitch_to_abc(middle)));
                    }
                    _ => {}
                }
                out.push('\n');
            }
            write_abc_staff(&mut out, staff, i, &score.settings.key_signature)?;
        }
    }

    Ok(out)
}

pub(super) fn write_abc_clef_property(out: &mut String, clef: &Clef) {
    match clef {
        Clef::Bass => out.push_str(" clef=bass"),
        Clef::Alto => out.push_str(" clef=alto"),
        Clef::Tenor => out.push_str(" clef=tenor"),
        Clef::Soprano => out.push_str(" clef=soprano"),
        Clef::MezzoSoprano => out.push_str(" clef=mezzosoprano"),
        Clef::Baritone => out.push_str(" clef=baritone"),
        Clef::Bass8vb | Clef::Bass8va => out.push_str(" clef=bass"),
        Clef::AbcMiddle { base, middle } => {
            write_abc_clef_property(out, base);
            out.push_str(&format!(" middle={}", pitch_to_abc(middle)));
        }
        Clef::Treble | Clef::Treble8vb | Clef::Treble8va | Clef::Percussion => {
            out.push_str(" clef=treble")
        }
        _ => out.push_str(" clef=treble"),
    }
}

/// One staff's bars as an ABC voice line (voice 1 only), followed by its lyrics.
pub(super) fn write_abc_staff(
    out: &mut String,
    staff: &Staff,
    part_index: usize,
    opening_key: &KeySignature,
) -> Result<(), Error> {
    let mut open_hairpin: Option<HairpinKind> = None;
    let mut overlay_hairpins: [Option<HairpinKind>; 4] = [None; 4];
    let mut active_key = opening_key.clone();
    for (measure_index, measure) in staff.measures.iter().enumerate() {
        if let Some(volta) = &measure.volta
            && matches!(volta.kind.as_str(), "begin" | "begin_end")
        {
            let passes = volta
                .passes()
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(",");
            out.push_str(&format!("[{passes} "));
        }
        if measure_index == 0 && !matches!(measure.barline_left, Barline::Normal) {
            out.push_str(barline_to_abc(&measure.barline_left));
        }
        // Meter and key/clef changes are inline fields. A clef-only change still repeats the
        // active key because ABC's `K:` field supplies both pieces of information.
        if let Some(bpm) = measure.tempo {
            out.push_str(&format!("[Q:1/4={bpm}]"));
        }
        if measure_index > 0
            && let Some(time) = &measure.time_sig
        {
            out.push_str(&format!("[M:{}/{}]", time.numerator, time.denominator));
        }
        if measure.key_sig.is_some() || measure.clef.is_some() {
            let key = measure.key_sig.as_ref().unwrap_or(&active_key);
            out.push_str(&format!("[K:{}", fifths_to_abc_key(key.fifths, &key.mode)));
            if let Some(clef) = &measure.clef {
                write_abc_clef_property(out, clef);
            }
            out.push(']');
            active_key = key.clone();
        }
        for text in &measure.texts {
            if matches!(
                text.style,
                TextStyle::Expression | TextStyle::Technique | TextStyle::Generic
            ) {
                let place = if text.placement.as_deref() == Some("below") {
                    '_'
                } else {
                    '^'
                };
                out.push_str(&format!("\"{place}{}\"", text.text.replace('"', "'")));
            }
        }
        let Some(notes) = measure.voices.first() else {
            return Err(Error::Abc(format!(
                "part {} measure {} has no voice 1",
                part_index + 1,
                measure_index + 1
            )));
        };
        // A bar with nothing in it still needs content, or its two barlines read as one `||`.
        if notes.is_empty() {
            out.push('X');
        }
        write_abc_notes(out, notes, &mut open_hairpin);
        // Further voices of the bar are ABC voice overlays (`&`).
        for (voice_index, voice) in measure.voices.iter().enumerate().skip(1) {
            if !voice.is_empty() {
                out.push_str(" & ");
                write_abc_notes(out, voice, &mut overlay_hairpins[voice_index]);
            }
        }
        // A repeat starting on the next bar is written in this bar's closing barline.
        let next_opens_repeat = staff.measures.get(measure_index + 1).is_some_and(|next| {
            matches!(
                next.barline_left,
                Barline::RepeatStart | Barline::RepeatBoth
            )
        });
        out.push_str(match (&measure.barline_right, next_opens_repeat) {
            (Barline::RepeatEnd | Barline::RepeatBoth, true) => "::",
            (_, true) => "|:",
            (right, false) => barline_to_abc(right),
        });
    }
    out.push('\n');
    let lyric_tokens = staff
        .measures
        .iter()
        .filter_map(|measure| measure.voices.first())
        .flat_map(|voice| voice.iter())
        .filter(|note| !note.is_rest)
        .map(|note| {
            note.lyric
                .as_ref()
                .map_or_else(|| "*".to_string(), abc_lyric_token)
        })
        .collect::<Vec<_>>();
    // Further verses follow as further `w:` lines (after verse 1, even an empty one).
    let last_verse = staff
        .measures
        .iter()
        .filter_map(|measure| measure.voices.first())
        .flat_map(|voice| voice.iter())
        .flat_map(|note| note.additional_lyrics.iter().map(|entry| entry.verse))
        .max()
        .unwrap_or(1);
    if last_verse > 1 || lyric_tokens.iter().any(|token| token != "*") {
        out.push_str("w:");
        for token in lyric_tokens {
            out.push(' ');
            out.push_str(&token);
        }
        out.push('\n');
    }

    for verse in 2..=last_verse {
        out.push_str("w:");
        for note in staff
            .measures
            .iter()
            .filter_map(|measure| measure.voices.first())
            .flat_map(|voice| voice.iter())
            .filter(|note| !note.is_rest)
        {
            out.push(' ');
            match note
                .additional_lyrics
                .iter()
                .find(|entry| entry.verse == verse)
            {
                Some(entry) => out.push_str(&abc_lyric_token(&entry.lyric)),
                None => out.push('*'),
            }
        }
        out.push('\n');
    }
    Ok(())
}

/// A voice's notes in ABC, tuplets bracketed, each with the marks written before it.
pub(super) fn write_abc_notes(
    out: &mut String,
    notes: &[Note],
    open_hairpin: &mut Option<HairpinKind>,
) {
    let groups = acorde_core::tuplet_group_ranges(notes);
    let mut note_index = 0;
    while note_index < notes.len() {
        let emit_len = if let Some((_, last)) =
            groups.iter().find(|(first, _)| *first == note_index)
            && let Some(tuplet) = &notes[note_index].tuplet
        {
            let group_len = *last - note_index + 1;
            let written_count = notes[note_index..=*last]
                .iter()
                .filter(|note| !note.is_grace)
                .count();
            if abc_tuplet_group_is_complete(notes, note_index, *last, tuplet) {
                out.push_str(&format!(
                    "({}:{}:{}",
                    tuplet.actual_notes, tuplet.normal_notes, written_count
                ));
                group_len
            } else {
                1
            }
        } else {
            1
        };
        for note in &notes[note_index..note_index + emit_len] {
            out.push_str(&abc_note_marks(note, open_hairpin));
            out.push_str(&note_to_abc(note));
        }
        note_index += emit_len;
    }
}

pub(super) fn abc_tuplet_group_is_complete(
    notes: &[Note],
    first: usize,
    last: usize,
    tuplet: &TupletInfo,
) -> bool {
    let group = &notes[first..=last];
    if group.iter().filter(|note| !note.is_grace).count() < 2 || tuplet.actual_notes == 0 {
        return false;
    }
    if group.iter().any(|note| note.tuplet_boundary.is_some()) {
        return matches!(
            notes[first].tuplet_boundary,
            Some(TupletBoundary::Start | TupletBoundary::StartStop)
        ) && matches!(
            notes[last].tuplet_boundary,
            Some(TupletBoundary::Stop | TupletBoundary::StartStop)
        );
    }
    let written: u64 = group
        .iter()
        .filter(|note| !note.is_grace)
        .map(|note| {
            let (numerator, denominator) = note.duration.as_fraction();
            let base = 4096 * u64::from(numerator) / u64::from(denominator.max(1));
            let dots = u32::from(note.dot_count.min(4));
            base * ((1u64 << (dots + 1)) - 1) / (1u64 << dots)
        })
        .sum();
    let count = u64::from(tuplet.actual_notes);
    let unit = written / count;
    written.is_multiple_of(count) && unit > 0 && unit.is_power_of_two() && unit <= 4096
}

/// Marks ABC writes before a note: its chord symbol, a hairpin ending on it, its dynamic, and
/// a hairpin starting on it.
pub(super) fn abc_note_marks(note: &Note, open_hairpin: &mut Option<HairpinKind>) -> String {
    let mut marks = String::new();
    if let Some(chord) = &note.chord_symbol {
        marks.push_str(&format!("\"{}\"", chord.display_text().replace('"', "'")));
    }
    if note.hairpin_end
        && let Some(kind) = open_hairpin.take()
    {
        marks.push_str(match kind {
            HairpinKind::Crescendo => "!<)!",
            _ => "!>)!",
        });
    }
    if let Some(dynamic) = &note.dynamic {
        marks.push_str(&format!("!{}!", dynamic.to_musicxml_str()));
    }
    if let Some(kind) = note.hairpin_start {
        marks.push_str(match kind {
            HairpinKind::Crescendo => "!<(!",
            _ => "!>(!",
        });
        *open_hairpin = Some(kind);
    }
    marks
}

pub(super) fn abc_lyric_token(lyric: &acorde_core::Lyric) -> String {
    let text = lyric.text.replace(' ', "~");
    match lyric.syllabic.as_str() {
        "begin" => format!("{text}-"),
        "middle" => format!("-{text}-"),
        "end" => format!("-{text}"),
        _ => text,
    }
}

pub(super) fn barline_to_abc(barline: &Barline) -> &'static str {
    match barline {
        Barline::Double => "||",
        Barline::RepeatStart => "|:",
        Barline::RepeatEnd => ":|",
        Barline::RepeatBoth => "::",
        Barline::Final => "|]",
        Barline::Invisible | Barline::Normal | Barline::Dashed | Barline::Dotted => "|",
        _ => "|",
    }
}

pub(super) fn abc_barline_is_exact(barline: &Barline) -> bool {
    matches!(
        barline,
        Barline::Normal
            | Barline::Double
            | Barline::Final
            | Barline::RepeatStart
            | Barline::RepeatEnd
            | Barline::RepeatBoth
    )
}

pub(super) fn abc_note_export_losses(
    notes: &[Note],
    note_index: usize,
    note_path: &str,
    tuplet_groups: &[(usize, usize)],
) -> Vec<(String, String, &'static str)> {
    let note = &notes[note_index];
    let mut losses = Vec::new();
    for pitch_index in 0..note.pitches.len() {
        if note.accidental_display(pitch_index) == acorde_core::AccidentalDisplay::Explicit {
            losses.push((
                format!("{note_path}/accidental-display/{}", pitch_index + 1),
                "Explicit".to_string(),
                "ABC export does not retain the explicitly written accidental role",
            ));
        }
    }
    if let Some((_, last)) = tuplet_groups.iter().find(|(first, _)| *first == note_index)
        && let Some(tuplet) = note.tuplet.as_ref()
    {
        let group_len = notes[note_index..=*last]
            .iter()
            .filter(|note| !note.is_grace)
            .count();
        if !abc_tuplet_group_is_complete(notes, note_index, *last, tuplet) {
            losses.push((
                format!("{note_path}/tuplet"),
                format!(
                    "{}:{}:{} notes",
                    tuplet.actual_notes, tuplet.normal_notes, group_len
                ),
                "ABC export cannot preserve an incomplete tuplet group",
            ));
        }
    }
    for (field, present, value, reason) in [
        (
            "hairpin-placement",
            note.hairpin_above.is_some(),
            format!("{:?}", note.hairpin_above),
            "ABC export does not retain authored hairpin placement",
        ),
        (
            "placement",
            note.offset_x.is_some()
                || note.offset_y.is_some()
                || note.relative_x.is_some()
                || note.relative_y.is_some(),
            format!(
                "offset_x={:?},offset_y={:?},relative_x={:?},relative_y={:?}",
                note.offset_x, note.offset_y, note.relative_x, note.relative_y
            ),
            "ABC export does not emit MusicXML note placement offsets",
        ),
        (
            "note_head",
            !matches!(note.note_head, acorde_core::NoteHead::Normal),
            format!("{:?}", note.note_head),
            "ABC export does not emit alternate notehead shapes",
        ),
        (
            "is_unpitched",
            note.is_unpitched,
            "true".to_string(),
            "ABC export does not emit unpitched note semantics",
        ),
        (
            "is_cue",
            note.is_cue,
            "true".to_string(),
            "ABC export does not emit cue-note semantics",
        ),
    ] {
        if present {
            losses.push((format!("{note_path}/{field}"), value, reason));
        }
    }
    if let Some(harmony_type) = note
        .chord_symbol
        .as_ref()
        .and_then(|chord| chord.harmony_type.as_ref())
    {
        losses.push((
            format!("{note_path}/chord-symbol/harm@type"),
            harmony_type.clone(),
            "ABC export does not represent MEI harm@type metadata",
        ));
    }
    if let Some(chord_ref) = note
        .chord_symbol
        .as_ref()
        .and_then(|chord| chord.chord_ref.as_ref())
    {
        losses.push((
            format!("{note_path}/chord-symbol/harm@chordref"),
            chord_ref.clone(),
            "ABC export does not represent MEI harm@chordref metadata",
        ));
    }
    if note.tab_position.is_some() || !note.tab_positions.is_empty() {
        losses.push((
            format!("{note_path}/tablature"),
            "position(s) present".to_string(),
            "ABC exporter does not emit string/fret tablature positions",
        ));
    }
    if note.guitar_technique.is_some() {
        losses.push((
            format!("{note_path}/technique"),
            "guitar technique present".to_string(),
            "ABC exporter does not emit guitar-specific techniques",
        ));
    }
    for (pitch_index, pitch) in note.pitches.iter().enumerate() {
        let abc_pitch_supported = matches!(
            (pitch.alter, pitch.microtone_cents),
            (-2..=2, 0) | (0, 50 | -50)
        );
        if !abc_pitch_supported {
            losses.push((
                format!("{note_path}/pitch/{}", pitch_index + 1),
                format!(
                    "alter={},microtone_cents={}",
                    pitch.alter, pitch.microtone_cents
                ),
                "ABC exporter supports only double-accidental semitones and pure quarter-tone spellings",
            ));
        }
    }
    let unsupported_articulations = note
        .articulations
        .iter()
        .filter(|articulation| abc_articulation_decoration(articulation).is_none())
        .count();
    if unsupported_articulations > 0 {
        losses.push((
            format!("{note_path}/articulations"),
            unsupported_articulations.to_string(),
            "ABC export does not represent every note articulation",
        ));
    }
    losses
}

pub(super) fn abc_volta_round_trips(staff: &Staff, index: usize) -> bool {
    let measures = &staff.measures;
    let Some(volta) = &measures[index].volta else {
        return true;
    };
    if volta.kind == "begin" {
        return true;
    }
    // A closure can be reconstructed only where the ABC parser would infer
    // one: at a repeat/final barline, before another ending, or at tune end.
    let closes_here = matches!(
        measures[index].barline_right,
        Barline::RepeatEnd | Barline::RepeatBoth | Barline::Final
    ) || index + 1 == measures.len()
        || measures[index + 1]
            .volta
            .as_ref()
            .is_some_and(|next| matches!(next.kind.as_str(), "begin" | "begin_end"));
    match volta.kind.as_str() {
        "begin_end" => closes_here,
        "end" => {
            let start = measures[..index].iter().rposition(|measure| {
                measure
                    .volta
                    .as_ref()
                    .is_some_and(|prior| prior.kind == "begin")
            });
            closes_here
                && start.is_some_and(|start| {
                    measures[start]
                        .volta
                        .as_ref()
                        .is_some_and(|prior| prior.passes() == volta.passes())
                        && !measures[start..index].iter().any(|measure| {
                            matches!(
                                measure.barline_right,
                                Barline::RepeatEnd | Barline::RepeatBoth | Barline::Final
                            )
                        })
                })
        }
        _ => false,
    }
}

/// Report canonical score data that the deliberately small ABC exporter cannot emit.
pub fn export_loss_diagnostics(score: &Score) -> Vec<Diagnostic> {
    const MAX_DIAGNOSTICS: usize = 1_024;
    let mut diagnostics = crate::report::lyric_placement_export_losses(score, "abc");
    let mut push = |path: String, value: String, reason: &str| {
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        let mut diagnostic = Diagnostic::warning("abc.export-unsupported-field", reason);
        diagnostic.source_location = Some(path);
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    };

    for (definition_index, definition) in score.chord_definitions.iter().enumerate() {
        push(
            format!("/score/chord-definitions/{}", definition_index + 1),
            definition
                .id
                .clone()
                .or_else(|| definition.label.clone())
                .unwrap_or_else(|| "present".to_string()),
            "ABC export does not represent MEI chord definitions",
        );
    }

    for (part_index, part) in score.parts.iter().enumerate() {
        let part_path = format!("/score/part/{}", part_index + 1);
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let clef = match &staff.clef {
                Clef::AbcMiddle { base, .. } => base.as_ref(),
                clef => clef,
            };
            let written = match clef {
                Clef::Treble8vb => "treble-8vb",
                Clef::Treble8va => "treble-8va",
                Clef::Bass8vb => "bass-8vb",
                Clef::Bass8va => "bass-8va",
                Clef::Percussion => "percussion",
                _ => continue,
            };
            push(
                format!("{part_path}/staff/{}/clef", staff_index + 1),
                written.to_string(),
                "ABC export writes octave and percussion clefs as plain treble or bass clefs",
            );
        }
        let figured_group_measures = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .filter(|measure| {
                measure.figured_bass_groups.len() > 1
                    || measure.figured_bass_groups.iter().any(|group| {
                        group.voice != 0
                            || group.position_beats != 0.0
                            || group.duration_beats.is_some()
                            || group.extend_types.iter().any(|kind| {
                                kind.as_deref()
                                    .is_some_and(|kind| !matches!(kind, "" | "start"))
                            })
                    })
            })
            .count();
        if figured_group_measures > 0 {
            push(
                format!("{part_path}/figured-bass-groups"),
                figured_group_measures.to_string(),
                "ABC export does not preserve positioned figured-bass groups",
            );
        }

        let partial_count = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .flat_map(|measure| &measure.voices)
            .flatten()
            .flat_map(|note| &note.pitch_incoming_partial_ties)
            .filter(|&&incoming| incoming)
            .count();
        if partial_count > 0 {
            push(
                format!("{part_path}/incoming-partial-ties"),
                partial_count.to_string(),
                "ABC export does not preserve incoming partial ties across jumps",
            );
        }
        let switch_count: usize = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .map(|measure| measure.channel_switches.len())
            .sum();
        if !part.named_channels.is_empty() || switch_count > 0 {
            push(
                format!("{part_path}/named-channels"),
                format!(
                    "channels={},switches={switch_count}",
                    part.named_channels.len()
                ),
                "ABC export does not preserve named instrument channels or voice switches",
            );
        }
        let ottava_count = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .flat_map(|measure| &measure.voices)
            .flatten()
            .filter(|note| note.ottava_start.is_some())
            .count();
        if ottava_count > 0 {
            push(
                format!("{part_path}/ottavas"),
                ottava_count.to_string(),
                "ABC export does not represent ottava lines; written pitches are kept",
            );
        }
        let timed_pedal_count: usize = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .map(|measure| measure.timed_pedals.len())
            .sum();
        if timed_pedal_count > 0 {
            push(
                format!("{part_path}/timed-pedals"),
                timed_pedal_count.to_string(),
                "ABC export does not represent timed pedal directions",
            );
        }
        for (field, present, value, reason) in [
            (
                "midi_channel",
                part.midi_channel != 0,
                part.midi_channel.to_string(),
                "ABC export does not represent MIDI channel metadata",
            ),
            (
                "midi_program",
                part.midi_program != 0,
                part.midi_program.to_string(),
                "ABC export does not represent MIDI program metadata",
            ),
            (
                "midi_pitch_bends",
                !part.midi_pitch_bends.is_empty(),
                part.midi_pitch_bends.len().to_string(),
                "ABC export does not represent MIDI pitch-bend events",
            ),
            (
                "midi_control_changes",
                !part.midi_control_changes.is_empty(),
                part.midi_control_changes.len().to_string(),
                "ABC export does not represent MIDI control-change events",
            ),
            (
                "midi_program_changes",
                !part.midi_program_changes.is_empty(),
                part.midi_program_changes.len().to_string(),
                "ABC export does not represent MIDI program-change events",
            ),
            (
                "midi_aftertouch",
                !part.midi_aftertouch.is_empty(),
                part.midi_aftertouch.len().to_string(),
                "ABC export does not represent MIDI aftertouch events",
            ),
            (
                "percussion_instruments",
                !part.percussion_instruments.is_empty(),
                part.percussion_instruments.len().to_string(),
                "ABC export does not represent declared percussion instrument metadata",
            ),
            (
                "staff_groups",
                !part.staff_groups.is_empty(),
                part.staff_groups.len().to_string(),
                "ABC export does not represent staff-group connector metadata",
            ),
        ] {
            if present {
                push(format!("{part_path}/{field}"), value, reason);
            }
        }
        for (staff_index, staff) in part.staves.iter().enumerate() {
            if staff.tablature.is_some() {
                push(
                    format!(
                        "/score/part/{}/staff/{}/tablature",
                        part_index + 1,
                        staff_index + 1
                    ),
                    "present".to_string(),
                    "ABC exporter has no canonical tablature staff representation",
                );
            }
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                if measure.time_sig_hidden {
                    push(
                        format!(
                            "/score/part/{}/staff/{}/measure/{}/time_sig_hidden",
                            part_index + 1,
                            staff_index + 1,
                            measure_index + 1
                        ),
                        "true".to_string(),
                        "ABC export does not preserve time-signature visibility",
                    );
                }
                for (side, barline) in [
                    ("barline-left", &measure.barline_left),
                    ("barline-right", &measure.barline_right),
                ] {
                    if !abc_barline_is_exact(barline) {
                        push(
                            format!(
                                "/score/part/{}/staff/{}/measure/{}/{}",
                                part_index + 1,
                                staff_index + 1,
                                measure_index + 1,
                                side
                            ),
                            format!("{barline:?}"),
                            "ABC export cannot preserve this barline kind exactly",
                        );
                    }
                }
                if let Some(volta) = &measure.volta
                    && !abc_volta_round_trips(staff, measure_index)
                {
                    push(
                        format!(
                            "/score/part/{}/staff/{}/measure/{}/volta",
                            part_index + 1,
                            staff_index + 1,
                            measure_index + 1
                        ),
                        format!("{}:{}", volta.number, volta.kind),
                        "ABC export cannot preserve this volta boundary exactly",
                    );
                }
                let Some(first_voice) = measure.voices.first() else {
                    push(
                        format!(
                            "/score/part/{}/staff/{}/measure/{}/voice/1",
                            part_index + 1,
                            staff_index + 1,
                            measure_index + 1
                        ),
                        "missing".to_string(),
                        "ABC export requires voice 1 for every measure",
                    );
                    continue;
                };
                let tuplet_groups = acorde_core::tuplet_group_ranges(first_voice);
                for (note_index, _note) in first_voice.iter().enumerate() {
                    let note_path = format!(
                        "/score/part/{}/staff/{}/measure/{}/voice/1/note/{}",
                        part_index + 1,
                        staff_index + 1,
                        measure_index + 1,
                        note_index + 1
                    );
                    for (path, value, reason) in
                        abc_note_export_losses(first_voice, note_index, &note_path, &tuplet_groups)
                    {
                        push(path, value, reason);
                    }
                }
            }
        }
    }
    diagnostics.extend(crate::additional_verse_loss_diagnostics(score, "abc"));
    diagnostics
}

pub(super) fn fifths_to_abc_key(fifths: i8, mode: &str) -> String {
    // Another mode is written with its own tonic and the first three letters of its name
    // (`EDor`), so that it reads back as the same mode.
    if let Some(&(prefix, _, offset)) = ABC_MODES
        .iter()
        .find(|(_, name, _)| !matches!(*name, "major" | "minor") && name.eq_ignore_ascii_case(mode))
        && (-7..=7).contains(&fifths)
    {
        // The tonic's major key in fifths, counted from F (-1) so that F C G D A E B are 0 to 6.
        let from_f = fifths - offset + 1;
        let letter = ['F', 'C', 'G', 'D', 'A', 'E', 'B'][from_f.rem_euclid(7) as usize];
        let accidental = match from_f.div_euclid(7) {
            -1 => "b",
            1 => "#",
            _ => "",
        };
        return format!("{letter}{accidental}{prefix}");
    }
    let key = if mode == "minor" {
        match fifths {
            0 => "A",
            1 => "E",
            2 => "B",
            3 => "F#",
            4 => "C#",
            5 => "G#",
            6 => "D#",
            7 => "A#",
            -1 => "D",
            -2 => "G",
            -3 => "C",
            -4 => "F",
            -5 => "Bb",
            -6 => "Eb",
            _ => "Ab",
        }
    } else {
        match fifths {
            -7 => "Cb",
            -6 => "Gb",
            -5 => "Db",
            -4 => "Ab",
            -3 => "Eb",
            -2 => "Bb",
            -1 => "F",
            0 => "C",
            1 => "G",
            2 => "D",
            3 => "A",
            4 => "E",
            5 => "B",
            6 => "F#",
            _ => "C#",
        }
    };
    if mode == "minor" {
        format!("{}m", key)
    } else {
        key.to_string()
    }
}

pub(super) fn pitch_to_abc(pitch: &Pitch) -> String {
    use acorde_core::Step;
    let base = match pitch.step {
        Step::C => 'C',
        Step::D => 'D',
        Step::E => 'E',
        Step::F => 'F',
        Step::G => 'G',
        Step::A => 'A',
        Step::B => 'B',
    };
    let acc = match (pitch.alter, pitch.microtone_cents) {
        (0, 50) => "^/",
        (0, -50) => "_/",
        (1, _) => "^",
        (-1, _) => "_",
        (2, 0) => "^^",
        (-2, 0) => "__",
        _ => "",
    };
    if pitch.octave >= 5 {
        let lower = base.to_ascii_lowercase();
        let ticks = "'".repeat(pitch.octave.saturating_sub(5).max(0) as usize);
        format!("{}{}{}", acc, lower, ticks)
    } else {
        let commas = ",".repeat(4i8.saturating_sub(pitch.octave).max(0) as usize);
        format!("{}{}{}", acc, base, commas)
    }
}

pub(super) fn duration_to_abc_suffix(dur: Duration, dot_count: u8) -> String {
    // Duration relative to L:1/4 expressed as (numerator, denominator).
    let (base_num, base_den): (u32, u32) = match dur {
        Duration::Longa => (16, 1),
        Duration::Breve => (8, 1),
        Duration::Whole => (4, 1),
        Duration::Half => (2, 1),
        Duration::Quarter => (1, 1),
        Duration::Eighth => (1, 2),
        Duration::Sixteenth => (1, 4),
        Duration::ThirtySecond => (1, 8),
        Duration::SixtyFourth => (1, 16),
        Duration::HundredTwentyEighth => (1, 32),
        _ => (1, 1),
    };
    let (dot_num, dot_den): (u32, u32) = match dot_count {
        1 => (3, 2),
        2 => (7, 4),
        _ => (1, 1),
    };
    let num = base_num * dot_num;
    let den = base_den * dot_den;
    let g = gcd(num, den);
    match (num / g, den / g) {
        (1, 1) => String::new(),
        (n, 1) => n.to_string(),
        (1, d) => format!("/{}", d),
        (n, d) => format!("{}/{}", n, d),
    }
}

pub(super) fn note_to_abc(note: &Note) -> String {
    let suf = duration_to_abc_suffix(note.duration.clone(), note.dot_count);
    let mut s = if note.is_rest || note.pitches.is_empty() {
        format!("{}{}", if note.hidden { 'x' } else { 'z' }, suf)
    } else if note.pitches.len() == 1 {
        format!("{}{}", pitch_to_abc(&note.pitches[0]), suf)
    } else {
        let mut chord = String::from("[");
        for p in &note.pitches {
            chord.push_str(&pitch_to_abc(p));
        }
        chord.push(']');
        chord.push_str(&suf);
        chord
    };
    let decorations: String = note
        .articulations
        .iter()
        .filter_map(abc_articulation_decoration)
        .map(|name| format!("!{name}!"))
        .collect();
    s.insert_str(0, &decorations);
    if note.slur_start {
        s.insert(0, '(');
    }
    if note.tie_start {
        s.push('-');
    }
    if note.slur_end {
        s.push(')');
    }
    if note.is_grace {
        s.insert(0, '{');
        s.push('}');
    }
    s.push(' ');
    s
}
