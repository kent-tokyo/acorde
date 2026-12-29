use super::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Beat-to-offset knots for a bar column with lyrics: every onset in any staff gets a column
/// position, each gap between consecutive onsets keeps the lyric clearance its events need, and
/// only room beyond that is shared out by duration. The same knots serve every staff, so
/// simultaneous notes stay aligned. Empty when the bar has no lyrics or clearance cannot fit.
pub(super) fn lyric_column_knots(
    score: &Score,
    measure_idx: usize,
    total_beats: f64,
    content_w: f32,
    space: f32,
) -> Vec<(f64, f32)> {
    let bars: Vec<&Measure> = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure_idx))
        .collect();
    let has_lyrics = bars
        .iter()
        .flat_map(|bar| bar.voices.iter().flatten())
        .any(|note| !note.hidden && (note.lyric.is_some() || !note.additional_lyrics.is_empty()));
    if !has_lyrics || total_beats <= 0.0 || content_w <= 0.0 {
        return Vec::new();
    }
    // Each voice's non-grace events with onsets.
    let mut events: Vec<Vec<(f64, &Note)>> = Vec::new();
    for bar in &bars {
        for voice in &bar.voices {
            let mut beat = 0.0;
            let mut list = Vec::new();
            for note in voice {
                if !note.is_grace && !note.is_cue {
                    list.push((beat, note));
                    beat += note.beats();
                }
            }
            if !list.is_empty() {
                events.push(list);
            }
        }
    }
    let mut onsets: Vec<f64> = events.iter().flatten().map(|event| event.0).collect();
    onsets.push(0.0);
    onsets.sort_by(f64::total_cmp);
    onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    onsets.retain(|&onset| onset < total_beats - 1e-9);
    let index_of = |beat: f64| onsets.iter().position(|&onset| (onset - beat).abs() < 1e-9);
    // Clearance needed from each onset to the next (and from the last onset to the bar end).
    let mut needed = vec![0.0_f32; onsets.len()];
    for list in &events {
        for (position, &(beat, note)) in list.iter().enumerate() {
            let Some(from) = index_of(beat) else { continue };
            match list.get(position + 1) {
                Some(&(next_beat, next)) => {
                    let Some(to) = index_of(next_beat) else {
                        continue;
                    };
                    if to <= from {
                        continue;
                    }
                    // Spread the pair's clearance over the onset gaps it spans.
                    let gap = event_pair_clearance_u(note, next) * space;
                    let span: f64 = onsets[to] - onsets[from];
                    for index in from..to {
                        let next_onset = onsets[index + 1];
                        let share = ((next_onset - onsets[index]) / span) as f32;
                        needed[index] = needed[index].max(gap * share);
                    }
                }
                None => {
                    let half = note
                        .lyric
                        .iter()
                        .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
                        .map(|lyric| lyric.text.chars().count() as f32 * LYRIC_CHAR_WIDTH_U / 2.0)
                        .fold(0.25_f32, f32::max);
                    for item in needed.iter_mut().skip(from) {
                        *item = item.max(half * space / (onsets.len() - from) as f32);
                    }
                }
            }
        }
    }
    let rhythmic: Vec<f32> = onsets
        .iter()
        .enumerate()
        .map(|(index, &onset)| {
            let next = onsets.get(index + 1).copied().unwrap_or(total_beats);
            content_w * ((next - onset) / total_beats) as f32
        })
        .collect();
    let wanted: Vec<f32> = rhythmic
        .iter()
        .zip(&needed)
        .map(|(r, n)| r.max(*n))
        .collect();
    let total_needed: f32 = needed.iter().sum();
    let total_wanted: f32 = wanted.iter().sum();
    if total_needed > content_w || needed.iter().zip(&rhythmic).all(|(n, r)| n <= r) {
        // Clearance cannot fit, or proportional spacing already gives every gap its room.
        return Vec::new();
    }
    let gaps: Vec<f32> = if total_wanted <= content_w {
        // Widen the tight gaps and share what is left by duration.
        let total_rhythmic: f32 = rhythmic.iter().sum();
        wanted
            .iter()
            .zip(&rhythmic)
            .map(|(want, r)| want + (content_w - total_wanted) * r / total_rhythmic)
            .collect()
    } else {
        // Keep each gap's clearance and shrink only the room beyond it.
        let keep = (content_w - total_needed) / (total_wanted - total_needed);
        needed
            .iter()
            .zip(&wanted)
            .map(|(need, want)| need + (want - need) * keep)
            .collect()
    };
    let mut x = 0.0;
    onsets
        .iter()
        .zip(&gaps)
        .map(|(&onset, gap)| {
            let knot = (onset, x);
            x += gap;
            knot
        })
        .collect()
}

/// One horizontal plan shared by every staff and voice in a measure. Geometry is
/// expressed in staff spaces here and converted to mm at the layout boundary.
pub(super) struct MeasuredColumns {
    pub(super) onsets: Vec<f64>,
    pub(super) gaps: Vec<acorde_layout::MeasuredSpacing>,
    /// The part of the lead that keeps the notes' ink and other text clear of the
    /// bar's start (forward-repeat dots included).
    pub(super) ink_lead_u: f32,
    /// The lead a first syllable needs to clear the bar line; it may give up what a
    /// signature or system header before the notes already leaves (see `lead_with_room`).
    pub(super) lyric_lead_u: f32,
}

