//! Read, convert, render and analyze sheet music: MusicXML/MXL and MIDI by default, ABC, MEI,
//! MuseScore and Guitar Pro with features.
//!
//! This umbrella crate re-exports [`acorde-core`](acorde_core) (score model and undoable edits),
//! [`acorde-io`](acorde_io) (file formats) and [`acorde-layout`](acorde_layout) (logical layout).
//! SVG rendering is in the separate
//! [`acorde-render-svg`](https://docs.rs/acorde-render-svg) crate, and analysis in
//! [`acorde-analysis`](https://docs.rs/acorde-analysis).
//!
//! ```
//! # fn main() -> Result<(), acorde::io::Error> {
//! let score = acorde::core::Score::default();
//! let musicxml = acorde::io::serialize_musicxml(&score)?;
//! let reread = acorde::io::parse_musicxml(&musicxml)?;
//! # let _ = reread;
//! # Ok(())
//! # }
//! ```
//!
//! acorde is also published for Python (`acorde-py`), JavaScript (`acorde-wasm`), as a command
//! line tool and as an MCP server: see the
//! [repository](https://github.com/kent-tokyo/acorde).

pub use acorde_core as core;
pub use acorde_io as io;
pub use acorde_layout as layout;

#[cfg(feature = "omr")]
pub use acorde_omr as omr;

#[cfg(feature = "soundfont")]
pub use acorde_soundfont as soundfont;
