//! What MuseScore export cannot carry.
use super::*;

/// Report canonical score fields that the deliberately bounded MSCX serializer cannot emit.
pub fn export_loss_diagnostics(score: &Score) -> Vec<crate::Diagnostic> {
    const MAX_DIAGNOSTICS: usize = 1_024;
    let mut diagnostics = crate::report::lyric_placement_export_losses(score, "mscx");
    let mut push = |path: String, value: String, reason: &str| {
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        let mut diagnostic = crate::Diagnostic::warning("mscx.export-unsupported-field", reason);
        diagnostic.source_location = Some(path);
        diagnostic.preserved_value = Some(value);
        diagnostics.push(diagnostic);
    };

    if !score.chord_definitions.is_empty() {
        push(
            "/score/chord-definitions".to_string(),
            score.chord_definitions.len().to_string(),
            "MSCX subset export does not emit reusable chord definitions",
        );
    }
    for spanner in score
        .spanners
        .iter()
        .filter(|spanner| spanner.kind == acorde_core::NotationSpannerKind::Dashes)
    {
        push(
            format!("/score/spanners/{}", spanner.id),
            "dashes".to_string(),
            "MSCX subset export does not emit dashed text-continuation lines",
        );
    }
    let slur_index = SlurEmissionIndex::new(score);
    for spanner in score.spanners.iter().filter(|spanner| {
        spanner.kind == acorde_core::NotationSpannerKind::Slur
            && (spanner.start.part != spanner.end.part
                || ((spanner.start.staff != spanner.end.staff
                    || spanner.start.voice != spanner.end.voice)
                    && !can_emit_cross_staff_or_voice_slur(score, spanner, &slur_index)))
    }) {
        push(
            format!("/score/spanners/{}", spanner.id),
            format!("start={:?}, end={:?}", spanner.start, spanner.end),
            "MSCX subset export cannot preserve a slur across voices, staves, or parts",
        );
    }
    if !score.part_groups.is_empty() {
        push(
            "/score/part-groups".to_string(),
            score.part_groups.len().to_string(),
            "MSCX subset export does not emit score-level part groups",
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
                format!("{part_path}/figured-bass-groups"),
                figured_group_measures.to_string(),
                "MSCX export does not preserve positioned figured-bass groups",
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
                "MSCX subset export does not represent timed pedal directions",
            );
        }
        for (field, present, value, reason) in [
            (
                "midi-pitch-bends",
                !part.midi_pitch_bends.is_empty(),
                part.midi_pitch_bends.len().to_string(),
                "MSCX subset export does not emit MIDI pitch-bend events",
            ),
            (
                "midi-control-changes",
                !part.midi_control_changes.is_empty(),
                part.midi_control_changes.len().to_string(),
                "MSCX subset export does not emit MIDI control-change events",
            ),
            (
                "midi-program-changes",
                !part.midi_program_changes.is_empty(),
                part.midi_program_changes.len().to_string(),
                "MSCX subset export does not emit MIDI program-change events",
            ),
            (
                "midi-aftertouch",
                !part.midi_aftertouch.is_empty(),
                part.midi_aftertouch.len().to_string(),
                "MSCX subset export does not emit MIDI aftertouch events",
            ),
            (
                "percussion-instruments",
                !part.percussion_instruments.is_empty(),
                part.percussion_instruments.len().to_string(),
                "MSCX drum declarations do not preserve instrument IDs or named techniques",
            ),
            (
                "staff-groups",
                !part.staff_groups.is_empty(),
                part.staff_groups.len().to_string(),
                "MSCX subset export does not emit staff-group metadata",
            ),
        ] {
            if present {
                push(format!("{part_path}/{field}"), value, reason);
            }
        }
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let staff_path = format!("{part_path}/staff/{}", staff_index + 1);
            let ties = staff_tie_locations(staff, score);
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        for (pitch_index, _) in note.pitches.iter().enumerate() {
                            let location =
                                ties.get(&(measure_index, voice_index, note_index, pitch_index));
                            if (note.pitch_tie_start(pitch_index)
                                && location.and_then(|tie| tie.next).is_none())
                                || (note.pitch_tie_end(pitch_index)
                                    && location.and_then(|tie| tie.previous).is_none())
                            {
                                push(
                                    format!(
                                        "{staff_path}/measure/{}/voice/{}/note/{}/pitch/{}/tie",
                                        measure_index + 1,
                                        voice_index + 1,
                                        note_index + 1,
                                        pitch_index + 1
                                    ),
                                    "unresolved endpoint".into(),
                                    "MSCX cannot emit an exact tie location for this unpaired, cross-voice, or unsupported-rhythm endpoint; MuseScore may rearticulate it",
                                );
                            }
                        }
                    }
                }
            }
            // MuseScore transposes a whole instrument: the part's first staff sets it.
            if staff.transpose_semitones != part.staves[0].transpose_semitones {
                push(
                    format!("{staff_path}/transpose-semitones"),
                    staff.transpose_semitones.to_string(),
                    "MSCX transposes the whole part by its first staff's interval",
                );
            }
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                let measure_path = format!("{staff_path}/measure/{}", measure_index + 1);
                for switch in &measure.channel_switches {
                    let writable = measure.voices.get(switch.voice).is_some_and(|voice| {
                        let mut beat = 0.0;
                        if switch.position_beats.abs() < 1e-9 {
                            return true;
                        }
                        for note in voice {
                            beat += note.beats();
                            if beat + 1e-9 >= switch.position_beats {
                                return switch.position_beats >= 0.0
                                    && mscx_offset_is_exact(beat - switch.position_beats);
                            }
                        }
                        false
                    });
                    if !writable {
                        push(
                            format!("{measure_path}/channel-switch"),
                            format!(
                                "voice={},beat={},name={}",
                                switch.voice, switch.position_beats, switch.channel_name
                            ),
                            "MSCX export cannot retain this switch position",
                        );
                    }
                }
                for (field, present, value, reason) in [
                    (
                        "tempo-text",
                        measure.tempo_text.is_some(),
                        measure.tempo_text.clone().unwrap_or_default(),
                        "MSCX subset export does not emit tempo text",
                    ),
                    (
                        "navigation",
                        measure
                            .navigation
                            .as_deref()
                            .is_some_and(|mark| mscx_navigation(mark).is_empty()),
                        measure.navigation.clone().unwrap_or_default(),
                        "MSCX export has no MuseScore marker or jump for this navigation mark",
                    ),
                    (
                        "figured-bass",
                        !measure.figured_bass.is_empty(),
                        measure.figured_bass.len().to_string(),
                        "MSCX subset export does not emit figured bass",
                    ),
                    (
                        "tablature-change",
                        measure.tablature_change.is_some(),
                        measure
                            .tablature_change
                            .as_ref()
                            .map(|change| {
                                format!(
                                    "lines={},tuning_midi={:?},capo={}",
                                    change.lines, change.tuning_midi, change.capo
                                )
                            })
                            .unwrap_or_default(),
                        "MSCX subset export does not emit measure-local tablature tuning or capo changes",
                    ),
                    (
                        "tempo-ramp-to",
                        measure.tempo_ramp_to.is_some(),
                        measure
                            .tempo_ramp_to
                            .map(|target_bpm| target_bpm.to_string())
                            .unwrap_or_default(),
                        "MSCX subset export does not emit measure-local tempo ramps",
                    ),
                ] {
                    if present {
                        push(format!("{measure_path}/{field}"), value, reason);
                    }
                }

                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        let note_path = format!(
                            "{measure_path}/voice/{}/note/{}",
                            voice_index + 1,
                            note_index + 1
                        );
                        for pitch_index in 0..note.pitches.len() {
                            if note.accidental_display(pitch_index) == AccidentalDisplay::Explicit {
                                push(
                                    format!("{note_path}/accidental-display/{}", pitch_index + 1),
                                    "Explicit".to_string(),
                                    "MuseScore user-placed accidental imports as cautionary; the explicit role is not retained",
                                );
                            }
                        }
                        if note_has_unsupported_fields(note) {
                            push(
                                note_path,
                                "present".to_string(),
                                "MSCX subset export does not emit every note notation field",
                            );
                        }
                    }
                }
            }
        }
    }
    diagnostics
}

pub(super) fn note_has_unsupported_fields(note: &Note) -> bool {
    note.pitches
        .iter()
        .any(|pitch| pitch.microtone_cents != 0 && !matches!(pitch.microtone_cents, -50 | 50))
        || note.articulations.iter().any(|articulation| {
            !matches!(
                articulation,
                Articulation::Tremolo(_)
                    | Articulation::Fermata
                    | Articulation::BreathMark
                    | Articulation::Caesura
                    | Articulation::Scoop
                    | Articulation::Plop
                    | Articulation::Doit
                    | Articulation::Falloff
            ) && articulation_subtype(articulation).is_none()
        })
        || note
            .cross_staff
            .as_ref()
            .is_some_and(|cross| cross.target_voice.is_some() || note.is_rest)
        || note.is_cue
        || note.guitar_bend_alter_cents.is_some()
        || !note.guitar_bend_curve.is_empty()
        || !matches!(
            note.beam,
            BeamState::None | BeamState::Begin | BeamState::Continue | BeamState::End
        )
}
