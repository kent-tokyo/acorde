use super::*;

/// One chord heard at a written beat, using notes active across all parts and voices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalSonority {
    /// Physical measure in the first available staff. For unequal but
    /// time-aligned bar partitions, this is the reference coordinate rather
    /// than the measure containing `label.address`.
    pub measure: usize,
    /// Beat from the start of that reference measure.
    pub beat: f64,
    pub label: ChordLabel,
}

/// A part/staff whose physical bar cannot safely be aligned with the others.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalTimelineIssue {
    pub measure: usize,
    pub part: usize,
    pub staff: usize,
    pub kind: VerticalTimelineIssueKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum VerticalTimelineIssueKind {
    MissingMeasure,
    DifferentStart,
    DifferentLength,
    InvalidLength,
    InvalidNoteDuration,
    OverfullVoice,
    UnrepresentableConcertPitch,
}

/// Sonorities and physical-bar alignment diagnostics in source order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalAnalysisReport {
    pub sonorities: Vec<VerticalSonority>,
    pub timeline_issues: Vec<VerticalTimelineIssue>,
}

/// Opt-in cadence candidates inferred from located vertical sonorities.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalCadenceReport {
    pub cadence_candidates: Vec<CadenceCandidate>,
    pub timeline_issues: Vec<VerticalTimelineIssue>,
}

pub(super) fn vertical_measure_starts(score: &Score) -> Vec<Vec<Vec<f64>>> {
    score
        .parts
        .iter()
        .map(|part| {
            part.staves
                .iter()
                .map(|staff| {
                    let mut start = 0.0;
                    (0..staff.measures.len())
                        .map(|index| {
                            let current = start;
                            start += staff.measure_beats(index, &score.settings.time_signature);
                            current
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

pub(super) fn vertical_measure_alignment_issues(
    score: &Score,
    starts: &[Vec<Vec<f64>>],
    measure_index: usize,
) -> Vec<VerticalTimelineIssue> {
    const EPSILON: f64 = 1e-7;
    let mut reference: Option<(f64, f64)> = None;
    let mut issues = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let Some(measure) = staff.measures.get(measure_index) else {
                issues.push(VerticalTimelineIssue {
                    measure: measure_index,
                    part: part_index,
                    staff: staff_index,
                    kind: VerticalTimelineIssueKind::MissingMeasure,
                });
                continue;
            };
            let start = starts[part_index][staff_index][measure_index];
            let length = staff.measure_beats(measure_index, &score.settings.time_signature);
            if !start.is_finite()
                || !length.is_finite()
                || length <= 0.0
                || measure
                    .actual_length
                    .is_some_and(|value| value.beats().is_none())
            {
                issues.push(VerticalTimelineIssue {
                    measure: measure_index,
                    part: part_index,
                    staff: staff_index,
                    kind: VerticalTimelineIssueKind::InvalidLength,
                });
                continue;
            }
            for voice in &measure.voices {
                let mut elapsed = 0.0;
                let mut invalid = false;
                for note in voice {
                    let duration = if voice.len() == 1 && note.is_plain_whole_rest() {
                        length
                    } else {
                        note.beats()
                    };
                    if !duration.is_finite() || duration < 0.0 {
                        issues.push(VerticalTimelineIssue {
                            measure: measure_index,
                            part: part_index,
                            staff: staff_index,
                            kind: VerticalTimelineIssueKind::InvalidNoteDuration,
                        });
                        invalid = true;
                        break;
                    }
                    elapsed += duration;
                }
                if !invalid && elapsed > length + EPSILON {
                    issues.push(VerticalTimelineIssue {
                        measure: measure_index,
                        part: part_index,
                        staff: staff_index,
                        kind: VerticalTimelineIssueKind::OverfullVoice,
                    });
                }
            }
            if let Some((reference_start, reference_length)) = reference {
                if (start - reference_start).abs() > EPSILON {
                    issues.push(VerticalTimelineIssue {
                        measure: measure_index,
                        part: part_index,
                        staff: staff_index,
                        kind: VerticalTimelineIssueKind::DifferentStart,
                    });
                }
                if (length - reference_length).abs() > EPSILON {
                    issues.push(VerticalTimelineIssue {
                        measure: measure_index,
                        part: part_index,
                        staff: staff_index,
                        kind: VerticalTimelineIssueKind::DifferentLength,
                    });
                }
            } else {
                reference = Some((start, length));
            }
        }
    }
    issues
}

pub(super) struct WrittenEvent<'a> {
    pub(super) start: f64,
    pub(super) end: f64,
    pub(super) address: NoteAddr,
    pub(super) note: &'a acorde_core::Note,
}

/// Shared written-position traversal for analysis passes within one physical bar.
/// A lone plain whole rest occupies the actual bar length, including a pickup.
pub(super) fn written_measure_events(score: &Score, measure_index: usize) -> Vec<WrittenEvent<'_>> {
    let mut events = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for staff_index in 0..part.staves.len() {
            events.extend(written_staff_measure_events(
                score,
                part_index,
                staff_index,
                measure_index,
            ));
        }
    }
    events
}

pub(super) fn written_staff_measure_events(
    score: &Score,
    part_index: usize,
    staff_index: usize,
    measure_index: usize,
) -> Vec<WrittenEvent<'_>> {
    let Some(staff) = score
        .parts
        .get(part_index)
        .and_then(|part| part.staves.get(staff_index))
    else {
        return Vec::new();
    };
    let Some(measure) = staff.measures.get(measure_index) else {
        return Vec::new();
    };
    let bar_beats = staff.measure_beats(measure_index, &score.settings.time_signature);
    let mut events = Vec::new();
    for (voice_index, voice) in measure.voices.iter().enumerate() {
        let mut beat = 0.0;
        for (note_index, note) in voice.iter().enumerate() {
            let duration = if voice.len() == 1 && note.is_plain_whole_rest() {
                bar_beats
            } else {
                note.beats()
            };
            if !duration.is_finite() || duration < 0.0 {
                continue;
            }
            events.push(WrittenEvent {
                start: beat,
                end: beat + duration,
                address: NoteAddr {
                    part: part_index,
                    staff: staff_index,
                    measure: measure_index,
                    voice: voice_index,
                    note: note_index,
                },
                note,
            });
            beat += duration;
        }
    }
    events
}

pub(super) fn sounding_transpose(score: &Score, address: &NoteAddr) -> Option<i8> {
    let part = score.parts.get(address.part)?;
    let staff = part.staves.get(address.staff)?;
    let measure = staff.measures.get(address.measure)?;
    let instrument = measure
        .instrument_change
        .as_ref()
        .or(part.instrument.as_ref());
    let channel = instrument.map_or(part.midi_channel, |value| value.midi_channel);
    Some(if channel == 9 {
        0
    } else {
        staff
            .transpose_semitones
            .saturating_add(instrument.map_or(0, |value| value.transpose_semitones))
    })
}

pub(super) fn concert_key_at_measure(
    score: &Score,
    part_index: usize,
    staff_index: usize,
    measure_index: usize,
) -> Option<KeySignature> {
    let staff = score.parts.get(part_index)?.staves.get(staff_index)?;
    let measure = staff.measures.get(measure_index)?;
    let address = NoteAddr {
        part: part_index,
        staff: staff_index,
        measure: measure_index,
        voice: 0,
        note: 0,
    };
    let semitones = sounding_transpose(score, &address)?;
    if measure.key_sig.is_none()
        && let Some(previous_index) = measure_index.checked_sub(1)
        && sounding_transpose(
            score,
            &NoteAddr {
                measure: previous_index,
                ..address.clone()
            },
        ) != Some(semitones)
    {
        return None;
    }
    let explicit = staff
        .measures
        .iter()
        .take(measure_index + 1)
        .rev()
        .find_map(|measure| measure.key_sig.as_ref());
    // A global score key is not enough to tell whether a transposing staff's
    // written key has already been converted to concert pitch.
    let written = if semitones == 0 {
        explicit.unwrap_or(&score.settings.key_signature)
    } else {
        explicit?
    };
    Some(KeySignature {
        fifths: transpose_fifths(written.fifths, &written.mode, semitones),
        mode: written.mode.clone(),
    })
}

pub(super) fn agreed_concert_key_at_measure(
    score: &Score,
    measure_index: usize,
) -> Option<KeySignature> {
    let mut agreed: Option<KeySignature> = None;
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let measure = staff.measures.get(measure_index)?;
            let contributes = measure.voices.iter().flatten().any(|note| {
                (!note.is_rest && !note.is_unpitched && !note.pitches.is_empty())
                    || note.chord_symbol.is_some()
            });
            if !contributes {
                continue;
            }
            let candidate = concert_key_at_measure(score, part_index, staff_index, measure_index)?;
            if let Some(previous) = &agreed
                && previous != &candidate
            {
                return None;
            }
            agreed = Some(candidate);
        }
    }
    agreed
}

