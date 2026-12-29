use super::*;

impl MusicXmlReader<'_> {
    /// `<harmony>` closed.
    pub(super) fn end_harmony(&mut self) -> Result<(), Error> {
        self.harmony.in_harmony = false;
        let root = build_note_name(
            &self.harmony.harmony_root_step,
            self.harmony.harmony_root_alter,
        );
        if !root.is_empty() || self.harmony.harmony_written.numeral.is_some() {
            let bass = if self.harmony.harmony_bass_step.is_empty() {
                None
            } else {
                Some(build_note_name(
                    &self.harmony.harmony_bass_step,
                    self.harmony.harmony_bass_alter,
                ))
            };
            let chord = {
                let mut value = ChordSymbol::default();
                value.root = root;
                value.kind = self.harmony.harmony_kind.clone();
                value.bass = bass;
                value.placement = self.harmony.harmony_placement.take();
                value.harmony_function = self.harmony.harmony_function.take();
                value.written = (self.harmony.harmony_written
                    != acorde_core::WrittenHarmony::default())
                .then(|| Box::new(std::mem::take(&mut self.harmony.harmony_written)));
                value.degrees = std::mem::take(&mut self.harmony.harmony_degrees);
                value
            };
            if self.harmony.pending_chord.is_some() {
                self.harmony.pending_extra_chords.push(chord);
            } else {
                self.harmony.pending_chord = Some(chord);
            }
        }
        Ok(())
    }

    /// `<figure>` closed.
    pub(super) fn end_figure(&mut self) -> Result<(), Error> {
        if !self.harmony.figured_figure_number.is_empty()
            || !self.harmony.figured_figure_prefix.is_empty()
            || !self.harmony.figured_figure_suffix.is_empty()
            || self.harmony.figured_extend_type.is_some()
        {
            if !self.harmony.figured_bass_text.is_empty() {
                self.harmony.figured_bass_text.push(' ');
            }
            self.harmony
                .figured_bass_text
                .push_str(figured_bass_modifier_display(
                    &self.harmony.figured_figure_prefix,
                ));
            self.harmony.figured_bass_text.push_str(
                match self.harmony.figured_figure_alter.as_str() {
                    "1" => "#",
                    "-1" => "b",
                    "0" => "♮",
                    "" => "",
                    other => {
                        // Keep an unrecognized alteration visible instead of dropping it.
                        // The structured detail remains separately diagnosed.
                        other
                    }
                },
            );
            self.harmony
                .figured_bass_text
                .push_str(&self.harmony.figured_figure_number);
            self.harmony
                .figured_bass_text
                .push_str(figured_bass_modifier_display(
                    &self.harmony.figured_figure_suffix,
                ));
            self.harmony
                .figured_extend_types
                .push(self.harmony.figured_extend_type.clone());
            self.harmony.figured_bass_figures.push({
                let mut value = FiguredBassFigure::default();
                value.number = self.harmony.figured_figure_number.clone();
                value.alter = (!self.harmony.figured_figure_alter.is_empty())
                    .then(|| self.harmony.figured_figure_alter.clone());
                value.prefix = (!self.harmony.figured_figure_prefix.is_empty())
                    .then(|| self.harmony.figured_figure_prefix.clone());
                value.suffix = (!self.harmony.figured_figure_suffix.is_empty())
                    .then(|| self.harmony.figured_figure_suffix.clone());
                value.extender = self.harmony.figured_figure_extender;
                value
            });
        }
        self.harmony.in_figured_figure = false;
        self.harmony.figured_figure_number.clear();
        self.harmony.figured_figure_alter.clear();
        self.harmony.figured_figure_prefix.clear();
        self.harmony.figured_figure_suffix.clear();
        Ok(())
    }

    /// `<figured-bass>` closed.
    pub(super) fn end_figured_bass(&mut self) -> Result<(), Error> {
        if !self.harmony.figured_bass_figures.is_empty() {
            self.harmony.pending_figured_groups.push({
                let mut value = FiguredBassGroup::default();
                value.voice = 0;
                value.position_beats = self.harmony.figured_bass_offset_beats;
                value.duration_beats = self.harmony.figured_bass_duration;
                value.figures = std::mem::take(&mut self.harmony.figured_bass_figures);
                value.extend_types = self.harmony.figured_extend_types.clone();
                value
            });
        }
        if !self.harmony.figured_bass_text.trim().is_empty() {
            self.harmony.pending_figured_texts.push({
                let mut value = StyledText::new(
                    TextStyle::FiguredBass,
                    self.harmony.figured_bass_text.trim().to_string(),
                );
                value.position_beats = Some(self.harmony.figured_bass_offset_beats);
                value
            });
        }
        self.harmony.figured_bass_offset_beats += self.harmony.figured_bass_duration.unwrap_or(0.0);
        self.harmony.figured_bass_text.clear();
        self.harmony.in_figured_figure = false;
        self.harmony.figured_figure_number.clear();
        self.harmony.figured_figure_alter.clear();
        self.harmony.figured_figure_prefix.clear();
        self.harmony.figured_figure_suffix.clear();
        self.harmony.figured_bass_figures.clear();
        self.harmony.in_figured_bass = false;
        Ok(())
    }
}
