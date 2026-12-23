use super::*;

impl MscxReader {
    /// An entity or character reference.
    pub(crate) fn on_reference(
        &mut self,
        e: &quick_xml::events::BytesRef<'_>,
    ) -> Result<(), Error> {
        if self.ignored_score_depth.is_some() {
            return Ok(());
        }
        let reference = format!("&{};", String::from_utf8_lossy(e.as_ref()));
        if let Ok(decoded) = quick_xml::escape::unescape(&reference) {
            self.text.push_str(&decoded);
        }
        Ok(())
    }
}