pub(super) fn agreed_concert_key_for_addresses<'a>(
    score: &Score,
    addresses: impl IntoIterator<Item = &'a NoteAddr>,
) -> Option<KeySignature> {
    let mut agreed: Option<KeySignature> = None;
    for address in addresses {
        let candidate =
            concert_key_at_measure(score, address.part, address.staff, address.measure)?;
        if agreed
            .as_ref()
            .is_some_and(|previous| previous != &candidate)
        {
            return None;
        }
        agreed = Some(candidate);
    }
    agreed
}

pub(super) struct TieStartCandidate {
    pub(super) address: NoteAddr,
    pub(super) within_measure_start: f64,
    pub(super) absolute_end: f64,
}

pub(super) type TieStartIndex = HashMap<(usize, i32), Vec<TieStartCandidate>>;

pub(super) fn tie_start_index(score: &Score, starts: &[Vec<Vec<f64>>]) -> TieStartIndex {
    const EPSILON: f64 = 1e-7;
    let mut index: TieStartIndex = HashMap::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, &measure_start) in
                starts[part_index][staff_index].iter().enumerate()
            {
                let bar_length = staff.measure_beats(measure_index, &score.settings.time_signature);
                for event in
                    written_staff_measure_events(score, part_index, staff_index, measure_index)
                {
                    if event.note.is_rest
                        || event.note.is_unpitched
                        || event.end - event.start <= EPSILON
                        || event.end > bar_length + EPSILON
                        || !measure_start.is_finite()
                    {
                        continue;
                    }
                    let Some(transpose) = sounding_transpose(score, &event.address) else {
                        continue;
                    };
                    for (pitch_index, pitch) in event.note.pitches.iter().enumerate() {
                        if event.note.pitch_tie_start(pitch_index) {
                            let cents = pitch.to_midi_cents() + i32::from(transpose) * 100;
                            index
                                .entry((part_index, cents))
                                .or_default()
                                .push(TieStartCandidate {
                                    address: event.address.clone(),
                                    within_measure_start: event.start,
                                    absolute_end: measure_start + event.end,
                                });
                        }
                    }
                }
            }
        }
    }
    index
}

