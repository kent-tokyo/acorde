use super::*;

/// Analyze SATB constraints using the same aligned voice events as voice-leading analysis.
pub fn analyze_satb(score: &Score) -> Vec<SatbDiagnostic> {
    let voice_leading = analyze_voice_leading(score);
    analyze_satb_in_region(score, &voice_leading, None)
}

/// Analyze SATB diagnostics inside an optional part/staff measure region.
pub fn analyze_satb_in_region(
    score: &Score,
    voice_leading: &[VoiceLeadingObservation],
    region: Option<&AnalysisRegion>,
) -> Vec<SatbDiagnostic> {
    const EPSILON: f64 = 1e-7;
    let mut diagnostics = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                if let Some(region) = region
                    && (part_index != region.part
                        || staff_index != region.staff
                        || measure_index < region.start_measure
                        || measure_index >= region.end_measure)
                {
                    continue;
                }
                let written =
                    written_staff_measure_events(score, part_index, staff_index, measure_index);
                for upper_index in 0..measure.voices.len().saturating_sub(1) {
                    let pair: Vec<_> = written
                        .iter()
                        .filter(|event| {
                            event.address.part == part_index
                                && event.address.staff == staff_index
                                && (event.address.voice == upper_index
                                    || event.address.voice == upper_index + 1)
                        })
                        .collect();
                    let mut onsets: Vec<_> = pair.iter().map(|event| event.start).collect();
                    onsets.sort_by(f64::total_cmp);
                    onsets.dedup_by(|left, right| (*left - *right).abs() < EPSILON);
                    for beat in onsets {
                        let active = |voice_index: usize| {
                            pair.iter()
                                .find(|event| {
                                    event.address.voice == voice_index
                                        && event.start <= beat + EPSILON
                                        && event.end > beat + EPSILON
                                        && !event.note.is_rest
                                        && !event.note.is_unpitched
                                })
                                .copied()
                        };
                        let (Some(upper_event), Some(lower_event)) =
                            (active(upper_index), active(upper_index + 1))
                        else {
                            continue;
                        };
                        let (Some(upper), Some(lower)) = (
                            upper_event.note.pitches.first(),
                            lower_event.note.pitches.first(),
                        ) else {
                            continue;
                        };
                        let upper_addr = upper_event.address.clone();
                        let lower_addr = lower_event.address.clone();
                        let distance = upper.to_midi() - lower.to_midi();
                        if distance < 0 {
                            diagnostics.push(satb_diagnostic(
                                upper_addr.clone(),
                                lower_addr.clone(),
                                SatbDiagnosticKind::VoiceCrossing,
                                SatbSeverity::Error,
                                "satb-voice-crossing",
                            ));
                        } else if distance > 24 {
                            diagnostics.push(satb_diagnostic(
                                upper_addr.clone(),
                                lower_addr.clone(),
                                SatbDiagnosticKind::WideSpacing,
                                SatbSeverity::Warning,
                                "satb-wide-spacing",
                            ));
                        }
                    }
                }
            }
        }
    }
    for observation in voice_leading {
        if let Some(region) = region
            && !observation
                .evidence
                .iter()
                .any(|address| analysis_region_contains(region, address))
        {
            continue;
        }
        if observation.parallel_perfect {
            diagnostics.push(satb_diagnostic(
                observation.upper.clone(),
                observation.lower.clone(),
                SatbDiagnosticKind::ParallelPerfect,
                SatbSeverity::Warning,
                "satb-parallel-perfect",
            ));
        }
    }
    diagnostics
}

pub(super) fn satb_diagnostic(
    upper: NoteAddr,
    lower: NoteAddr,
    kind: SatbDiagnosticKind,
    severity: SatbSeverity,
    rule_id: &str,
) -> SatbDiagnostic {
    SatbDiagnostic {
        evidence: vec![upper.clone(), lower.clone()],
        upper,
        lower,
        kind,
        severity,
        confidence: 100,
        rule_id: rule_id.to_string(),
    }
}

