use super::*;
use acorde_core::NamedInstrumentChannel;
use acorde_core::ScoreMetadata;
use quick_xml::events::BytesStart;

mod empty;
mod end;
mod finish;
mod reference;
mod start;
mod state;
mod text;
pub(crate) use state::*;