/// A continuation needs a matching tie start in the same part at the same
/// absolute beat and sounding pitch. It may cross voices or staves. If the
/// source explicitly identifies its predecessor, that location must match.
pub(super) fn is_tied_continuation(
    score: &Score,
    event: &WrittenEvent<'_>,
    pitch_index: usize,
    starts: &[Vec<Vec<f64>>],
    tie_starts: &TieStartIndex,
) -> bool {
    const EPSILON: f64 = 1e-7;
    if !event.note.pitch_tie_end(pitch_index) {
        return false;
    }
    let Some(pitch) = event.note.pitches.get(pitch_index) else {
        return false;
    };
    let Some(transpose) = sounding_transpose(score, &event.address) else {
        return false;
    };
    let Some(&measure_start) = starts
        .get(event.address.part)
        .and_then(|part| part.get(event.address.staff))
        .and_then(|staff| staff.get(event.address.measure))
    else {
        return false;
    };
    let absolute_start = measure_start + event.start;
    if !absolute_start.is_finite() {
        return false;
    }
    let cents = pitch.to_midi_cents() + i32::from(transpose) * 100;
    let explicit_source = event
        .note
        .pitch_tie_sources
        .get(pitch_index)
        .and_then(Option::as_ref);
    tie_starts
        .get(&(event.address.part, cents))
        .is_some_and(|candidates| {
            candidates.iter().any(|candidate| {
                (candidate.absolute_end - absolute_start).abs() < EPSILON
                    && explicit_source.is_none_or(|source| {
                        source.matches(
                            &event.address,
                            &candidate.address,
                            candidate.within_measure_start - event.start,
                        )
                    })
            })
        })
}

pub(super) fn has_new_pitched_attack(
    score: &Score,
    event: &WrittenEvent<'_>,
    starts: &[Vec<Vec<f64>>],
    tie_starts: &TieStartIndex,
) -> bool {
    event
        .note
        .pitches
        .iter()
        .enumerate()
        .any(|(index, _)| !is_tied_continuation(score, event, index, starts, tie_starts))
}

/// Use the same written-to-sounding semitone offsets as playback. The
/// original spelling is retained when there is no transposition; otherwise
/// enharmonic spelling follows the concert key used for this analysis pass.
pub(super) fn concert_pitch(
    score: &Score,
    event: &WrittenEvent<'_>,
    pitch: &Pitch,
    key: &KeySignature,
) -> Option<Pitch> {
    let semitones = sounding_transpose(score, &event.address)?;
    if semitones == 0 {
        return Some(pitch.clone());
    }
    let base =
        (pitch.to_midi_cents() - i32::from(pitch.microtone_cents)) / 100 + i32::from(semitones);
    let step_index = match pitch.step {
        Step::C => 0,
        Step::D => 1,
        Step::E => 2,
        Step::F => 3,
        Step::G => 4,
        Step::A => 5,
        Step::B => 6,
    };
    // Diatonic interval for the chromatic shift. For example, -2 is a major
    // second down and -9 is a major sixth down, preserving C -> Eb for an
    // E-flat instrument even when the global key has no flats.
    const DIATONIC_STEPS: [i32; 12] = [0, 0, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6];
    let shift =
        semitones.div_euclid(12) as i32 * 7 + DIATONIC_STEPS[semitones.rem_euclid(12) as usize];
    let diatonic = i32::from(pitch.octave) * 7 + step_index + shift;
    let step = match diatonic.rem_euclid(7) {
        0 => Step::C,
        1 => Step::D,
        2 => Step::E,
        3 => Step::F,
        4 => Step::G,
        5 => Step::A,
        _ => Step::B,
    };
    let octave = diatonic.div_euclid(7);
    let alter = base - (octave + 1) * 12 - i32::from(step.to_semitone());
    if let (Ok(octave), Ok(alter)) = (i8::try_from(octave), i8::try_from(alter))
        && (-2..=2).contains(&alter)
    {
        return Pitch::try_with_microtone(step, octave, alter, pitch.microtone_cents);
    }
    let mut result = Pitch::from_midi((60 + base.rem_euclid(12)) as u8, key.fifths < 0);
    let octave =
        (base - i32::from(result.step.to_semitone()) - i32::from(result.alter)).div_euclid(12) - 1;
    result.octave = i8::try_from(octave).ok()?;
    result.microtone_cents = pitch.microtone_cents;
    Some(result)
}

/// Infer chords from simultaneous sounding notes, retaining authored chord symbols.
///
/// This opt-in pass groups all parts, staves and voices at each written pitched
/// onset. It avoids treating consecutive notes of a melody as one chord. It does
/// not expand repeats or infer a harmonic rhythm where no note starts. Unequal
/// bar partitions are aligned by absolute written beats when every staff has
/// the same validated total length. Roman numerals use the concert key only
/// when all active contributing staves agree, or when the caller supplies one.
/// Output positions use the first available staff's bars.
pub fn analyze_vertical_sonorities(score: &Score) -> Vec<VerticalSonority> {
    analyze_vertical_sonorities_report(score).sonorities
}

