# acorde

This is the main crate of acorde, a pure Rust library for working with sheet music files. It reads
MusicXML/MXL and MIDI out of the box; turn on features for ABC, MEI, MuseScore (MSCZ/MSCX) and
Guitar Pro.

The same library is available for Python (`pip install acorde-py`), JavaScript
(`npm install acorde-wasm`), the command line and as an
[MCP server for AI assistants](https://github.com/kent-tokyo/acorde/blob/main/docs/guides/sheet-music-mcp-server.md).
Guides: [MusicXML to SVG](https://github.com/kent-tokyo/acorde/blob/main/docs/guides/render-musicxml-to-svg.md) ·
[comparison with other libraries](https://github.com/kent-tokyo/acorde/blob/main/docs/comparison.md).

It re-exports `acorde-core`, `acorde-io`, and `acorde-layout` as `acorde::core`, `acorde::io`, and
`acorde::layout`. Default I/O is `musicxml` and `midi`; enable `abc`, `mei`, `mscz`, or `gp` as
needed. Optional `omr` and `soundfont` re-export `acorde-omr` and `acorde-soundfont`; use
`soundfont-sf3-vorbis` for the separately licensed Vorbis decoder.

`acorde-render-svg` is intentionally a direct dependency. Format reports retain source-located
import/export diagnostics instead of silently normalizing malformed source values.

~~~toml
[dependencies]
acorde = "=3.8.0"
acorde-render-svg = "=3.8.0"
~~~

[API documentation](https://docs.rs/acorde) · [Repository](https://github.com/kent-tokyo/acorde)

Umbrella-crate dependency and feature-boundary rules are documented in the [security contract](../../docs/security/threat-model.md).
