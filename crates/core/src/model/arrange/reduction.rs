//! Reduction of a full score to accordion parts, with its losses reported.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccordionLossPolicy {
    RequireAll,
    PermitReduction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccordionReductionOptions {
    pub right_hand_part_index: Option<usize>,
    /// Empty means all other pitched parts in source order.
    pub left_hand_part_indices: Vec<usize>,
    pub loss_policy: AccordionLossPolicy,
    pub octave_fit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccordionReductionDiagnostic {
    pub code: String,
    pub message: String,
    pub source: Option<NoteAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccordionSourceMapping {
    pub source: NoteAddr,
    /// None exactly when the selected loss policy permits this source note to be omitted.
    pub target: Option<NoteAddr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccordionReductionResult {
    /// None when a requested lossless reduction or source structure cannot be represented.
    pub score: Option<Score>,
    pub resolved_options: AccordionReductionOptions,
    pub diagnostics: Vec<AccordionReductionDiagnostic>,
    pub source_map: Vec<AccordionSourceMapping>,
    pub transposition_semitones: i8,
    pub contract_version: u16,
}

pub(super) fn reduction_error(
    options: AccordionReductionOptions,
    code: &str,
    message: impl Into<String>,
) -> AccordionReductionResult {
    AccordionReductionResult {
        score: None,
        resolved_options: options,
        diagnostics: vec![AccordionReductionDiagnostic {
            code: code.to_string(),
            message: message.into(),
            source: None,
            source_location: None,
        }],
        source_map: Vec::new(),
        transposition_semitones: 0,
        contract_version: 1,
    }
}

pub(super) fn same_reduction_bar(a: &Measure, b: &Measure) -> bool {
    a.number == b.number
        && a.actual_length == b.actual_length
        && a.time_sig == b.time_sig
        && a.barline_left == b.barline_left
        && a.barline_right == b.barline_right
        && a.volta == b.volta
        && a.section_break == b.section_break
        && a.measure_repeat == b.measure_repeat
}

pub(super) fn reduction_measure_metadata(measure: &Measure) -> serde_json::Value {
    let mut metadata = measure.clone();
    metadata.voices = [vec![], vec![], vec![], vec![]];
    metadata.source_voice_numbers = [None; 4];
    serde_json::to_value(metadata).unwrap_or(serde_json::Value::Null)
}

pub(super) fn source_voice_addresses(
    score: &Score,
    part: usize,
    staff: usize,
    voice: usize,
) -> Vec<NoteAddr> {
    score.parts[part].staves[staff]
        .measures
        .iter()
        .enumerate()
        .flat_map(|(measure, bar)| {
            bar.voices[voice]
                .iter()
                .enumerate()
                .filter(|(_, note)| !note.is_rest)
                .map(move |(note, _)| NoteAddr {
                    part,
                    staff,
                    measure,
                    voice,
                    note,
                })
        })
        .collect()
}

/// Reduce authored parts onto two accordion staves with explicit part selection and loss policy.
/// Selected voices are copied into separate score voices, so ties, tuplets and source note IDs
/// survive without onset bucketing or note shortening. Voice capacity and unselected notes are
/// either reported as source-located omissions or rejected before returning a score.
pub fn arrange_for_accordion_with_options(
    score: &Score,
    mut options: AccordionReductionOptions,
) -> AccordionReductionResult {
    let analysis = analyze_for_accordion(score);
    let Some(right) = options.right_hand_part_index.or_else(|| {
        analysis
            .candidates
            .first()
            .map(|candidate| candidate.part_index)
    }) else {
        return reduction_error(
            options,
            "no-pitched-part",
            "no pitched source part is available",
        );
    };
    if right >= score.parts.len() || is_percussion_part(&score.parts[right]) {
        return reduction_error(
            options,
            "invalid-selection",
            "right-hand part is invalid or percussion",
        );
    }
    options.right_hand_part_index = Some(right);
    if options.left_hand_part_indices.is_empty() {
        options.left_hand_part_indices = analysis
            .candidates
            .iter()
            .map(|candidate| candidate.part_index)
            .filter(|index| *index != right)
            .collect();
    }
    let left_indices = &options.left_hand_part_indices;
    if left_indices.is_empty()
        || left_indices.iter().any(|index| {
            *index >= score.parts.len()
                || *index == right
                || is_percussion_part(&score.parts[*index])
        })
        || {
            let mut seen = std::collections::BTreeSet::new();
            left_indices.iter().any(|index| !seen.insert(index))
        }
    {
        return reduction_error(
            options,
            "invalid-selection",
            "left-hand selection must contain distinct pitched parts other than the right hand",
        );
    }
    let right_staff = match score.parts[right].staves.first() {
        Some(staff) if !staff.measures.is_empty() => staff,
        _ => {
            return reduction_error(
                options,
                "unsupported-source",
                "right-hand part has no staff or measures",
            );
        }
    };
    for &part_index in left_indices {
        let Some(staff) = score.parts[part_index].staves.first() else {
            return reduction_error(
                options,
                "unsupported-source",
                format!("left-hand part {part_index} has no staff"),
            );
        };
        if staff.measures.len() != right_staff.measures.len()
            || staff
                .measures
                .iter()
                .zip(&right_staff.measures)
                .any(|(a, b)| !same_reduction_bar(a, b))
        {
            return reduction_error(
                options,
                "misaligned-bars",
                format!(
                    "part {part_index} has different bar numbering, lengths, repeats or endings"
                ),
            );
        }
    }
    let validation = crate::model::validate::validate(score);
    if !validation.is_valid() {
        return reduction_error(
            options,
            "invalid-source",
            format!("source validation failed: {:?}", validation.errors[0]),
        );
    }
    if !score.spanners.is_empty() || !score.object_style_overrides.is_empty() {
        return reduction_error(
            options,
            "unsupported-notation",
            "source spanners or object style overrides require address remapping",
        );
    }
    let mut diagnostics = Vec::new();
    let primary_left = &score.parts[left_indices[0]].staves[0];
    for &part_index in left_indices.iter().skip(1) {
        for (measure_index, (primary, additional)) in primary_left
            .measures
            .iter()
            .zip(&score.parts[part_index].staves[0].measures)
            .enumerate()
        {
            if reduction_measure_metadata(primary) != reduction_measure_metadata(additional) {
                diagnostics.push(AccordionReductionDiagnostic {
                    code: "unsupported-notation".to_string(),
                    message: format!("part {part_index}, measure {measure_index} has distinct measure metadata that one left staff cannot retain"),
                    source: None,
                    source_location: Some(format!("/score/part/{}/staff/1/measure/{}", part_index + 1, measure_index + 1)),
                });
            }
        }
    }
    if !score.views.is_empty() || !score.part_groups.is_empty() {
        diagnostics.push(AccordionReductionDiagnostic {
            code: "unsupported-score-view".to_string(),
            message: "source views or part groups cannot be carried into one accordion part"
                .to_string(),
            source: None,
            source_location: Some("/score/views".to_string()),
        });
    }
    let mut source_map = Vec::new();
    let mut included = std::collections::BTreeSet::new();
    let right_copy = right_staff.clone();
    for voice in 0..4 {
        for address in source_voice_addresses(score, right, 0, voice) {
            source_map.push(AccordionSourceMapping {
                target: Some(NoteAddr {
                    part: 0,
                    staff: 0,
                    ..address.clone()
                }),
                source: address,
            });
        }
    }
    included.insert((right, 0));
    let mut left_copy = score.parts[left_indices[0]].staves[0].clone();
    left_copy.clef = Clef::Bass;
    for measure in &mut left_copy.measures {
        measure.voices = [vec![], vec![], vec![], vec![]];
        measure.source_voice_numbers = [None; 4];
    }
    let mut next_voice = 0;
    for &part_index in left_indices {
        let staff = &score.parts[part_index].staves[0];
        included.insert((part_index, 0));
        for voice in 0..4 {
            if staff
                .measures
                .iter()
                .all(|measure| measure.voices[voice].is_empty())
            {
                continue;
            }
            if next_voice < 4 {
                for (measure_index, measure) in staff.measures.iter().enumerate() {
                    left_copy.measures[measure_index].voices[next_voice] =
                        measure.voices[voice].clone();
                    for (note_index, note) in measure.voices[voice].iter().enumerate() {
                        if note.is_rest {
                            continue;
                        }
                        let address = NoteAddr {
                            part: part_index,
                            staff: 0,
                            measure: measure_index,
                            voice,
                            note: note_index,
                        };
                        source_map.push(AccordionSourceMapping {
                            target: Some(NoteAddr {
                                part: 0,
                                staff: 1,
                                measure: measure_index,
                                voice: next_voice,
                                note: note_index,
                            }),
                            source: address,
                        });
                    }
                }
                next_voice += 1;
            } else {
                for address in source_voice_addresses(score, part_index, 0, voice) {
                    diagnostics.push(AccordionReductionDiagnostic {
                        code: "voice-capacity".to_string(),
                        message: "left hand has more than four source voices".to_string(),
                        source: Some(address.clone()),
                        source_location: None,
                    });
                    source_map.push(AccordionSourceMapping {
                        source: address,
                        target: None,
                    });
                }
            }
        }
    }
    for (part_index, part) in score.parts.iter().enumerate() {
        for staff_index in 0..part.staves.len() {
            if included.contains(&(part_index, staff_index)) {
                continue;
            }
            for voice in 0..4 {
                for address in source_voice_addresses(score, part_index, staff_index, voice) {
                    diagnostics.push(AccordionReductionDiagnostic {
                        code: "unselected-source".to_string(),
                        message: "source note is outside the selected hands".to_string(),
                        source: Some(address.clone()),
                        source_location: None,
                    });
                    source_map.push(AccordionSourceMapping {
                        source: address,
                        target: None,
                    });
                }
            }
        }
    }
    source_map.sort_by_key(|mapping| {
        (
            mapping.source.part,
            mapping.source.staff,
            mapping.source.measure,
            mapping.source.voice,
            mapping.source.note,
        )
    });
    if options.loss_policy == AccordionLossPolicy::RequireAll && !diagnostics.is_empty() {
        return AccordionReductionResult {
            score: None,
            resolved_options: options,
            diagnostics,
            source_map,
            transposition_semitones: 0,
            contract_version: 1,
        };
    }
    let mut output = score.clone();
    output.id = uuid::Uuid::new_v4().to_string();
    let mut accordion = Part::new("Accordion", "Acc.");
    accordion.midi_program = ACCORDION_PROGRAM;
    accordion.staves = vec![right_copy, left_copy];
    output.parts = vec![accordion];
    output.part_groups.clear();
    output.views.clear();
    let (output, shift) = if options.octave_fit {
        octave_fit(&output)
    } else {
        (output, 0)
    };
    if shift != 0 {
        diagnostics.push(AccordionReductionDiagnostic {
            code: "octave-shift".to_string(),
            message: format!("both hands transposed by {shift} semitones"),
            source: None,
            source_location: None,
        });
    }
    let output_validation = crate::model::validate::validate(&output);
    if !output_validation.is_valid() {
        return reduction_error(
            options,
            "invalid-output",
            format!(
                "reduced score validation failed: {:?}",
                output_validation.errors[0]
            ),
        );
    }
    AccordionReductionResult {
        score: Some(output),
        resolved_options: options,
        diagnostics,
        source_map,
        transposition_semitones: shift,
        contract_version: 1,
    }
}
