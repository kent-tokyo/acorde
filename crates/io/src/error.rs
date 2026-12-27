#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("XML parse error: {0}")]
    Xml(String),
    #[error("UTF-8 error: {0}")]
    Encoding(#[from] std::string::FromUtf8Error),
    #[error("file too large ({0} bytes)")]
    TooLarge(usize),
    #[error("no note events found")]
    Empty,
    #[error("ZIP error: {0}")]
    Zip(String),
    #[error("MIDI parse error: {0}")]
    Midi(String),
    #[error("ABC parse error: {0}")]
    Abc(String),
    /// A strict import found content it would otherwise drop or approximate. Holds every
    /// problem found, ordered by source position; each carries its element path and, where
    /// known, its 1-based line and column.
    #[error("{}", strict_message(.0))]
    Strict(Vec<crate::Diagnostic>),
    #[error("MNX error: {0}")]
    Mnx(String),
    #[error("Capella error: {0}")]
    Capella(String),
    #[error("NoteWorthy error: {0}")]
    Nwc(String),
    #[error("MuseData error: {0}")]
    MuseData(String),
    #[error("BWW error: {0}")]
    Bww(String),
}

fn strict_message(diagnostics: &[crate::Diagnostic]) -> String {
    let Some(first) = diagnostics.first() else {
        return "strict import rejected the input".to_string();
    };
    let mut message = String::from("strict import rejected the input: ");
    if let (Some(line), Some(column)) = (first.line, first.column) {
        message.push_str(&format!("line {line}, column {column}: "));
    }
    message.push_str(&first.code);
    if let Some(reason) = &first.loss_reason {
        message.push_str(&format!(" ({reason})"));
    }
    if let Some(location) = &first.source_location {
        message.push_str(&format!(" at {location}"));
    }
    if diagnostics.len() > 1 {
        message.push_str(&format!(" and {} more", diagnostics.len() - 1));
    }
    message
}