/// Find repeated three-note melodic interval patterns, resetting at rests.
pub fn analyze_motifs(score: &Score) -> Vec<MotifPattern> {
    let mut groups: BTreeMap<(usize, usize, usize, Vec<i8>), Vec<MotifOccurrence>> =
        BTreeMap::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let Some(first_measure) = staff.measures.first() else {
                continue;
            };
            for (voice_index, _) in first_measure.voices.iter().enumerate() {
                let mut segment = Vec::new();
                let mut segments = Vec::new();
                for (measure_index, measure) in staff.measures.iter().enumerate() {
                    for (note_index, note) in measure.voices[voice_index].iter().enumerate() {
                        let Some(pitch) = note.pitches.first() else {
                            if segment.len() >= 3 {
                                segments.push(std::mem::take(&mut segment));
                            } else {
                                segment.clear();
                            }
                            continue;
                        };
                        if note.is_rest {
                            if segment.len() >= 3 {
                                segments.push(std::mem::take(&mut segment));
                            } else {
                                segment.clear();
                            }
                            continue;
                        }
                        segment.push((
                            NoteAddr {
                                part: part_index,
                                staff: staff_index,
                                measure: measure_index,
                                voice: voice_index,
                                note: note_index,
                            },
                            pitch.to_midi(),
                        ));
                    }
                }
                if segment.len() >= 3 {
                    segments.push(segment);
                }
                for segment in segments {
                    for window in segment.windows(3) {
                        let signature = vec![
                            (window[1].1 - window[0].1) as i8,
                            (window[2].1 - window[1].1) as i8,
                        ];
                        let occurrence = MotifOccurrence {
                            start: window[0].0.clone(),
                            end: window[2].0.clone(),
                            evidence: window.iter().map(|(address, _)| address.clone()).collect(),
                        };
                        groups
                            .entry((part_index, staff_index, voice_index, signature))
                            .or_default()
                            .push(occurrence);
                    }
                }
            }
        }
    }
    groups
        .into_iter()
        .filter(|(_, occurrences)| occurrences.len() >= 2)
        .map(|((_, _, _, signature), occurrences)| MotifPattern {
            signature,
            occurrences,
            confidence: 100,
            rule_id: "repeated-three-note-interval-pattern".to_string(),
        })
        .collect()
}

/// Report measure-ending rests as explicit, conservative phrase boundaries.
pub fn analyze_phrase_boundaries(score: &Score) -> Vec<PhraseBoundary> {
    let mut boundaries = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    let Some((note_index, note)) = voice.iter().enumerate().next_back() else {
                        continue;
                    };
                    if !note.is_rest {
                        continue;
                    }
                    let address = NoteAddr {
                        part: part_index,
                        staff: staff_index,
                        measure: measure_index,
                        voice: voice_index,
                        note: note_index,
                    };
                    boundaries.push(PhraseBoundary {
                        address: address.clone(),
                        reason: PhraseBoundaryReason::RestTermination,
                        confidence: 100,
                        rule_id: "measure-ending-rest".to_string(),
                        evidence: vec![address],
                    });
                }
            }
        }
    }
    boundaries
}

/// Find explicit cadence transitions in the order they occur within each voice.
pub fn analyze_cadences(chords: &[ChordLabel]) -> Vec<CadenceCandidate> {
    let mut candidates = Vec::new();
    let mut previous: HashMap<(usize, usize, usize), &ChordLabel> = HashMap::new();
    for chord in chords {
        let key = (chord.address.part, chord.address.staff, chord.address.voice);
        let Some(previous_chord) = previous.insert(key, chord) else {
            continue;
        };
        let Some(from_roman) = previous_chord.roman_numeral.as_deref() else {
            continue;
        };
        let Some(to_roman) = chord.roman_numeral.as_deref() else {
            continue;
        };
        let from_figure = roman_figure(from_roman);
        let to_figure = roman_figure(to_roman);
        let kind = match (from_figure, to_figure) {
            ("V" | "V7", "I") => CadenceKind::Authentic,
            ("IV", "I") => CadenceKind::Plagal,
            ("V" | "V7", "vi") => CadenceKind::Deceptive,
            (_, "V" | "V7") => CadenceKind::Half,
            _ => continue,
        };
        let evidence = vec![previous_chord.address.clone(), chord.address.clone()];
        candidates.push(CadenceCandidate {
            from: previous_chord.address.clone(),
            to: chord.address.clone(),
            kind,
            confidence: 100,
            rule_id: "roman-numeral-cadence-transition".to_string(),
            evidence,
        });
    }
    candidates
}