impl MeasuredColumns {
    pub(super) fn spacing(&self) -> acorde_layout::MeasuredSpacing {
        self.spacing_with_room(0.0)
    }

    /// A syllable is set below its staff, so it may reach back under an inline key or
    /// time signature, or under the system's clef and signatures, which stand between
    /// it and the bar line. Warlock's "Sweet Content" (v100 print holdout) changes
    /// meter in many sung bars: paying each first syllable's half width after the new
    /// signature as well as the signature set thirteen systems where Verovio sets twelve.
    pub(super) fn lead_with_room(&self, room_u: f32) -> f32 {
        self.ink_lead_u.max(self.lyric_lead_u - room_u.max(0.0))
    }

    pub(super) fn spacing_with_room(&self, room_u: f32) -> acorde_layout::MeasuredSpacing {
        let lead_u = self.lead_with_room(room_u);
        acorde_layout::MeasuredSpacing {
            minimum_mm: lead_u
                + MEASURE_PAD_U
                + self.gaps.iter().map(|g| g.minimum_mm).sum::<f32>(),
            preferred_mm: lead_u
                + MEASURE_PAD_U
                + self.gaps.iter().map(|g| g.preferred_mm).sum::<f32>(),
        }
    }

    pub(super) fn knots(
        &self,
        available_u: f32,
        space: f32,
    ) -> Result<Vec<(f64, f32)>, RenderError> {
        let widths =
            acorde_layout::allocate_measured_widths(&self.gaps, available_u).map_err(|error| {
                RenderError::InvalidOptions {
                    reason: error.to_string(),
                }
            })?;
        let mut x = 0.0;
        Ok(self
            .onsets
            .iter()
            .zip(widths)
            .map(|(&beat, width)| {
                let point = (beat, x * space);
                x += width;
                point
            })
            .collect())
    }
}

/// Column plans by bar number and length.
type ColumnPlans = HashMap<(usize, u64), Rc<MeasuredColumns>>;

thread_local! {
    static COLUMN_PLANS: RefCell<Option<ColumnPlans>> = const { RefCell::new(None) };
}

/// While alive, each bar's columns are planned once: every staff of a system, and the
/// system's widths, ask for the same plan. Holds for one score, its accidentals and one
/// set of measured-print settings, that is, one drawing.
pub(super) struct ColumnPlansScope(Option<ColumnPlans>);

impl ColumnPlansScope {
    pub(super) fn new() -> Self {
        Self(COLUMN_PLANS.with(|plans| plans.replace(Some(HashMap::new()))))
    }
}

impl Drop for ColumnPlansScope {
    fn drop(&mut self) {
        COLUMN_PLANS.with(|plans| plans.replace(self.0.take()));
    }
}