pub fn analyze_vertical_sonorities_report(score: &Score) -> VerticalAnalysisReport {
    analyze_vertical_sonorities_with_key(score, None)
}

/// Infer vertical chords in an independently chosen global key.
///
/// Use this when a corpus has a known or separately estimated global key;
/// local key-signature changes in the score are ignored for this pass.
pub fn analyze_vertical_sonorities_in_key(
    score: &Score,
    key: &KeySignature,
) -> Vec<VerticalSonority> {
    analyze_vertical_sonorities_in_key_report(score, key).sonorities
}

pub fn analyze_vertical_sonorities_in_key_report(
    score: &Score,
    key: &KeySignature,
) -> VerticalAnalysisReport {
    analyze_vertical_sonorities_with_key(score, Some(key))
}

/// Add conservative opt-in chords when notes within a bar arpeggiate a complete
/// tertian chord. A bar start uses its first half, and a later onset may use
/// notes up to the next detected sonority within half a beat. A three-note
/// melody is never promoted by the bar-start rule. Evidence includes the later
/// notes used for each inference.
pub fn analyze_arpeggiated_bars_report(score: &Score) -> VerticalAnalysisReport {
    analyze_arpeggiated_bars_with_key(score, None)
}

/// As [`analyze_arpeggiated_bars_report`], using a caller-supplied concert key.
pub fn analyze_arpeggiated_bars_in_key_report(
    score: &Score,
    key: &KeySignature,
) -> VerticalAnalysisReport {
    analyze_arpeggiated_bars_with_key(score, Some(key))
}

/// Find conservative dominant-to-tonic resolutions from opt-in vertical chords.
///
/// A candidate requires a preceding un-applied dominant, a tonic chord, a
/// sounding bass pitch class to rise by five semitones modulo 12, and the
/// outer voices to finish in the same pitch class. This identifies a supported
/// authentic-cadence *candidate*; it does not distinguish perfect from
/// imperfect authentic cadence or assert a phrase ending.
pub fn analyze_vertical_cadences_report(score: &Score) -> VerticalCadenceReport {
    analyze_vertical_cadences_with_key(score, None)
}

/// As [`analyze_vertical_cadences_report`], with a caller-supplied concert key.
pub fn analyze_vertical_cadences_in_key_report(
    score: &Score,
    key: &KeySignature,
) -> VerticalCadenceReport {
    analyze_vertical_cadences_with_key(score, Some(key))
}

pub(super) fn is_plain_roman(roman: &str, numeral: &str) -> bool {
    if roman.contains('/') {
        return false;
    }
    roman.strip_prefix(numeral).is_some_and(|suffix| {
        suffix.is_empty() || suffix.starts_with(|character: char| character.is_ascii_digit())
    })
}

pub(super) fn active_outer_sounding_semitones(
    score: &Score,
    measure: usize,
    beat: f64,
) -> Option<(i32, i32)> {
    const EPSILON: f64 = 1e-7;
    let mut bass = None;
    let mut top = None;
    for event in written_measure_events(score, measure) {
        if event.start > beat + EPSILON
            || event.end <= beat + EPSILON
            || event.note.is_rest
            || event.note.is_unpitched
        {
            continue;
        }
        let transpose = i32::from(sounding_transpose(score, &event.address)?);
        for pitch in &event.note.pitches {
            let cents = pitch.to_midi_cents() + transpose * 100;
            if cents.rem_euclid(100) != 0 {
                return None;
            }
            let semitone = cents / 100;
            bass = Some(bass.map_or(semitone, |low: i32| low.min(semitone)));
            top = Some(top.map_or(semitone, |high: i32| high.max(semitone)));
        }
    }
    Some((bass?, top?))
}

pub(super) fn analyze_vertical_cadences_with_key(
    score: &Score,
    key_override: Option<&KeySignature>,
) -> VerticalCadenceReport {
    let report = analyze_arpeggiated_bars_with_key(score, key_override);
    let mut result = VerticalCadenceReport {
        cadence_candidates: Vec::new(),
        timeline_issues: report.timeline_issues,
    };
    // The outer-pitch helper uses each staff's physical measure index.
    if valid_alternate_bar_partition(score, &vertical_measure_starts(score)).is_some() {
        return result;
    }
    let mut sonorities: Vec<_> = report.sonorities.iter().collect();
    sonorities.sort_by(|left, right| {
        left.measure
            .cmp(&right.measure)
            .then_with(|| left.beat.total_cmp(&right.beat))
    });
    for (index, current) in sonorities.iter().enumerate() {
        if result
            .timeline_issues
            .iter()
            .any(|issue| issue.measure == current.measure)
        {
            continue;
        }
        let Some(roman) = current.label.roman_numeral.as_deref() else {
            continue;
        };
        if !is_plain_roman(roman, "I") {
            continue;
        }
        let previous = sonorities[index.saturating_sub(8)..index]
            .iter()
            .rev()
            .find(|previous| {
                current.measure.saturating_sub(previous.measure) <= 1
                    && previous
                        .label
                        .roman_numeral
                        .as_deref()
                        .is_some_and(|label| label != roman)
            });
        let Some(previous) = previous else {
            continue;
        };
        if result
            .timeline_issues
            .iter()
            .any(|issue| issue.measure == previous.measure)
            || !previous
                .label
                .roman_numeral
                .as_deref()
                .is_some_and(|label| is_plain_roman(label, "V"))
        {
            continue;
        }
        let Some((previous_bass, _)) =
            active_outer_sounding_semitones(score, previous.measure, previous.beat)
        else {
            continue;
        };
        let Some((current_bass, current_top)) =
            active_outer_sounding_semitones(score, current.measure, current.beat)
        else {
            continue;
        };
        if (current_bass - previous_bass).rem_euclid(12) != 5
            || (current_top - current_bass).rem_euclid(12) != 0
        {
            continue;
        }
        let mut evidence = previous.label.evidence.clone();
        for address in &current.label.evidence {
            if !evidence.contains(address) {
                evidence.push(address.clone());
            }
        }
        result.cadence_candidates.push(CadenceCandidate {
            from: previous.label.address.clone(),
            to: current.label.address.clone(),
            kind: CadenceKind::Authentic,
            confidence: if current.beat.abs() < 1e-7 { 70 } else { 55 },
            rule_id: "vertical-dominant-tonic-outer-voices".to_string(),
            evidence,
        });
    }
    result
}

