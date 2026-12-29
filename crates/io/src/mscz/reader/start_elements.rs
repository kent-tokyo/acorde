use super::*;

impl MscxReader {
    /// `"Staff" if !self.part.in_part && self.measure.current_staff_id.is_none()`
    pub(super) fn start_staff(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        let id = attr_usize(e, "id").unwrap_or(1);
        let declared_part = self
            .part
            .parts_meta
            .iter()
            .find(|meta| meta.staff_ids.contains(&Some(id)));
        let part = declared_part.or_else(|| {
            let ordinal = self.score_staff_order.len();
            let mut first_staff = 0usize;
            self.part.parts_meta.iter().find(|meta| {
                let belongs = ordinal < first_staff + meta.staff_count.max(1);
                first_staff += meta.staff_count.max(1);
                belongs
            })
        });
        if let Some(meta) = part
            && meta.transpose != 0
        {
            self.part.staff_transpose.insert(id, meta.transpose);
        }
        self.score_staff_order.push(id);
        self.measure.current_staff_id = Some(id);
        self.staff_measures.entry(id).or_default();
        self.measure.cur_measure_num = 0;
        self.signature.in_staff_type = false;
        self.signature.staff_type_is_tab = false;
        self.signature.staff_type_lines = 5;
        self.signature.staff_tuning.clear();
        Ok(())
    }

    /// `"Measure" if self.measure.current_staff_id.is_some() && !self.measure.in_measure`
    pub(super) fn start_measure(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        self.measure.in_measure = true;
        self.chord.beam_group_starts = [0; 4];
        self.chord.last_voice_index = 0;
        self.marks.pending_chord_symbol = None;
        let sequential_number = self.measure.cur_measure_num.saturating_add(1);
        self.measure.cur_measure_num = attr_str(e, "number")
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(sequential_number);
        self.measure.cur_measure_len =
            attr_str(e, "len").and_then(|value| parse_mscx_measure_len(&value));
        self.measure.is_multi_measure_rest = false;
        self.measure.cur_key = None;
        self.measure.cur_time = None;
        self.measure.cur_time_symbol = None;
        self.signature.timesig_hidden = false;
        self.measure.cur_clef_events.clear();
        self.measure.cur_tempo = None;
        self.measure.cur_tempo_hidden = false;
        self.measure.cur_tempo_text = None;
        self.measure.cur_metronome = None;
        self.measure.cur_tempo_changes.clear();
        self.measure.cur_voices = [vec![], vec![], vec![], vec![]];
        self.measure.cur_channel_switches.clear();
        self.measure.cur_barline_left = Barline::Normal;
        self.measure.cur_barline_right = Barline::Normal;
        self.measure.cur_barline_written = false;
        self.measure.cur_system_break = false;
        self.measure.cur_page_break = false;
        self.measure.cur_section_break = false;
        self.measure.cur_measure_repeat = None;
        self.measure.cur_rehearsal = None;
        self.measure.cur_navigation = None;
        self.measure.cur_volta = None;
        self.measure.cur_texts.clear();
        self.measure.cur_timed_dynamics.clear();
        self.measure.cur_figured_bass.clear();
        self.measure.measure_voice_index = 0;
        self.measure.in_measure_voice_wrapper = false;
        Ok(())
    }
}