pub(super) fn measured_columns(
    score: &Score,
    measure_idx: usize,
    total_beats: f64,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> Rc<MeasuredColumns> {
    let key = (measure_idx, total_beats.to_bits());
    let kept =
        COLUMN_PLANS.with(|plans| plans.borrow().as_ref().and_then(|p| p.get(&key).cloned()));
    if let Some(plan) = kept {
        return plan;
    }
    let plan = Rc::new(plan_columns(
        score,
        measure_idx,
        total_beats,
        mandatory,
        courtesy,
    ));
    COLUMN_PLANS.with(|plans| {
        if let Some(plans) = plans.borrow_mut().as_mut() {
            plans.insert(key, Rc::clone(&plan));
        }
    });
    plan
}

fn plan_columns(
    score: &Score,
    measure_idx: usize,
    total_beats: f64,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> MeasuredColumns {
    let bars = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .filter_map(|s| s.measures.get(measure_idx))
        .collect::<Vec<_>>();
    let mut events = Vec::new();
    let mut lanes = Vec::new();
    let mut text_lead = 0.0_f32;
    let mut lyric_lead = 0.0_f32;
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let Some(bar) = staff.measures.get(measure_idx) else {
                continue;
            };
            let voice_slots: Vec<usize> = bar
                .voices
                .iter()
                .enumerate()
                .filter_map(|(index, voice)| (!voice.is_empty()).then_some(index))
                .collect();
            // Below a staff whose barline does not continue to the next staff, a syllable
            // may cross the bar line: it only has to clear the neighbouring bar's syllables.
            let below = if staff_index + 1 < part.staves.len() {
                Some((part_index, staff_index + 1))
            } else {
                (part_index + 1 < score.parts.len()).then_some((part_index + 1, 0))
            };
            let lyrics_cross_barline = below.is_none_or(|next| {
                !barline_staves_connected(score, (part_index, staff_index), next)
            });
            for (voice_index, voice) in bar.voices.iter().enumerate() {
                let mut lane = Vec::new();
                let mut beat = 0.0;
                let mut grace_width = 0.0;
                let mut last_event = None;
                for (note_index, note) in voice.iter().enumerate() {
                    if note.is_grace {
                        grace_width += CONSECUTIVE_GRACE_CLEARANCE_U + grace_accidental_u(note);
                        continue;
                    }
                    if !note.hidden {
                        let accidental = note
                            .pitches
                            .iter()
                            .enumerate()
                            .filter_map(|(pitch_index, _)| {
                                let key = (
                                    part_index,
                                    staff_index,
                                    measure_idx,
                                    voice_index,
                                    note_index,
                                    pitch_index,
                                );
                                mandatory.get(&key).or_else(|| courtesy.get(&key))
                            })
                            .map(|&alter| glyphs::accidental_width_u(alter) + 0.4)
                            .sum::<f32>();
                        let notation =
                            note_notation_footprint_u(note) - accidental_footprint_u(note);
                        // Accidentals occupy the left side of the anchor. Adding
                        // half their width to the right as well double-counted
                        // that space between successive rhythmic columns.
                        // Rendering may separate concurrent voices around the shared
                        // rhythmic anchor, or apply an authored note offset. Include
                        // that displacement when reserving both bar-edge and
                        // inter-column ink. Use the renderer's first, shared
                        // alignment: voices whose noteheads neither collide nor
                        // carry text share one column, as in conventional engraving.
                        let voice_offset = if voice_slots.len() > 1 {
                            let rank = voice_slots
                                .iter()
                                .position(|&i| i == voice_index)
                                .unwrap_or(0);
                            (rank as f32 - voice_slots.len().saturating_sub(1) as f32 / 2.0)
                                * voice_separation_u(bar, &voice_slots, beat, true)
                        } else {
                            0.0
                        };
                        let authored_offset = note_placement_offsets_u(note).0;
                        let offset = voice_offset + authored_offset;
                        let left = (notation / 2.0 + accidental + grace_width - offset).max(0.0);
                        let right = (notation / 2.0 + offset).max(0.0);
                        let physical_staff = note
                            .cross_staff
                            .as_ref()
                            .map_or(staff_index, |c| c.target_staff);
                        last_event = Some(events.len());
                        // An unbeamed up-stem flag reaches past the notehead to the right.
                        // A rest in the next column on the staff sits at the flag's height:
                        // Siboney's bongo sixteenths (v105 print holdout) touched the
                        // sixteenth rests after them.
                        let flag_right = if !note.is_rest
                            && note.stem_up != Some(false)
                            && note.beam == acorde_core::BeamState::None
                            && matches!(
                                note.duration,
                                Duration::Eighth
                                    | Duration::Sixteenth
                                    | Duration::ThirtySecond
                                    | Duration::SixtyFourth
                                    | Duration::HundredTwentyEighth
                            ) {
                            right + FLAG_REACH_U
                        } else {
                            right
                        };
                        events.push((
                            beat,
                            left,
                            right,
                            part_index,
                            physical_staff,
                            flag_right,
                            note.is_rest,
                        ));
                        // The renderer can switch between shared and separated
                        // voice alignment. Reserve both possible endpoints so
                        // adjacent syllables cannot be pushed onto different lines.
                        let minimum_offset = authored_offset + voice_offset.min(0.0);
                        let maximum_offset = authored_offset + voice_offset.max(0.0);
                        lane.push((beat, note, minimum_offset, maximum_offset, offset));
                        if beat < 1e-9 {
                            let lyric =
                                note_below_lyric_text_u(note).filter(|_| lyrics_cross_barline);
                            let text_width = note_annotation_width_inner_u(note, lyric.is_none());
                            if text_width > 0.0 {
                                text_lead = text_lead.max(text_width / 2.0 - minimum_offset);
                            }
                            if let Some((width, _)) = lyric {
                                // Half a hyphen gap from the bar line; the lead adds 1.0.
                                lyric_lead = lyric_lead.max(
                                    width / 2.0 + LYRIC_HYPHEN_GAP_U / 2.0 - 1.0 - minimum_offset,
                                );
                            }
                        }
                    }
                    grace_width = 0.0;
                    beat += note.beats();
                }
                // Grace notes that end the measure (a turn or nachschlag after the last
                // note) stand before the bar line, after that note: reserve their width
                // on its right side rather than leaving them on top of it.
                if grace_width > 0.0
                    && let Some(index) = last_event
                {
                    let event = &mut events[index];
                    event.2 += grace_width + GRACE_NOTEHEAD_CLEARANCE_U;
                    event.5 = event.5.max(event.2);
                }
                lanes.push((lane, lyrics_cross_barline, part_index, staff_index));
            }
        }
    }
    let mut onsets = events.iter().map(|e| e.0).collect::<Vec<_>>();
    onsets.push(0.0);
    onsets.sort_by(f64::total_cmp);
    onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    onsets.retain(|beat| *beat < total_beats - 1e-9);
    let mut lefts = vec![0.7_f32; onsets.len()];
    /// Left ink, right ink, right ink with an unbeamed flag, and whether a rest is set there.
    type StaffInkColumns = Vec<Option<(f32, f32, f32, bool)>>;
    let mut staff_columns: std::collections::BTreeMap<(usize, usize), StaffInkColumns> =
        std::collections::BTreeMap::new();
    for (beat, left, right, part, staff, flag_right, rest) in events {
        if let Some(i) = onsets.iter().position(|onset| (*onset - beat).abs() < 1e-9) {
            lefts[i] = lefts[i].max(left);
            let column = &mut staff_columns
                .entry((part, staff))
                .or_insert_with(|| vec![None; onsets.len()])[i];
            *column = Some(
                column.map_or((left, right, flag_right, rest), |(l, r, f, x)| {
                    (l.max(left), r.max(right), f.max(flag_right), x || rest)
                }),
            );
        }
    }
    let mut clef_extra = vec![0.0; onsets.len()];
    for change in bars.iter().flat_map(|bar| &bar.mid_clefs) {
        if let Some(beat) = change.offset.beats()
            && let Some(i) = onsets.iter().position(|onset| *onset >= beat - 1e-9)
        {
            clef_extra[i] = MID_CLEF_GAP_U;
        }
    }
    let repeat_lead = if bars
        .iter()
        .any(|bar| matches!(bar.barline_left, Barline::RepeatStart | Barline::RepeatBoth))
    {
        0.8
    } else {
        0.0
    };
    let ink_lead_u = (lefts.first().copied().unwrap_or(0.7)
        + clef_extra.first().copied().unwrap_or(0.0))
    .max(text_lead)
        + 1.0
        + repeat_lead;
    let lyric_lead_u = lyric_lead + 1.0 + repeat_lead;
    let lead_u = ink_lead_u.max(lyric_lead_u);
    // Interleaved onsets on different staves need rhythmic order, not another full
    // notehead-width gap. Reserve actual neighboring ink on each physical staff
    // across the shared time columns (including cross-staff notes).
    let ink_minimums = |floor: f32, clearance: f32| {
        let mut minimums = vec![floor; onsets.len()];
        for columns in staff_columns.values() {
            let occupied: Vec<_> = columns
                .iter()
                .enumerate()
                .filter_map(|(i, bounds)| bounds.map(|b| (i, b)))
                .collect();
            for (position, &(from, (_, right, flag_right, _))) in occupied.iter().enumerate() {
                // Neighbouring ink on one staff keeps a third of a space of white
                // between it, a common minimum for the shortest notes.
                let (end, needed) = occupied.get(position + 1).map_or(
                    (total_beats, right + 0.15 + clearance),
                    |&(to, (left, _, _, rest))| {
                        let right = if rest { flag_right } else { right };
                        (onsets[to], right + left + clef_extra[to] + clearance)
                    },
                );
                let span = end - onsets[from];
                if span <= 0.0 {
                    continue;
                }
                for i in from..onsets.len() {
                    if onsets[i] >= end - 1e-9 {
                        break;
                    }
                    let next = onsets.get(i + 1).copied().unwrap_or(total_beats).min(end);
                    minimums[i] = minimums[i].max(needed * ((next - onsets[i]) / span) as f32);
                }
            }
        }
        minimums
    };
    let mut minimums = ink_minimums(0.35, 0.35);
    let mut lane_minimums = vec![0.0_f32; onsets.len()];
    // Text in one lyric/annotation lane constrains the distance to the next event
    // in that voice, not the intervening piano notes on another staff.
    for (lane, lyrics_cross_barline, _, _) in &lanes {
        let lyrics_cross_barline = *lyrics_cross_barline;
        for (position, &(beat, note, _, maximum_offset, _)) in lane.iter().enumerate() {
            let Some(from) = onsets.iter().position(|onset| (*onset - beat).abs() < 1e-9) else {
                continue;
            };
            let (end, needed) = match lane.get(position + 1) {
                Some(&(next_beat, next, next_minimum_offset, _, _)) => (
                    next_beat,
                    [true, false]
                        .into_iter()
                        .map(|above| {
                            let needed = measured_lane_gap_u(note, next, above);
                            if needed == 0.0 {
                                0.0
                            } else {
                                needed + maximum_offset - next_minimum_offset
                            }
                        })
                        .fold(0.0_f32, f32::max),
                ),
                None => {
                    let lyric = note_below_lyric_text_u(note).filter(|_| lyrics_cross_barline);
                    let width = note_annotation_width_inner_u(note, lyric.is_none());
                    let mut needed =
                        width / 2.0 + 0.5 + if width > 0.0 { maximum_offset } else { 0.0 };
                    if let Some((width, hyphen)) = lyric {
                        // Half the hyphen or word gap before the bar line, beyond the
                        // measure padding that the column plan adds after the last event.
                        let gap = if hyphen {
                            LYRIC_HYPHEN_GAP_U
                        } else {
                            LYRIC_WORD_GAP_U
                        };
                        needed =
                            needed.max(width / 2.0 + gap / 2.0 - MEASURE_PAD_U + maximum_offset);
                    }
                    (total_beats, needed)
                }
            };
            if end <= beat {
                continue;
            }
            for i in from..onsets.len() {
                if onsets[i] >= end - 1e-9 {
                    break;
                }
                let next = onsets.get(i + 1).copied().unwrap_or(total_beats).min(end);
                lane_minimums[i] =
                    lane_minimums[i].max(needed * ((next - onsets[i]) / (end - beat)) as f32);
            }
        }
    }
    let mut verse_lines: std::collections::BTreeMap<(usize, usize), (Vec<_>, bool)> =
        std::collections::BTreeMap::new();
    for (lane, lyrics_cross_barline, part, staff) in &lanes {
        let line = verse_lines
            .entry((*part, *staff))
            .or_insert_with(|| (Vec::new(), *lyrics_cross_barline));
        line.1 &= *lyrics_cross_barline;
        line.0.extend(
            lane.iter()
                .copied()
                .filter(|&(_, note, _, _, _)| !below_lyrics(note).is_empty()),
        );
    }
    for (lane, lyrics_cross_barline) in verse_lines.values_mut() {
        lane.sort_by(|a, b| a.0.total_cmp(&b.0));
        let lyrics_cross_barline = *lyrics_cross_barline;
        // Each verse below the staff sets its own line, so a syllable only meets the
        // next syllable of its verse, wherever that falls: melisma notes between
        // them share the distance. Pairing the widest syllables of different verses
        // note by note, and holding a syllable's room before the next note even when
        // a melisma follows, spread "Rule, Britannia!" (v69 print holdout, six
        // verses under one melody) over a seventh system and a fourth page. A note
        // with a syllable never shares its column with another voice's note (text
        // rules out shared alignment), so its voice offset is the one it is drawn
        // at, not a range. The verse line is shared by every voice of the staff:
        // a cue note's "un" in verse 3 of Greger's "Min Schatz is en Jäger" (v70)
        // met the next verse-3 syllable of the other voice and was set below the
        // last verse.
        for (position, &(beat, note, _, _, offset)) in lane.iter().enumerate() {
            let Some(from) = onsets.iter().position(|onset| (*onset - beat).abs() < 1e-9) else {
                continue;
            };
            for (verse, lyric) in below_lyrics(note) {
                let width = lyric_width_u(&lyric.text) - LYRIC_WIDTH_PADDING_U;
                let gap = if matches!(lyric.syllabic.as_str(), "begin" | "middle") {
                    LYRIC_HYPHEN_GAP_U
                } else {
                    LYRIC_WORD_GAP_U
                };
                let next = lane.iter().skip(position + 1).find_map(
                    |&(next_beat, next, _, _, next_offset)| {
                        if next_beat <= beat + 1e-9 {
                            return None;
                        }
                        below_lyrics(next)
                            .into_iter()
                            .find(|(v, _)| *v == verse)
                            .map(|(_, l)| (next_beat, l, next_offset))
                    },
                );
                let (end, needed) = match next {
                    Some((next_beat, next_lyric, next_offset)) => (
                        next_beat,
                        (width + lyric_width_u(&next_lyric.text) - LYRIC_WIDTH_PADDING_U) / 2.0
                            + gap
                            + offset
                            - next_offset,
                    ),
                    None if lyrics_cross_barline => (
                        total_beats,
                        width / 2.0 + gap / 2.0 - MEASURE_PAD_U + offset,
                    ),
                    None => (
                        total_beats,
                        (width + LYRIC_WIDTH_PADDING_U) / 2.0 + 0.5 + offset,
                    ),
                };
                if end <= beat {
                    continue;
                }
                for i in from..onsets.len() {
                    if onsets[i] >= end - 1e-9 {
                        break;
                    }
                    let next = onsets.get(i + 1).copied().unwrap_or(total_beats).min(end);
                    lane_minimums[i] =
                        lane_minimums[i].max(needed * ((next - onsets[i]) / (end - beat)) as f32);
                }
            }
        }
    }
    let combine = |ink: Vec<f32>| -> Vec<f32> {
        ink.into_iter()
            .zip(&lane_minimums)
            .map(|(ink, lane)| ink.max(*lane))
            .collect()
    };
    minimums = combine(minimums);
    if let Some(limit) = measured_measure_limit_u() {
        let fixed = lead_u + MEASURE_PAD_U;
        if fixed + minimums.iter().sum::<f32>() > limit {
            // A measure wider than any system (a long run of the shortest notes) is
            // set alone on its system. It first gives up the white between
            // neighbouring ink, then, as a last resort, is compressed to fit.
            minimums = combine(ink_minimums(0.1, 0.0));
            let total = minimums.iter().sum::<f32>();
            if fixed + total > limit && total > 0.0 {
                let scale = ((limit - fixed) / total).clamp(0.0, 1.0);
                for minimum in &mut minimums {
                    *minimum *= scale;
                }
            }
        }
    }
    if bars
        .iter()
        .any(|bar| matches!(bar.barline_right, Barline::RepeatEnd | Barline::RepeatBoth))
        && let Some(last) = minimums.last_mut()
    {
        // Reserve the repeat dots and their clearance before the right boundary.
        *last += 0.8;
    }
    let gaps = onsets
        .iter()
        .enumerate()
        .map(|(i, &beat)| {
            let next = onsets.get(i + 1).copied().unwrap_or(total_beats);
            let minimum = minimums[i];
            acorde_layout::MeasuredSpacing {
                minimum_mm: minimum * MEASURED_LINE_FACTOR.with(std::cell::Cell::get),
                preferred_mm: minimum + 1.5 * ((next - beat).max(0.0) as f32).sqrt(),
            }
        })
        .collect();
    MeasuredColumns {
        onsets,
        gaps,
        ink_lead_u,
        lyric_lead_u,
    }
}