pub(super) fn analyze_arpeggiated_bars_with_key(
    score: &Score,
    key_override: Option<&KeySignature>,
) -> VerticalAnalysisReport {
    const EPSILON: f64 = 1e-7;
    let mut report = analyze_vertical_sonorities_with_key(score, key_override);
    let starts = vertical_measure_starts(score);
    // A physical bar in one staff must not be mistaken for the same time span
    // in another staff when their bar partitions differ.
    if valid_alternate_bar_partition(score, &starts).is_some() {
        return report;
    }
    let tie_starts = tie_start_index(score, &starts);
    let Some(reference) = score.parts.first().and_then(|part| part.staves.first()) else {
        return report;
    };
    for measure_index in 0..reference.measures.len() {
        if report
            .timeline_issues
            .iter()
            .any(|issue| issue.measure == measure_index)
            || report
                .sonorities
                .iter()
                .any(|item| item.measure == measure_index && item.beat.abs() < EPSILON)
        {
            continue;
        }
        let length = reference.measure_beats(measure_index, &score.settings.time_signature);
        if !length.is_finite() || length <= 0.0 {
            continue;
        }
        let window = (length / 2.0).min(2.0);
        let written = written_measure_events(score, measure_index);
        let opening: Vec<_> = written
            .iter()
            .filter(|event| {
                !event.note.is_rest
                    && !event.note.is_unpitched
                    && !event.note.pitches.is_empty()
                    && event.end > event.start + EPSILON
                    && event.start < window - EPSILON
            })
            .collect();
        if opening.len() < 4
            || !opening.iter().any(|event| {
                event.start.abs() < EPSILON
                    && has_new_pitched_attack(score, event, &starts, &tie_starts)
            })
            || opening
                .iter()
                .any(|event| event.start > EPSILON && event.note.chord_symbol.is_some())
        {
            continue;
        }
        let resolved_key = key_override
            .cloned()
            .or_else(|| agreed_concert_key_at_measure(score, measure_index));
        let spelling_key = resolved_key
            .as_ref()
            .unwrap_or(&score.settings.key_signature);
        let Some(pitches): Option<Vec<_>> = opening
            .iter()
            .flat_map(|event| {
                event
                    .note
                    .pitches
                    .iter()
                    .map(|pitch| concert_pitch(score, event, pitch, spelling_key))
            })
            .collect()
        else {
            continue;
        };
        let Some(chord) = detect_chord(&pitches) else {
            continue;
        };
        if !matches!(
            chord.kind.as_str(),
            "major"
                | "minor"
                | "diminished"
                | "augmented"
                | "dominant"
                | "major-seventh"
                | "minor-seventh"
                | "diminished-seventh"
                | "half-diminished"
        ) {
            continue;
        }
        let Some(anchor) = opening.iter().find(|event| event.start.abs() < EPSILON) else {
            continue;
        };
        report.sonorities.push(VerticalSonority {
            measure: measure_index,
            beat: 0.0,
            label: ChordLabel {
                address: anchor.address.clone(),
                name: chord_name(&chord),
                roman_numeral: resolved_key
                    .as_ref()
                    .and_then(|key| roman_numeral_figured(&chord, key)),
                chord,
                confidence: 55,
                rule_id: "bar-arpeggio-template".to_string(),
                evidence: opening.iter().map(|event| event.address.clone()).collect(),
            },
        });
    }
    // A note that begins shortly before an identified vertical chord can be
    // its arpeggiated opening. Complete only when the intervening pitches form
    // an exact tertian template; a chromatic approach note rejects it.
    for measure_index in 0..reference.measures.len() {
        if report
            .timeline_issues
            .iter()
            .any(|issue| issue.measure == measure_index)
        {
            continue;
        }
        let written = written_measure_events(score, measure_index);
        let known: Vec<_> = report
            .sonorities
            .iter()
            .filter(|item| item.measure == measure_index)
            .cloned()
            .collect();
        let mut onsets: Vec<_> = written
            .iter()
            .filter(|event| {
                !event.note.is_rest
                    && !event.note.is_unpitched
                    && !event.note.pitches.is_empty()
                    && event.end > event.start + EPSILON
                    && has_new_pitched_attack(score, event, &starts, &tie_starts)
            })
            .map(|event| event.start)
            .collect();
        onsets.sort_by(f64::total_cmp);
        onsets.dedup_by(|left, right| (*left - *right).abs() < EPSILON);
        for onset in onsets {
            if known.iter().any(|item| (item.beat - onset).abs() < EPSILON) {
                continue;
            }
            let Some(next) = known
                .iter()
                .find(|item| item.beat > onset + EPSILON && item.beat <= onset + 0.5 + EPSILON)
            else {
                continue;
            };
            let opening: Vec<_> = written
                .iter()
                .filter(|event| {
                    !event.note.is_rest
                        && !event.note.is_unpitched
                        && !event.note.pitches.is_empty()
                        && event.end > onset + EPSILON
                        && event.start <= next.beat + EPSILON
                })
                .collect();
            let resolved_key = key_override
                .cloned()
                .or_else(|| agreed_concert_key_at_measure(score, measure_index));
            let spelling_key = resolved_key
                .as_ref()
                .unwrap_or(&score.settings.key_signature);
            let Some(pitches): Option<Vec<_>> = opening
                .iter()
                .flat_map(|event| {
                    event
                        .note
                        .pitches
                        .iter()
                        .map(|pitch| concert_pitch(score, event, pitch, spelling_key))
                })
                .collect()
            else {
                continue;
            };
            let Some(chord) = detect_chord(&pitches) else {
                continue;
            };
            if !matches!(
                chord.kind.as_str(),
                "major"
                    | "minor"
                    | "diminished"
                    | "augmented"
                    | "dominant"
                    | "major-seventh"
                    | "minor-seventh"
                    | "diminished-seventh"
                    | "half-diminished"
            ) {
                continue;
            }
            let Some(anchor) = opening.iter().find(|event| {
                (event.start - onset).abs() < EPSILON
                    && has_new_pitched_attack(score, event, &starts, &tie_starts)
            }) else {
                continue;
            };
            report.sonorities.push(VerticalSonority {
                measure: measure_index,
                beat: onset,
                label: ChordLabel {
                    address: anchor.address.clone(),
                    name: chord_name(&chord),
                    roman_numeral: resolved_key
                        .as_ref()
                        .and_then(|key| roman_numeral_figured(&chord, key)),
                    chord,
                    confidence: 45,
                    rule_id: "forward-completed-sonority".to_string(),
                    evidence: opening.iter().map(|event| event.address.clone()).collect(),
                },
            });
        }
    }
    report.sonorities.sort_by(|left, right| {
        left.measure
            .cmp(&right.measure)
            .then_with(|| left.beat.total_cmp(&right.beat))
    });
    report
}