pub(super) fn roman_figure(roman: &str) -> &str {
    roman.find('/').map_or(roman, |index| &roman[..index])
}

/// Locate two-voice quartets across parts, staves, and physical bar lines.
///
/// A voice is identified by its part/staff/voice indices. Only successive
/// simultaneous states are compared, and neither voice may have a gap between
/// them. Each state needs exactly one written pitch per voice. Source order is
/// retained so a caller can pass the same four pitches to another analyzer.
pub fn analyze_voice_leading_quartets(score: &Score) -> Vec<VoiceLeadingQuartet> {
    const EPSILON: f64 = 1e-7;
    let starts = vertical_measure_starts(score);
    let mut voices: BTreeMap<(usize, usize, usize), Vec<QuartetNote>> = BTreeMap::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                let bar_start = starts[part_index][staff_index][measure_index];
                let bar_length = staff.measure_beats(measure_index, &score.settings.time_signature);
                if !bar_start.is_finite() || !bar_length.is_finite() || bar_length <= 0.0 {
                    continue;
                }
                let written =
                    written_staff_measure_events(score, part_index, staff_index, measure_index);
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    let events: Vec<_> = written
                        .iter()
                        .filter(|event| event.address.voice == voice_index)
                        .collect();
                    // The shared traversal omits invalid-duration events. Reject the
                    // whole voice bar so an omission cannot shift later onsets.
                    if events.len() != voice.len()
                        || events.iter().any(|event| {
                            event.end > bar_length + EPSILON
                                || event.start < -EPSILON
                                || event.end < event.start - EPSILON
                        })
                    {
                        continue;
                    }
                    let stream = voices
                        .entry((part_index, staff_index, voice_index))
                        .or_default();
                    for event in events {
                        if event.note.is_rest
                            || event.note.is_unpitched
                            || event.note.pitches.len() != 1
                            || event.end <= event.start + EPSILON
                        {
                            continue;
                        }
                        stream.push(QuartetNote {
                            address: event.address.clone(),
                            pitch: event.note.pitches[0].clone(),
                            onset_beats: bar_start + event.start,
                            duration_beats: event.end - event.start,
                        });
                    }
                }
            }
        }
    }

    let streams: Vec<_> = voices
        .into_values()
        .filter(|voice| !voice.is_empty())
        .collect();
    let mut quartets = Vec::new();
    for (first_index, first) in streams.iter().enumerate() {
        for second in streams.iter().skip(first_index + 1) {
            let mut onsets: Vec<_> = first
                .iter()
                .chain(second.iter())
                .map(|note| note.onset_beats)
                .collect();
            onsets.sort_by(f64::total_cmp);
            onsets.dedup_by(|left, right| (*left - *right).abs() < EPSILON);
            let mut first_index = 0;
            let mut second_index = 0;
            let mut previous: Option<(&QuartetNote, &QuartetNote)> = None;
            for beat in onsets {
                while first_index + 1 < first.len()
                    && first[first_index + 1].onset_beats <= beat + EPSILON
                {
                    first_index += 1;
                }
                while second_index + 1 < second.len()
                    && second[second_index + 1].onset_beats <= beat + EPSILON
                {
                    second_index += 1;
                }
                let current =
                    first
                        .get(first_index)
                        .zip(second.get(second_index))
                        .filter(|(a, b)| {
                            a.onset_beats <= beat + EPSILON
                                && b.onset_beats <= beat + EPSILON
                                && a.onset_beats + a.duration_beats > beat + EPSILON
                                && b.onset_beats + b.duration_beats > beat + EPSILON
                        });
                let Some((first_after, second_after)) = current else {
                    previous = None;
                    continue;
                };
                if let Some((first_before, second_before)) = previous
                    && (first_before.address != first_after.address
                        || second_before.address != second_after.address)
                    && first_before.onset_beats + first_before.duration_beats + EPSILON >= beat
                    && second_before.onset_beats + second_before.duration_beats + EPSILON >= beat
                {
                    let first_motion =
                        first_after.pitch.to_midi_cents() - first_before.pitch.to_midi_cents();
                    let second_motion =
                        second_after.pitch.to_midi_cents() - second_before.pitch.to_midi_cents();
                    let similar_motion = first_motion != 0
                        && second_motion != 0
                        && first_motion.signum() == second_motion.signum();
                    let contrary_motion = first_motion != 0
                        && second_motion != 0
                        && first_motion.signum() != second_motion.signum();
                    let parallel_fifth = (similar_motion || contrary_motion)
                        && spelled_perfect_interval(&first_before.pitch, &second_before.pitch, 5)
                        && spelled_perfect_interval(&first_after.pitch, &second_after.pitch, 5);
                    let parallel_octave = (similar_motion || contrary_motion)
                        && spelled_perfect_interval(&first_before.pitch, &second_before.pitch, 8)
                        && spelled_perfect_interval(&first_after.pitch, &second_after.pitch, 8);
                    let proper_resolution_without_key = keyless_quartet_resolution(
                        &first_before.pitch,
                        &first_after.pitch,
                        &second_before.pitch,
                        &second_after.pitch,
                        first_motion,
                        second_motion,
                    );
                    let spelled = SpelledQuartet::new(
                        first_before.pitch.clone(),
                        first_after.pitch.clone(),
                        second_before.pitch.clone(),
                        second_after.pitch.clone(),
                    );
                    quartets.push(VoiceLeadingQuartet {
                        parallel_unison: spelled.parallel_unison(),
                        hidden_fifth: spelled.hidden_fifth(),
                        hidden_octave: spelled.hidden_octave(),
                        voice_crossing: spelled.voice_crossing(),
                        voice_overlap: spelled.voice_overlap(),
                        leap_not_set_with_step: spelled.leap_not_set_with_step(),
                        motion_type: spelled.motion_type(false),
                        first_before: first_before.clone(),
                        first_after: first_after.clone(),
                        second_before: second_before.clone(),
                        second_after: second_after.clone(),
                        contrary_motion,
                        similar_motion,
                        parallel_fifth,
                        parallel_octave,
                        proper_resolution_without_key,
                        rule_id: "located-written-voice-quartet".to_string(),
                        evidence: vec![
                            first_before.address.clone(),
                            first_after.address.clone(),
                            second_before.address.clone(),
                            second_after.address.clone(),
                        ],
                    });
                }
                previous = Some((first_after, second_after));
            }
        }
    }
    quartets
}