/// The clef a staff changes to at the start of the bar after `measure`, when it
/// differs from the clef in force at the end of `measure`: a system ending at
/// `measure` shows it as a courtesy clef.
pub(super) fn courtesy_clef_after(staff: &acorde_core::Staff, measure: usize) -> Option<&Clef> {
    let change = staff.measures.get(measure + 1)?.clef.as_ref()?;
    if staff_facts::tablature_at(staff, measure + 1).is_some()
        || geometry::clef_bottom_line(change).is_err()
    {
        return None;
    }
    let mut current = &staff.clef;
    for bar in staff.measures.iter().take(measure + 1) {
        if let Some(clef) = &bar.clef {
            current = clef;
        }
        if let Some(mid) = bar.mid_clefs.last() {
            current = &mid.clef;
        }
    }
    (change != current).then_some(change)
}

/// Width (staff spaces) a courtesy clef takes before the last barline of a system
/// ending at `measure`, or zero when no staff changes clef after it.
pub(super) fn courtesy_clef_reserve_u(score: &Score, measure: usize) -> f32 {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| courtesy_clef_after(staff, measure))
        .filter_map(|clef| write_clef(&mut String::new(), clef, 0.0, 0.0, 1.0).ok())
        .map(|width| 0.3 + width * 0.75 + 0.3)
        .fold(0.0, f32::max)
}