pub(super) struct AbsoluteWrittenEvent<'a> {
    pub(super) start: f64,
    pub(super) end: f64,
    pub(super) written: WrittenEvent<'a>,
}

/// A different physical bar partition is usable only when every staff spans
/// the same finite score length and every local note fits its own bar.
pub(super) fn valid_alternate_bar_partition(
    score: &Score,
    starts: &[Vec<Vec<f64>>],
) -> Option<(usize, usize)> {
    const EPSILON: f64 = 1e-7;
    let (reference_part, reference_staff, reference) = score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(part_index, part)| {
            part.staves
                .iter()
                .enumerate()
                .map(move |(staff_index, staff)| (part_index, staff_index, staff))
        })
        .next()?;
    if reference.measures.is_empty() {
        return None;
    }
    let reference_starts = starts.get(reference_part)?.get(reference_staff)?;
    let reference_last = reference.measures.len() - 1;
    let reference_total = reference_starts.get(reference_last)?
        + reference.measure_beats(reference_last, &score.settings.time_signature);
    if !reference_total.is_finite() || reference_total <= 0.0 {
        return None;
    }
    let mut differs = false;
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let staff_starts = starts.get(part_index)?.get(staff_index)?;
            let last = staff.measures.len().checked_sub(1)?;
            let total =
                staff_starts.get(last)? + staff.measure_beats(last, &score.settings.time_signature);
            if !total.is_finite() || (total - reference_total).abs() > EPSILON {
                return None;
            }
            differs |= staff.measures.len() != reference.measures.len();
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                let start = *staff_starts.get(measure_index)?;
                let length = staff.measure_beats(measure_index, &score.settings.time_signature);
                if !start.is_finite()
                    || !length.is_finite()
                    || length <= 0.0
                    || measure
                        .actual_length
                        .is_some_and(|actual| actual.beats().is_none())
                {
                    return None;
                }
                if let Some(reference_start) = reference_starts.get(measure_index) {
                    differs |= (start - reference_start).abs() > EPSILON;
                    differs |= (length
                        - reference.measure_beats(measure_index, &score.settings.time_signature))
                    .abs()
                        > EPSILON;
                }
                for voice in &measure.voices {
                    let mut elapsed = 0.0;
                    for note in voice {
                        let duration = if voice.len() == 1 && note.is_plain_whole_rest() {
                            length
                        } else {
                            note.beats()
                        };
                        if !duration.is_finite() || duration < 0.0 {
                            return None;
                        }
                        elapsed += duration;
                    }
                    if elapsed > length + EPSILON {
                        return None;
                    }
                }
            }
        }
    }
    differs.then_some((reference_part, reference_staff))
}

