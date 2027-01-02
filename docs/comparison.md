# acorde and other music notation libraries

There are several good music notation libraries, and acorde is not always the one to pick.
What this page says about other projects comes from their own package pages as of 2026-12-30,
so check there before you decide. For measured numbers, see the
[benchmark summary](benchmarks/README.md).

| Tool | Main job | Language | Licence | Choose it when |
|---|---|---|---|---|
| **acorde** | Read, convert, render, analyze and edit scores | Pure Rust; Python, JavaScript (WASM), CLI, MCP | MIT or Apache-2.0 | You need one permissively licensed library for several formats and languages, undoable edits, or an MCP server |
| [Verovio](https://www.verovio.org) | Engraving MEI (and MusicXML, Humdrum, ABC and more) to SVG | C++; JavaScript, Python | LGPL-3.0 | You work with MEI or want a mature engraver for scholarly editions |
| [alphaTab](https://alphatab.net) | Interactive sheet music and tablature with playback | TypeScript; .NET, Android | MPL-2.0 | You are building a guitar tab player |
| [OpenSheetMusicDisplay](https://opensheetmusicdisplay.org) | Showing MusicXML in the browser | TypeScript (on VexFlow) | BSD-3-Clause | You only display MusicXML in a web page |
| [abcjs](https://abcjs.net) | Rendering and playing ABC | JavaScript | MIT | Your music is all ABC |
| [webmscore](https://github.com/LibreScore/webmscore) | MuseScore's engine compiled to WASM | C++ (WASM) | GPL | You want MuseScore's own layout and export in JavaScript |
| [MuseScore](https://musescore.org) command line | Converting and exporting with the desktop application | C++ | GPL-3.0 | Output must match MuseScore exactly and you can install it |
| [music21](https://www.music21.org/music21docs/) | Computational musicology | Python | BSD-3-Clause | You need its wide analysis toolkit and corpus |

## Where acorde falls short

- Format support is a documented subset. See the [notation coverage matrix](notation-coverage.md).
- Engraving is not independently reviewed, and long scores are slower than in Verovio in the
  [recorded measurement](benchmarks/README.md#print-speed-and-memory-re-measured).
- music21 has a much broader analysis toolkit. See the
  [feature parity table](music21-analysis-parity.md).
- It is a library and command-line tool, not a notation editor with a user interface.

## Guides

- [Render MusicXML to SVG](guides/render-musicxml-to-svg.md)
- [Convert MuseScore files without MuseScore](guides/convert-musescore-without-musescore.md)
- [Convert Guitar Pro files](guides/guitar-pro-to-musicxml.md)
- [Render ABC in JavaScript](guides/abc-to-svg-javascript.md)
- [Convert ABC to MIDI in Rust](guides/abc-to-midi-rust.md)
- [Analyze chords and keys in Python](guides/analyze-chords-and-keys-python.md)
- [Sheet music MCP server for AI assistants](guides/sheet-music-mcp-server.md)