/// The key change at the start of the bar after `measure`, as (old, new) fifths: a
/// system ending at `measure` repeats it after its last barline.
pub(super) fn courtesy_key_after(
    score: &Score,
    part: usize,
    staff: usize,
    measure: usize,
) -> Option<(i8, i8)> {
    let staff_ref = &score.parts[part].staves[staff];
    let change = staff_ref.measures.get(measure + 1)?.key_sig.as_ref()?;
    if staff_facts::tablature_at(staff_ref, measure + 1).is_some() {
        return None;
    }
    let old = effective_state(score, part, staff, measure)
        .ok()?
        .key_fifths;
    (old != change.fifths).then_some((old, change.fifths))
}

/// Width (staff spaces) a courtesy key signature takes after the last barline of a
/// system ending at `measure`, or zero when no staff changes key after it.
pub(super) fn courtesy_key_reserve_u(score: &Score, measure: usize) -> f32 {
    collect_staff_refs(score)
        .into_iter()
        .filter_map(|(part, staff)| courtesy_key_after(score, part, staff, measure))
        .map(|(old, new)| {
            cancellation_count(old, new) as f32 * key_signature_step_u(0)
                + new.unsigned_abs().min(7) as f32 * key_signature_step_u(new.signum())
                + 0.6
        })
        .fold(0.0, f32::max)
}