pub(super) fn spelled_perfect_interval(a: &Pitch, b: &Pitch, number: u8) -> bool {
    let diatonic = quartet_diatonic_distance(a, b);
    let cents = (a.to_midi_cents() - b.to_midi_cents()).abs();
    match number {
        5 => diatonic % 7 == 4 && cents % 1200 == 700,
        8 => diatonic >= 7 && diatonic % 7 == 0 && cents >= 1200 && cents % 1200 == 0,
        _ => false,
    }
}

pub(super) fn keyless_quartet_resolution(
    first_before: &Pitch,
    first_after: &Pitch,
    second_before: &Pitch,
    second_after: &Pitch,
    first_motion: i32,
    second_motion: i32,
) -> bool {
    if first_motion == 0 && second_motion == 0 {
        return true;
    }
    let initial_diatonic = quartet_diatonic_distance(first_before, second_before) % 7;
    let initial_cents = (first_before.to_midi_cents() - second_before.to_midi_cents()).abs() % 1200;
    let final_generic = quartet_diatonic_distance(first_after, second_after) % 7 + 1;
    match (initial_diatonic, initial_cents) {
        (3, 500) => first_motion <= 0, // P4: first voice stays or descends.
        (3, 600) => first_motion > 0 && second_motion < 0 && final_generic == 6, // A4.
        (4, 600) => first_motion < 0 && second_motion > 0 && final_generic == 3, // d5.
        (6, 1000) => final_generic == 3, // m7.
        _ => true,
    }
}

pub(super) fn quartet_diatonic_distance(a: &Pitch, b: &Pitch) -> i32 {
    fn index(step: &Step) -> i32 {
        match step {
            Step::C => 0,
            Step::D => 1,
            Step::E => 2,
            Step::F => 3,
            Step::G => 4,
            Step::A => 5,
            Step::B => 6,
        }
    }
    ((i32::from(a.octave) - i32::from(b.octave)) * 7 + index(&a.step) - index(&b.step)).abs()
}