pub(super) fn analyze_vertical_sonorities_on_absolute_timeline(
    score: &Score,
    starts: &[Vec<Vec<f64>>],
    tie_starts: &TieStartIndex,
    reference_part: usize,
    reference_staff: usize,
    key_override: Option<&KeySignature>,
) -> VerticalAnalysisReport {
    const EPSILON: f64 = 1e-7;
    let reference = &score.parts[reference_part].staves[reference_staff];
    let reference_starts = &starts[reference_part][reference_staff];
    let mut events = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, &measure_start) in starts[part_index][staff_index]
                .iter()
                .enumerate()
                .take(staff.measures.len())
            {
                for written in
                    written_staff_measure_events(score, part_index, staff_index, measure_index)
                {
                    events.push(AbsoluteWrittenEvent {
                        start: measure_start + written.start,
                        end: measure_start + written.end,
                        written,
                    });
                }
            }
        }
    }
    let mut key = key_override
        .cloned()
        .unwrap_or_else(|| score.settings.key_signature.clone());
    let mut result = Vec::new();
    let mut timeline_issues = Vec::new();
    for (measure_index, measure) in reference.measures.iter().enumerate() {
        let bar_start = reference_starts[measure_index];
        let bar_end =
            bar_start + reference.measure_beats(measure_index, &score.settings.time_signature);
        if key_override.is_none()
            && let Some(next_key) = &measure.key_sig
        {
            key = next_key.clone();
        }
        let window: Vec<_> = events
            .iter()
            .filter(|event| {
                (event.start < bar_end - EPSILON && event.end > bar_start + EPSILON)
                    || (event.start >= bar_start - EPSILON
                        && event.start < bar_end - EPSILON
                        && event.written.note.chord_symbol.is_some())
            })
            .collect();
        let mut invalid = false;
        for event in &window {
            if event.written.note.is_rest || event.written.note.is_unpitched {
                continue;
            }
            if event
                .written
                .note
                .pitches
                .iter()
                .any(|pitch| concert_pitch(score, &event.written, pitch, &key).is_none())
            {
                timeline_issues.push(VerticalTimelineIssue {
                    measure: event.written.address.measure,
                    part: event.written.address.part,
                    staff: event.written.address.staff,
                    kind: VerticalTimelineIssueKind::UnrepresentableConcertPitch,
                });
                invalid = true;
            }
        }
        if invalid {
            continue;
        }
        let mut authored = Vec::new();
        let mut sounding = Vec::new();
        let mut onsets = Vec::new();
        for event in &window {
            if event.start >= bar_start - EPSILON
                && let Some(chord) = &event.written.note.chord_symbol
            {
                authored.push((event.start, event.written.address.clone(), chord));
                onsets.push(event.start);
            }
            if !event.written.note.is_rest
                && !event.written.note.is_unpitched
                && !event.written.note.pitches.is_empty()
                && event.end - event.start > EPSILON
            {
                sounding.push(*event);
                if event.start >= bar_start - EPSILON
                    && has_new_pitched_attack(score, &event.written, starts, tie_starts)
                {
                    onsets.push(event.start);
                }
            }
        }
        onsets.sort_by(f64::total_cmp);
        onsets.dedup_by(|left, right| (*left - *right).abs() < EPSILON);
        for onset in onsets {
            let authored_here: Vec<_> = authored
                .iter()
                .filter(|(start, _, _)| (*start - onset).abs() < EPSILON)
                .collect();
            let active: Vec<_> = sounding
                .iter()
                .filter(|event| event.start <= onset + EPSILON && event.end > onset + EPSILON)
                .collect();
            let resolved_key = key_override.cloned().or_else(|| {
                agreed_concert_key_for_addresses(
                    score,
                    active
                        .iter()
                        .map(|event| &event.written.address)
                        .chain(authored_here.iter().map(|entry| &entry.1)),
                )
            });
            if !authored_here.is_empty() {
                result.extend(authored_here.into_iter().map(|(_, address, chord)| {
                    VerticalSonority {
                        measure: measure_index,
                        beat: onset - bar_start,
                        label: ChordLabel {
                            address: address.clone(),
                            chord: (*chord).clone(),
                            name: chord_name(chord),
                            roman_numeral: resolved_key
                                .as_ref()
                                .filter(|_| sounding_transpose(score, address) == Some(0))
                                .and_then(|key| roman_numeral_figured(chord, key)),
                            confidence: 100,
                            rule_id: "authored-chord-symbol".to_string(),
                            evidence: vec![address.clone()],
                        },
                    }
                }));
                continue;
            }
            let Some(pitches): Option<Vec<_>> = active
                .iter()
                .flat_map(|event| {
                    event
                        .written
                        .note
                        .pitches
                        .iter()
                        .map(|pitch| concert_pitch(score, &event.written, pitch, &key))
                })
                .collect()
            else {
                continue;
            };
            let Some(chord) = detect_chord(&pitches) else {
                continue;
            };
            let Some(anchor) = active.iter().find(|event| {
                (event.start - onset).abs() < EPSILON
                    && has_new_pitched_attack(score, &event.written, starts, tie_starts)
            }) else {
                continue;
            };
            result.push(VerticalSonority {
                measure: measure_index,
                beat: onset - bar_start,
                label: ChordLabel {
                    address: anchor.written.address.clone(),
                    name: chord_name(&chord),
                    roman_numeral: resolved_key
                        .as_ref()
                        .and_then(|key| roman_numeral_figured(&chord, key)),
                    chord,
                    confidence: 70,
                    rule_id: "vertical-sonority-template".to_string(),
                    evidence: active
                        .iter()
                        .map(|event| event.written.address.clone())
                        .collect(),
                },
            });
        }
    }
    VerticalAnalysisReport {
        sonorities: result,
        timeline_issues,
    }
}