/// Measured spacing (u) of bar `measure` whose notes follow `room_u` of inline
/// signatures or a system header, under which its first syllable may reach back.
pub(crate) fn measured_measure_spacing_with_room_u(
    score: &Score,
    measure: usize,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    room_u: f32,
) -> acorde_layout::MeasuredSpacing {
    let staff_refs = collect_staff_refs(score);
    let beats = staff_refs
        .iter()
        .map(|s| measure_total_beats(score, s, measure))
        .fold(0.0_f64, f64::max);
    let mut spacing =
        measured_columns(score, measure, beats, mandatory, courtesy).spacing_with_room(room_u);
    let clef = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .filter_map(|s| s.measures.get(measure))
        .any(|m| m.clef.is_some());
    if clef && measure > 0 {
        // The bar before reserves room for this clef as a courtesy clef, which is
        // only drawn when a system ends there; otherwise this bar's clef uses it.
        // Paying both pushed Holmès's "Sérénade d'hiver", whose bass staff changes
        // clef in every bar, to two bars a system where Verovio sets three (v90).
        let extra = if courtesy_clef_reserve_u(score, measure - 1) > 0.0 {
            0.0
        } else {
            3.0
        };
        spacing.minimum_mm += extra;
        spacing.preferred_mm += extra;
    }
    // Room for a courtesy clef or key signature, should a system end here before a
    // clef or key change.
    let reserve = courtesy_clef_reserve_u(score, measure) + courtesy_key_reserve_u(score, measure);
    spacing.minimum_mm += reserve;
    spacing.preferred_mm += reserve;
    // The opening tempo, and any other heading written above the first bar's top
    // staff (a chorale's number and title, as in the v51 Bach chorales), belongs
    // above the system and may span several bars, as in published scores. Other directions
    // still reserve their real width in their own bar.
    // A word direction more than twice as wide as its bar's notes (Liszt's "(La
    // Biondina in Gondoletta) CANZONE del Cavaliere PERUCHINI" over a bar of rests,
    // v53), or in a sung bar wider than them ("Chorus to be sung after each verse"
    // over the first bar of Arne's chorus, v69), runs on over the next four bars,
    // whose own words stack clear of it, so the bar reserves only what those bars'
    // widths cannot hold. Instrumental bars keep the wider threshold: running on
    // there reshuffled the systems of Liszt's piano pieces into more pages.
    const RUN_ON_BARS: usize = 4;
    // Short labels (dynamics words, analysis symbols) keep their own bar.
    const RUN_ON_MIN_TEXT_U: f32 = 20.0;
    let natural_u = spacing.minimum_mm;
    let mut following_u: Option<f32> = None;
    let mut following_width_u = || {
        *following_u.get_or_insert_with(|| {
            let mut total = 0.0_f32;
            for next in measure + 1..=measure + RUN_ON_BARS {
                let open = staff_refs.iter().all(|&(p, s)| {
                    score.parts[p].staves[s]
                        .measures
                        .get(next)
                        .is_some_and(|bar| bar.multi_rest_count.is_none())
                });
                if !open {
                    break;
                }
                let beats = staff_refs
                    .iter()
                    .map(|s| measure_total_beats(score, s, next))
                    .fold(0.0_f64, f64::max);
                total += measured_columns(score, next, beats, mandatory, courtesy)
                    .spacing()
                    .minimum_mm;
            }
            total
        })
    };
    let sung = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .filter_map(|staff| staff.measures.get(measure))
        .flat_map(|bar| bar.voices.iter().flatten())
        .any(|note| note.lyric.is_some() || !note.additional_lyrics.is_empty());
    let mut direction = 0.0_f32;
    for (index, staff) in score.parts.iter().flat_map(|p| &p.staves).enumerate() {
        let Some(bar) = staff.measures.get(measure) else {
            continue;
        };
        for text in measure_text_entries(bar) {
            if measure == 0
                && ((text.style == TextStyle::Generic
                    && bar.tempo_text.as_deref() == Some(text.text.as_str()))
                    || (index == 0
                        && matches!(text.style, TextStyle::Generic | TextStyle::Expression)
                        && text.placement.as_deref() == Some("above")))
                && text.placement.as_deref() != Some("below")
            {
                continue;
            }
            let mut width = measure_text_width_u(&text.text) * 3.0 + 2.0 * MEASURE_PAD_U;
            if matches!(text.style, TextStyle::Generic | TextStyle::Expression)
                && width > (if sung { 1.0 } else { 2.0 } * natural_u).max(RUN_ON_MIN_TEXT_U)
            {
                width = (width - following_width_u()).max(natural_u);
            }
            direction = direction.max(width);
        }
    }
    spacing.minimum_mm = spacing.minimum_mm.max(direction);
    spacing.preferred_mm = spacing.preferred_mm.max(direction);
    spacing
}