/// Check simultaneously sounding notes in adjacent voices for motion and parallel intervals.
pub fn analyze_voice_leading(score: &Score) -> Vec<VoiceLeadingObservation> {
    analyze_voice_leading_in_region(score, None)
}

/// Analyze voice-leading observations inside an optional part/staff measure region.
pub fn analyze_voice_leading_in_region(
    score: &Score,
    region: Option<&AnalysisRegion>,
) -> Vec<VoiceLeadingObservation> {
    const EPSILON: f64 = 1e-7;
    let mut observations = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                if let Some(region) = region
                    && (part_index != region.part
                        || staff_index != region.staff
                        || measure_index < region.start_measure
                        || measure_index >= region.end_measure)
                {
                    continue;
                }
                let written =
                    written_staff_measure_events(score, part_index, staff_index, measure_index);
                for upper_index in 0..measure.voices.len().saturating_sub(1) {
                    let pair: Vec<_> = written
                        .iter()
                        .filter(|event| {
                            event.address.part == part_index
                                && event.address.staff == staff_index
                                && (event.address.voice == upper_index
                                    || event.address.voice == upper_index + 1)
                        })
                        .collect();
                    let mut onsets: Vec<_> = pair.iter().map(|event| event.start).collect();
                    onsets.sort_by(f64::total_cmp);
                    onsets.dedup_by(|left, right| (*left - *right).abs() < EPSILON);
                    let active = |voice_index: usize, beat: f64| {
                        pair.iter()
                            .find(|event| {
                                event.address.voice == voice_index
                                    && event.start <= beat + EPSILON
                                    && event.end > beat + EPSILON
                                    && !event.note.is_rest
                                    && !event.note.is_unpitched
                                    && !event.note.pitches.is_empty()
                            })
                            .copied()
                    };
                    let mut previous = None;
                    for beat in onsets {
                        let (Some(upper), Some(lower)) =
                            (active(upper_index, beat), active(upper_index + 1, beat))
                        else {
                            previous = None;
                            continue;
                        };
                        if let Some((prev_upper, prev_lower)) = previous {
                            let prev_upper: &WrittenEvent<'_> = prev_upper;
                            let prev_lower: &WrittenEvent<'_> = prev_lower;
                            if prev_upper.end + EPSILON >= beat
                                && prev_lower.end + EPSILON >= beat
                                && (prev_upper.address != upper.address
                                    || prev_lower.address != lower.address)
                            {
                                let (Some(u0), Some(l0), Some(u1), Some(l1)) = (
                                    prev_upper.note.pitches.first(),
                                    prev_lower.note.pitches.first(),
                                    upper.note.pitches.first(),
                                    lower.note.pitches.first(),
                                ) else {
                                    previous = Some((upper, lower));
                                    continue;
                                };
                                let upper_motion_cents = u1.to_midi_cents() - u0.to_midi_cents();
                                let lower_motion_cents = l1.to_midi_cents() - l0.to_midi_cents();
                                let initial =
                                    (u0.to_midi_cents() - l0.to_midi_cents()).unsigned_abs() % 1200;
                                let next =
                                    (u1.to_midi_cents() - l1.to_midi_cents()).unsigned_abs() % 1200;
                                observations.push(VoiceLeadingObservation {
                                    upper: prev_upper.address.clone(),
                                    lower: prev_lower.address.clone(),
                                    upper_motion: u1.to_midi() - u0.to_midi(),
                                    lower_motion: l1.to_midi() - l0.to_midi(),
                                    upper_motion_cents,
                                    lower_motion_cents,
                                    parallel_perfect: matches!(initial, 0 | 700)
                                        && initial == next
                                        && upper_motion_cents != 0
                                        && upper_motion_cents.signum()
                                            == lower_motion_cents.signum(),
                                    confidence: 100,
                                    rule_id: "time-aligned-adjacent-voice-leading".to_string(),
                                    evidence: vec![
                                        prev_upper.address.clone(),
                                        prev_lower.address.clone(),
                                    ],
                                });
                            }
                        }
                        previous = Some((upper, lower));
                    }
                }
            }
        }
    }
    observations
}
