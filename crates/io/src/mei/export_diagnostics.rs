use super::*;

/// Report score fields that the MEI subset serializer cannot represent.
pub fn export_loss_diagnostics(score: &Score) -> Vec<Diagnostic> {
    const MAX_DIAGNOSTICS: usize = 1_024;
    let mut diagnostics = crate::report::lyric_placement_export_losses(score, "mei");
    let push = |diagnostics: &mut Vec<Diagnostic>, path: String, value: String| {
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        let mut diagnostic = Diagnostic::warning(
            "mei.export-unsupported-field",
            "Score field is outside the supported MEI export subset",
        );
        diagnostic.source_location = Some(path);
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    };

    for spanner in score
        .spanners
        .iter()
        .filter(|spanner| spanner.kind == acorde_core::NotationSpannerKind::Dashes)
    {
        push(
            &mut diagnostics,
            format!("/score/spanners/{}", spanner.id),
            "dashes".to_string(),
        );
    }
    for (measure_index, beats) in mei_lost_measure_lengths(score) {
        push(
            &mut diagnostics,
            format!("/score/measure/{}/actual-length", measure_index + 1),
            format!("{beats} beats"),
        );
    }
    for (part_index, part) in score.parts.iter().enumerate() {
        let part_path = format!("/score/part/{}", part_index + 1);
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
                &mut diagnostics,
                format!("{part_path}/figured-bass-groups"),
                figured_group_measures.to_string(),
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
                &mut diagnostics,
                format!("{part_path}/incoming-partial-ties"),
                partial_count.to_string(),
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
                &mut diagnostics,
                format!("{part_path}/named-channels"),
                format!(
                    "channels={},switches={switch_count}",
                    part.named_channels.len()
                ),
            );
        }
        let left_hand_taps = part
            .staves
            .iter()
            .flat_map(|staff| &staff.measures)
            .flat_map(|measure| &measure.voices)
            .flatten()
            .filter(|note| note.articulations.contains(&Articulation::LeftHandTap))
            .count();
        if left_hand_taps > 0 {
            // MEI's `artic` vocabulary has one `tap`; the hand is not representable.
            push(
                &mut diagnostics,
                format!("{part_path}/left-hand-taps"),
                left_hand_taps.to_string(),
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
                &mut diagnostics,
                format!("{part_path}/timed-pedals"),
                timed_pedal_count.to_string(),
            );
        }
        for (field, present, value) in [
            (
                "midi_pitch_bends",
                !part.midi_pitch_bends.is_empty(),
                part.midi_pitch_bends.len().to_string(),
            ),
            (
                "midi_control_changes",
                !part.midi_control_changes.is_empty(),
                part.midi_control_changes.len().to_string(),
            ),
            (
                "midi_program_changes",
                !part.midi_program_changes.is_empty(),
                part.midi_program_changes.len().to_string(),
            ),
            (
                "midi_aftertouch",
                !part.midi_aftertouch.is_empty(),
                part.midi_aftertouch.len().to_string(),
            ),
            (
                "percussion_instruments",
                !part.percussion_instruments.is_empty(),
                part.percussion_instruments.len().to_string(),
            ),
        ] {
            if present {
                push(&mut diagnostics, format!("{part_path}/{field}"), value);
            }
        }
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                let measure_path = format!(
                    "/score/part/{}/staff/{}/measure/{}",
                    part_index + 1,
                    staff_index + 1,
                    measure_index + 1
                );
                for (field, present) in [
                    ("time_sig_hidden", measure.time_sig_hidden),
                    ("volta", measure.volta.is_some()),
                    ("rehearsal", false),
                    ("navigation", measure.navigation.is_some()),
                    ("expression_text", false),
                    (
                        "text_offsets",
                        measure.texts.iter().any(|text| {
                            mei_text_style_type(&text.style).is_some()
                                && (text.offset_x.is_some()
                                    || text.offset_y.is_some()
                                    || text.relative_x.is_some()
                                    || text.relative_y.is_some())
                        }),
                    ),
                    ("system_break", measure.system_break && measure.page_break),
                ] {
                    if present {
                        push(
                            &mut diagnostics,
                            format!("{measure_path}/{field}"),
                            "present".to_string(),
                        );
                    }
                }
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        let note_path = format!(
                            "{measure_path}/voice/{}/note/{}",
                            voice_index + 1,
                            note_index + 1
                        );
                        let unsupported = [
                            (
                                "placement",
                                note.offset_x.is_some()
                                    || note.offset_y.is_some()
                                    || note.relative_x.is_some()
                                    || note.relative_y.is_some(),
                            ),
                            (
                                "rest_lyric",
                                note.is_rest
                                    && (note.lyric.is_some() || !note.additional_lyrics.is_empty()),
                            ),
                            (
                                "tab_position",
                                note.tab_position.is_some() && staff.tablature.is_none(),
                            ),
                            (
                                "tab_note_artic",
                                staff.tablature.is_some()
                                    && !note.is_rest
                                    && note
                                        .articulations
                                        .iter()
                                        .any(|mark| mei_artic_value(mark).is_some()),
                            ),
                            (
                                "tab_positions",
                                !note.tab_positions.is_empty() && staff.tablature.is_none(),
                            ),
                            (
                                "ottava_start",
                                note.ottava_start.is_some()
                                    && mei_span_end(
                                        staff,
                                        measure_index,
                                        voice_index,
                                        note_index,
                                        |note| note.ottava_end,
                                    )
                                    .is_none(),
                            ),
                            (
                                "pedal_start",
                                note.pedal_start
                                    && mei_span_end(
                                        staff,
                                        measure_index,
                                        voice_index,
                                        note_index,
                                        |note| note.pedal_end,
                                    )
                                    .is_none(),
                            ),
                            (
                                "hairpin_start",
                                note.hairpin_start.is_some()
                                    && mei_span_end(
                                        staff,
                                        measure_index,
                                        voice_index,
                                        note_index,
                                        |note| note.hairpin_end,
                                    )
                                    .is_none(),
                            ),
                            (
                                "slur_start",
                                note.slur_start
                                    && mei_span_end(
                                        staff,
                                        measure_index,
                                        voice_index,
                                        note_index,
                                        |note| note.slur_end,
                                    )
                                    .is_none(),
                            ),
                            ("technique_text", note.technique_text.is_some()),
                            ("glissando_start", note.glissando_start),
                            ("glissando_end", note.glissando_end),
                            (
                                "cross_staff",
                                note.cross_staff
                                    .as_ref()
                                    .is_some_and(|cross| cross.target_voice.is_some()),
                            ),
                            ("fingering", note.fingering.is_some()),
                            (
                                "string_number",
                                note.string_number.is_some()
                                    && !(staff.tablature.is_some()
                                        && note.string_number
                                            == note.tab_position.as_ref().map(|tab| tab.string)),
                            ),
                            (
                                "note_head",
                                !matches!(note.note_head, acorde_core::NoteHead::Normal),
                            ),
                            ("is_cue", note.is_cue),
                            ("trill_line_start", note.trill_line_start),
                            ("trill_line_end", note.trill_line_end),
                            ("guitar_technique", note.guitar_technique.is_some()),
                        ];
                        for (field, present) in unsupported {
                            if present {
                                push(
                                    &mut diagnostics,
                                    format!("{note_path}/{field}"),
                                    "present".to_string(),
                                );
                            }
                        }
                        if !matches!(
                            (
                                note.pitches.first().map(|pitch| pitch.alter),
                                note.pitches.first().map(|pitch| pitch.microtone_cents)
                            ),
                            (Some(0), Some(0 | 50 | -50)) | (Some(-2..=2), Some(0)) | (None, None)
                        ) {
                            push(
                                &mut diagnostics,
                                format!("{note_path}/pitch/microtone_cents"),
                                note.pitches.first().map_or_else(
                                    || "absent".to_string(),
                                    |pitch| {
                                        format!(
                                            "alter={},microtone_cents={}",
                                            pitch.alter, pitch.microtone_cents
                                        )
                                    },
                                ),
                            );
                        }
                        if note.articulations.iter().any(|articulation| {
                            let on_note = mei_artic_value(articulation).is_some()
                                || matches!(articulation, Articulation::Tremolo(1..=6))
                                    && !note.is_grace;
                            let control = mei_mark_element(articulation).is_some();
                            !(control || on_note && !note.is_rest)
                        }) {
                            push(
                                &mut diagnostics,
                                format!("{note_path}/articulations"),
                                "contains unsupported articulation".to_string(),
                            );
                        }
                        if diagnostics.len() >= MAX_DIAGNOSTICS {
                            return diagnostics;
                        }
                    }
                }
            }
        }
    }
    diagnostics
}

pub(super) fn mei_barline(barline: Barline) -> &'static str {
    match barline {
        Barline::RepeatStart => "rptstart",
        Barline::RepeatEnd => "rptend",
        Barline::RepeatBoth => "rptboth",
        Barline::Double => "dbl",
        Barline::Final => "end",
        Barline::Invisible => "invis",
        Barline::Dashed => "dashed",
        Barline::Dotted => "dotted",
        Barline::Normal => "single",
        _ => "single",
    }
}