#[cfg(feature = "font-metrics")]
pub(crate) fn measured_print_widths(
    score: &Score,
    layout: &LayoutResult,
    space_mm: f32,
) -> Result<(Vec<acorde_layout::MeasuredSpacing>, Vec<f32>), RenderError> {
    let staff_refs = collect_staff_refs(score);
    validate_inputs(score, layout, &staff_refs)?;
    // Signature states are read bar by bar below.
    let _staff_facts = super::staff_facts::StaffFactsScope::new(score);
    let mandatory = layout
        .accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let courtesy = layout
        .courtesy_accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let margins = measured_row_start_margins_u(score, &staff_refs, &mandatory, &courtesy);
    let count = staff_refs
        .first()
        .map_or(0, |&(p, s)| score.parts[p].staves[s].measures.len());
    let mut widths = Vec::with_capacity(count);
    let mut headers = Vec::with_capacity(count);
    for measure in 0..count {
        let mut header = 0.0_f32;
        let mut inline = 0.0_f32;
        for &(p, s) in &staff_refs {
            let state = effective_state(score, p, s, measure)?;
            let previous = effective_state(score, p, s, measure.saturating_sub(1))?;
            let draw_time = measure == 0
                || staff_refs
                    .iter()
                    .any(|&(pi, si)| meter_changes_at(score, pi, si, measure));
            let cancellation = cancellation_count(previous.key_fifths, state.key_fifths) as f32
                * key_signature_step_u(0);
            header = header.max(
                header_width_u(
                    &state.clef,
                    state.key_fifths,
                    draw_time.then_some(&state.time_sig),
                    state.time_symbol,
                ) + cancellation,
            );
            let bar = &score.parts[p].staves[s].measures[measure];
            // The bar before already reserves this room as a courtesy signature.
            let reserved = measure > 0 && courtesy_key_reserve_u(score, measure - 1) > 0.0;
            let key_width =
                if !reserved && bar.key_sig.is_some() && previous.key_fifths != state.key_fifths {
                    cancellation
                        + state.key_fifths.unsigned_abs().min(7) as f32
                            * key_signature_step_u(state.key_fifths.signum())
                        + 0.4
                } else {
                    0.0
                };
            let meter_width = if measure > 0 && draw_time {
                time_signature_width_u(&state.time_sig, state.time_symbol) + 0.4
            } else {
                0.0
            };
            inline = inline.max(key_width + meter_width);
        }
        header += header_repeat_gap_u(
            staff_refs
                .iter()
                .filter_map(|&(p, s)| score.parts[p].staves[s].measures.get(measure)),
        );
        let spacing =
            measured_measure_spacing_with_room_u(score, measure, &mandatory, &courtesy, inline);
        widths.push(acorde_layout::MeasuredSpacing {
            minimum_mm: (spacing.minimum_mm + inline) * space_mm,
            preferred_mm: (spacing.preferred_mm + inline) * space_mm,
        });
        // Opening a system, the bar's first syllable may reach back under the header
        // instead (the renderer gives it that room): the header pays for the saving.
        let opening =
            measured_measure_spacing_with_room_u(score, measure, &mandatory, &courtesy, header);
        let saving = (spacing.minimum_mm - opening.minimum_mm).max(0.0);
        // The shared side margins (brace, overhang) lie in the page margin, as in
        // conventional engraving; only a row-specific indent narrows the system.
        headers.push(((margins.row_start_extra_u(measure) + header - saving) * space_mm).max(0.0));
    }
    Ok((widths, headers))
}

