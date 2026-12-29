//! Header and information field lines.
use super::*;

pub(super) struct AbcHeaderContext<'a> {
    pub(super) score: &'a mut Score,
    pub(super) unit_den: &'a mut u32,
    pub(super) time: &'a mut TimeSignature,
    pub(super) current_measure_number: &'a mut u32,
    pub(super) current_part_index: &'a mut usize,
    pub(super) in_header: &'a mut bool,
    pub(super) lyric_lines: &'a mut Vec<AbcLyricLine>,
    pub(super) pending_tie_end: &'a mut bool,
    pub(super) pending_slur_start: &'a mut bool,
    pub(super) grace_group_active: &'a mut bool,
    pub(super) voice_ids: &'a mut Vec<String>,
    pub(super) voice_stems: &'a mut Vec<Option<bool>>,
}

pub(super) fn parse_abc_header_line(
    line: &str,
    context: AbcHeaderContext<'_>,
) -> Result<bool, Error> {
    // A field is a letter and a colon; `|:` opening a line is a repeat, not a field.
    if line.len() < 2
        || line.as_bytes().get(1) != Some(&b':')
        || !line.as_bytes()[0].is_ascii_alphabetic()
    {
        return Ok(false);
    }
    let AbcHeaderContext {
        score,
        unit_den,
        time,
        current_measure_number,
        current_part_index,
        in_header,
        lyric_lines,
        pending_tie_end,
        pending_slur_start,
        grace_group_active,
        voice_ids,
        voice_stems,
    } = context;
    let field = &line[0..1];
    let value = line[2..].trim();
    if field == "w" {
        lyric_lines.push(AbcLyricLine {
            part: *current_part_index,
            first_note: 0,
            verse: 1,
            text: value.to_string(),
        });
        return Ok(true);
    }
    match field {
        "X" => {
            *in_header = true;
            *current_measure_number = 0;
            *pending_tie_end = false;
            *pending_slur_start = false;
            *grace_group_active = false;
            *current_part_index = 0;
            if let Some(staff) = score
                .parts
                .first_mut()
                .and_then(|part| part.staves.first_mut())
            {
                staff.measures.clear();
            }
        }
        "T" => {
            if score.metadata.title.is_empty() || score.metadata.title == "Untitled Score" {
                score.metadata.title = value.to_string();
            }
        }
        "C" => score.metadata.composer = value.to_string(),
        "M" => {
            let (numerator, denominator) = parse_meter(value)?;
            *time = TimeSignature {
                numerator,
                denominator,
            };
            if *in_header {
                score.settings.time_signature = time.clone();
            } else {
                apply_abc_body_change(score, *current_part_index, Some(time.clone()), None);
            }
        }
        "L" => {
            if let Some(denominator) = value.split('/').nth(1) {
                *unit_den = parse_unit_denominator(denominator, 8)?;
            }
        }
        "Q" => {
            if let Some(bpm) = parse_abc_tempo(value) {
                if *in_header {
                    score.settings.tempo_bpm = bpm;
                } else if let Some(measure) = score
                    .parts
                    .get_mut(*current_part_index)
                    .and_then(|part| part.staves.first_mut())
                    .and_then(|staff| staff.measures.last_mut())
                {
                    measure.tempo = Some(bpm);
                }
            }
        }
        "K" => {
            let (key_text, clef) = split_abc_clef(value)?;
            let (fifths, mode) = parse_key(&key_text);
            let key = KeySignature { fifths, mode };
            if *in_header {
                score.settings.key_signature = key;
            } else {
                apply_abc_body_change(score, *current_part_index, None, Some(key));
            }
            if let Some(clef) = clef
                && let Some(staff) = score
                    .parts
                    .get_mut(*current_part_index)
                    .and_then(|part| part.staves.first_mut())
            {
                if !*in_header && let Some(measure) = staff.measures.last_mut() {
                    measure.clef = Some(clef);
                } else {
                    staff.clef = clef;
                }
            }
            *in_header = false;
        }
        "V" => {
            // Voices are named by any id (`V:1`, `V:T1`, `V:Tenor`); each becomes a part.
            let id = value
                .split_whitespace()
                .next()
                .filter(|id| !id.is_empty())
                .ok_or_else(|| Error::Abc(format!("invalid ABC voice: {value}")))?;
            // Music written before the first `V:` is the first voice.
            if voice_ids.is_empty()
                && score
                    .parts
                    .first()
                    .and_then(|part| part.staves.first())
                    .is_some_and(|staff| !staff.measures.is_empty())
            {
                voice_ids.push(String::new());
            }
            let index = match voice_ids.iter().position(|known| known == id) {
                Some(index) => index,
                None if voice_ids.len() < 32 => {
                    voice_ids.push(id.to_string());
                    voice_ids.len() - 1
                }
                None => return Err(Error::Abc(format!("too many ABC voices: {value}"))),
            };
            *current_part_index = index;
            *current_measure_number = 0;
            *pending_tie_end = false;
            *pending_slur_start = false;
            *grace_group_active = false;
            while score.parts.len() <= *current_part_index {
                let number = score.parts.len() + 1;
                let mut part = Part::new(&format!("Part {number}"), &format!("P{number}"));
                part.staves.push(Staff::new(Clef::Treble));
                score.parts.push(part);
            }
            let (_, clef) = split_abc_clef(value)?;
            if let Some(part) = score.parts.get_mut(*current_part_index) {
                if let Some(clef) = clef
                    && let Some(staff) = part.staves.first_mut()
                {
                    staff.clef = clef;
                }
                if let Some(name) = abc_voice_property(value, &["name", "nm"]) {
                    part.name = name;
                }
                if let Some(short) = abc_voice_property(value, &["subname", "snm"]) {
                    part.short_name = short;
                }
            }
            if let Some(stem) = abc_voice_property(value, &["stem"]) {
                let direction = match stem.to_ascii_lowercase().as_str() {
                    "up" => Some(true),
                    "down" => Some(false),
                    _ => None,
                };
                if voice_stems.len() <= *current_part_index {
                    voice_stems.resize(*current_part_index + 1, None);
                }
                voice_stems[*current_part_index] = direction;
            }
        }
        _ => {}
    }
    Ok(true)
}
