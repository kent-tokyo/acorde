use super::*;

impl MscxReader {
    /// Character data.
    pub(crate) fn on_text(&mut self, e: &quick_xml::events::BytesText<'_>) -> Result<(), Error> {
        if self.ignored_score_depth.is_some() {
            return Ok(());
        }
        if let Ok(t) = quick_xml::escape::unescape(e.as_ref()) {
            self.text.push_str(&t);
        }
        Ok(())
    }
}