/// Shared left and right system margins (u) that measured print places in the page
/// margin: the staff lines then span exactly the configured content width.
pub(crate) fn measured_side_margins_u(
    score: &Score,
    layout: &LayoutResult,
) -> Result<(f32, f32), RenderError> {
    let staff_refs = collect_staff_refs(score);
    validate_inputs(score, layout, &staff_refs)?;
    let mandatory = layout
        .accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let courtesy = layout
        .courtesy_accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let margins = measured_row_start_margins_u(score, &staff_refs, &mandatory, &courtesy);
    Ok((margins.left_u, margins.right_u))
}

/// Room left in a bar for a small mid-bar clef (u).
pub(super) const MID_CLEF_GAP_U: f32 = 2.4;
/// Room a rolled chord's wavy line takes left of the chord's accidentals: its offset
/// from the notehead and its half wave.
pub(super) const ARPEGGIO_CLEARANCE_U: f32 = 0.45 + 0.18;
/// Size of a mid-bar clef relative to the system clef.
pub(super) const MID_CLEF_SCALE: f32 = 0.75;

/// Offsets (beats) of the mid-bar clef changes on any standard staff in bar `measure_idx`.
pub(super) fn measure_clef_gap_offsets(
    score: &Score,
    measure_idx: usize,
    total_beats: f64,
) -> Vec<f64> {
    let mut offsets: Vec<f64> = score
        .parts
        .iter()
        .flat_map(|part| part.staves.iter())
        .filter(|staff| staff_facts::tablature_at(staff, measure_idx).is_none())
        .filter_map(|staff| staff.measures.get(measure_idx))
        .flat_map(|measure| measure.mid_clefs.iter())
        .filter_map(|change| change.offset.beats())
        .filter(|&offset| offset > 0.0 && offset < total_beats)
        .collect();
    offsets.sort_by(f64::total_cmp);
    offsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    offsets
}

pub(super) fn initial_measure_voice_positions(context: &VoicePositionContext<'_>) -> Vec<f32> {
    let VoicePositionContext {
        measure,
        notes,
        voice_slots,
        voice_idx,
        total_beats,
        content_x0,
        content_w,
        space,
        clef_gaps,
        allow_shared_alignment,
    } = context;
    let mut xs = Vec::with_capacity(notes.len());
    let mut beat_pos = 0.0f64;
    for (note_index, note) in notes.iter().enumerate() {
        let voice_offset = if voice_slots.len() > 1 {
            // A cue note sounding with another voice's chord at this onset (a cue member of
            // that chord) stands in the chord's column rather than beside it.
            let chord_voice = if note.is_cue && !note.is_rest {
                voice_slots.iter().copied().find(|&other| {
                    other != *voice_idx
                        && sounding_note_at(measure, other, beat_pos)
                            .is_some_and(|head| noncolliding_voice_noteheads(note, head))
                })
            } else {
                None
            };
            let voice_rank = voice_slots
                .iter()
                .position(|&index| index == chord_voice.unwrap_or(*voice_idx))
                .unwrap_or(0);
            let separation =
                voice_separation_u(measure, voice_slots, beat_pos, *allow_shared_alignment);
            (voice_rank as f32 - (voice_slots.len().saturating_sub(1) as f32 / 2.0))
                * separation
                * *space
        } else {
            0.0
        };
        let grace_offset = if note.is_grace {
            grace_note_offset(notes, note_index) * *space
        } else {
            0.0
        };
        xs.push(
            clef_gaps.x(*content_x0, *content_w, *total_beats, beat_pos)
                + voice_offset
                + grace_offset,
        );
        beat_pos += note.beats();
    }
    xs
}
