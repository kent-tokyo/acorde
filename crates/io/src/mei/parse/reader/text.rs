use super::*;

impl MeiReader {
    /// Character data, collected by whichever element is open.
    pub(crate) fn on_text(&mut self, event: quick_xml::events::BytesText<'_>) -> Result<(), Error> {
        if self.layout.in_layout_label {
            self.layout
                .layout_label_text
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.in_title {
            self.title
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.control.tempo_text_target.is_some() {
            self.control
                .tempo_text_buffer
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.control.in_dynamic {
            self.control
                .dynamic_text
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.note.in_syllable {
            self.note
                .syllable_text
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.note.in_ornament {
            self.note
                .ornament_text
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.harm.in_harm {
            self.harm
                .harm_text
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.harm.in_figured_bass_figure {
            self.harm
                .figured_bass_figure_text
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.harm.in_figured_bass {
            self.harm
                .figured_bass_text
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.control.in_rehearsal {
            self.control
                .rehearsal_text
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        } else if self.control.in_direction {
            self.control
                .direction_text
                .push_str(&String::from_utf8_lossy(event.as_ref()));
        }
        Ok(())
    }
}