pub(super) fn analyze_vertical_sonorities_with_key(
    score: &Score,
    key_override: Option<&KeySignature>,
) -> VerticalAnalysisReport {
    const EPSILON: f64 = 1e-7;
    let measure_count = score
        .parts
        .iter()
        .flat_map(|part| part.staves.iter())
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0);
    let mut key = key_override
        .cloned()
        .unwrap_or_else(|| score.settings.key_signature.clone());
    let mut result = Vec::new();
    let mut timeline_issues = Vec::new();
    let starts = vertical_measure_starts(score);
    let tie_starts = tie_start_index(score, &starts);
    if let Some((reference_part, reference_staff)) = valid_alternate_bar_partition(score, &starts) {
        return analyze_vertical_sonorities_on_absolute_timeline(
            score,
            &starts,
            &tie_starts,
            reference_part,
            reference_staff,
            key_override,
        );
    }

    for measure_index in 0..measure_count {
        let issues = vertical_measure_alignment_issues(score, &starts, measure_index);
        if !issues.is_empty() {
            timeline_issues.extend(issues);
            continue;
        }
        if key_override.is_none()
            && let Some(next_key) = score
                .parts
                .iter()
                .flat_map(|part| part.staves.iter())
                .filter_map(|staff| staff.measures.get(measure_index))
                .find_map(|measure| measure.key_sig.as_ref())
        {
            key = next_key.clone();
        }
        let resolved_key = key_override
            .cloned()
            .or_else(|| agreed_concert_key_at_measure(score, measure_index));
        let spelling_key = resolved_key.as_ref().unwrap_or(&key);
        let written = written_measure_events(score, measure_index);
        let mut unrepresentable = Vec::new();
        for event in &written {
            if event.note.is_rest || event.note.is_unpitched {
                continue;
            }
            for pitch in &event.note.pitches {
                if concert_pitch(score, event, pitch, spelling_key).is_none() {
                    unrepresentable.push(VerticalTimelineIssue {
                        measure: measure_index,
                        part: event.address.part,
                        staff: event.address.staff,
                        kind: VerticalTimelineIssueKind::UnrepresentableConcertPitch,
                    });
                }
            }
        }
        if !unrepresentable.is_empty() {
            timeline_issues.extend(unrepresentable);
            continue;
        }
        let mut sounding = Vec::new();
        let mut authored = Vec::new();
        let mut onsets = Vec::new();
        for event in &written {
            if let Some(chord) = &event.note.chord_symbol {
                let authored_key = resolved_key
                    .as_ref()
                    .filter(|_| sounding_transpose(score, &event.address) == Some(0));
                authored.push((
                    event.start,
                    ChordLabel {
                        address: event.address.clone(),
                        chord: chord.clone(),
                        name: chord_name(chord),
                        roman_numeral: authored_key
                            .and_then(|key| roman_numeral_figured(chord, key)),
                        confidence: 100,
                        rule_id: "authored-chord-symbol".to_string(),
                        evidence: vec![event.address.clone()],
                    },
                ));
                onsets.push(event.start);
            }
            if !event.note.is_rest
                && !event.note.is_unpitched
                && !event.note.pitches.is_empty()
                && event.end - event.start > EPSILON
            {
                sounding.push(event);
                if has_new_pitched_attack(score, event, &starts, &tie_starts) {
                    onsets.push(event.start);
                }
            }
        }
        onsets.sort_by(f64::total_cmp);
        onsets.dedup_by(|left, right| (*left - *right).abs() < EPSILON);
        for beat in onsets {
            let authored_here: Vec<_> = authored
                .iter()
                .filter(|(onset, _)| (*onset - beat).abs() < EPSILON)
                .collect();
            if !authored_here.is_empty() {
                result.extend(
                    authored_here
                        .into_iter()
                        .map(|(_, label)| VerticalSonority {
                            measure: measure_index,
                            beat,
                            label: label.clone(),
                        }),
                );
                continue;
            }
            let active: Vec<_> = sounding
                .iter()
                .filter(|event| event.start <= beat + EPSILON && event.end > beat + EPSILON)
                .collect();
            let Some(pitches): Option<Vec<_>> = active
                .iter()
                .flat_map(|event| {
                    event
                        .note
                        .pitches
                        .iter()
                        .map(|pitch| concert_pitch(score, event, pitch, spelling_key))
                })
                .collect()
            else {
                continue;
            };
            let Some(chord) = detect_chord(&pitches) else {
                continue;
            };
            let Some(anchor) = active.iter().find(|event| {
                (event.start - beat).abs() < EPSILON
                    && has_new_pitched_attack(score, event, &starts, &tie_starts)
            }) else {
                continue;
            };
            result.push(VerticalSonority {
                measure: measure_index,
                beat,
                label: ChordLabel {
                    address: anchor.address.clone(),
                    name: chord_name(&chord),
                    roman_numeral: resolved_key
                        .as_ref()
                        .and_then(|key| roman_numeral_figured(&chord, key)),
                    chord,
                    confidence: 70,
                    rule_id: "vertical-sonority-template".to_string(),
                    evidence: active.iter().map(|event| event.address.clone()).collect(),
                },
            });
        }
    }
    VerticalAnalysisReport {
        sonorities: result,
        timeline_issues,
    }
}
