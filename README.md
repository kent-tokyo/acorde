# acorde

[![CI](https://github.com/kent-tokyo/acorde/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kent-tokyo/acorde/actions/workflows/ci.yml)
[![Codecov](https://codecov.io/gh/kent-tokyo/acorde/graph/badge.svg?branch=main)](https://app.codecov.io/gh/kent-tokyo/acorde)
[![docs.rs](https://docs.rs/acorde/badge.svg)](https://docs.rs/acorde)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](README.md#license)
[![crates.io](https://img.shields.io/crates/v/acorde.svg)](https://crates.io/crates/acorde)
[![Ask DeepWiki](https://img.shields.io/badge/Ask-DeepWiki-blue.svg)](https://deepwiki.com/kent-tokyo/acorde)

[English](README.md) · [日本語](README_ja.md) · [简体中文](README_zh.md)

acorde reads sheet music files (MusicXML, MuseScore, MIDI, ABC, MEI and Guitar Pro), converts
them, draws them as SVG and analyzes them. You can use it from Rust, Python, JavaScript, the
command line or an AI assistant. You don't need MuseScore installed.

**acorde is pure Rust.** On Linux, macOS and Windows the library builds without compiling any C or
C++ code, its own crates forbid `unsafe`, and CI rejects dependencies that would bring native code
in. The language bindings add a thin layer on top; [Pure Rust](CONTRIBUTING.md#pure-rust) lists
the exceptions.

```sh
pip install acorde-py                  # Python
npm install acorde-wasm                # JavaScript (browser and Node.js)
cargo add acorde acorde-render-svg     # Rust
```

For the command line, download a prebuilt executable for macOS, Linux or Windows from
[GitHub Releases](https://github.com/kent-tokyo/acorde/releases). To connect an AI assistant, see
the [MCP server setup](docs/guides/sheet-music-mcp-server.md).

If you have a particular job in mind, start with one of these:

- [Turn MusicXML into SVG](docs/guides/render-musicxml-to-svg.md)
- [Convert MuseScore files without MuseScore](docs/guides/convert-musescore-without-musescore.md)
- [Convert Guitar Pro files to MusicXML](docs/guides/guitar-pro-to-musicxml.md)
- [Show ABC tunes on a web page](docs/guides/abc-to-svg-javascript.md)
- [Turn ABC tunes into MIDI in Rust](docs/guides/abc-to-midi-rust.md)
- [Find chords and keys in Python](docs/guides/analyze-chords-and-keys-python.md)

Not sure acorde is the right tool? [The comparison page](docs/comparison.md) says when Verovio,
alphaTab, music21 or another library will serve you better. If you don't write Rust, see
[Using acorde without writing Rust](docs/without-rust.md).

For upgrades, check the [migration notes](docs/migrations.md) for Rust source and saved
arrangement replay changes. Earlier `SvgRenderOptions` compatibility history remains there.

acorde provides a serializable score model, undoable edits, bounded notation I/O, logical layout,
deterministic SVG, playback-event projection, analysis primitives, and WASM bindings. Library
crates are synchronous, UI-free, and do not read or write files.

The workspace minimum supported Rust version (MSRV) is **Rust 1.89**.

```text
input bytes/text → acorde-io → Score → acorde-layout → LayoutResult
                                      └──────────────→ acorde-render-svg → SVG
                                                               └────────→ acorde-pdf → PDF
```

## Crates

| Crate | Responsibility |
|---|---|
| `acorde-core` | Score model, commands, validation, playback, theory helpers |
| `acorde-io` | MusicXML/MXL and MIDI; optional ABC, MEI, MSCZ/MSCX, Humdrum `**kern`, Guitar Pro 3–8 and Plaine & Easie import, LilyPond export |
| `acorde-layout` | Pixel-free logical layout and print-page metadata |
| `acorde-render-svg` | Deterministic Rust/WASM SVG renderer |
| `acorde-pdf` | Optional vector PDF export through Harumi (Rust 1.89+) |
| `acorde-omr` | Optional bounded PNG analysis that produces reviewable OMR proposals |
| `acorde-analysis` | Deterministic explainable harmony and SATB analysis |
| `acorde-soundfont` | Optional bounded SF2/SF3/provider integration and SF2 WAV rendering |
| `acorde-wasm` | JavaScript bindings |
| `acorde-python` | Python bindings, published on PyPI as `acorde-py` ([guide](docs/python.md)) |
| `acorde-cli` | File-based conversion, inspection, and local MCP server |
| `acorde` | Umbrella re-export of core, I/O, and layout |

`acorde-render-svg` is intentionally not re-exported by the umbrella crate; add it directly when
rendering SVG.

## Quick start

```toml
[dependencies]
acorde = "=3.8.0"
acorde-render-svg = "=3.8.0"
```

Default I/O features are MusicXML and MIDI. Enable optional formats explicitly:

```toml
acorde = { version = "=3.8.0", features = ["abc", "mei", "mscz", "gp"] }
```

```rust
use acorde::core::{Command, ScoreEngine, SetTempoCmd};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut engine = ScoreEngine::new();
    engine.apply(Command::SetTempo(SetTempoCmd { bpm: 144 }))?;
    engine.undo()?;
    println!("{} BPM", engine.score.settings.tempo_bpm);
    Ok(())
}
```

## Format and host boundaries

MusicXML/MXL is the broadest supported interchange path. MIDI, ABC, MEI, MSCZ/MSCX, and Guitar
Pro 3–8 (`.gp3`/`.gp4`/`.gp5`/`.gpx`/`.gp`, import only), Humdrum `**kern` (`.krn`),
LilyPond (`.ly`, export only), MNX (`.mnx`, experimental), Capella (`.capx`, import only),
NoteWorthy Composer text (`.nwctxt`, import only), MuseData (`.md`, import only), bagpipe tunes
(`.bww`, import only), and Plaine & Easie (`.pae`, import only) are documented subsets, not lossless-compatibility promises. Use typed `ImportReport`, `ExportReport`,
or `compatibility-report` when a workflow must inspect omission, normalization, or semantic
difference.

acorde owns score semantics, logical geometry, deterministic SVG, and versioned browser/WASM
contracts. `acorde-pdf` is an optional in-memory Harumi adapter; hosts own fonts, UI, printing,
and end-to-end browser presentation. Optional SF2 WAV rendering accepts a caller-supplied asset;
asset licensing and device playback remain host work.

Use the [coverage matrix](docs/notation-coverage.md) for the tested boundary, the
[scorecard](docs/scorecard.md) for the current inventory, and
[external evidence](docs/external-interoperability-evidence.md) for bounded observations.

## CLI

```bash
acorde convert input.mid output.musicxml
acorde render input.musicxml output.svg
acorde render-report input.musicxml output.svg --fail-on-issues
acorde print-report input.musicxml --preset a4-score --fail-on-issues
acorde validate input.musicxml --strict
acorde mcp --root ./scores
acorde compatibility-report source.musicxml candidate.musicxml --fail-on-differences
acorde playback-report input.musicxml --bpm 120
acorde audio-render input.musicxml "MS Basic.sf3" output.wav   # accordion, bandoneon and concertina use recorded reeds (CC BY 4.0, see Licence)
acorde performance-midi input.gp output.mid
acorde omr printed-score.png draft.mscz --report draft.omr.json
acorde omr scan-1.jpg draft.mscz --draft --next-page scan-2.jpg
acorde omr-evaluate printed-score.png reference.mscz --report evaluation.json
acorde omr-apply-report provider-result.json draft.mscz --report application.json
```

Additional commands cover inspection, analysis, conversion reports, tablature, and playback;
run `acorde --help` for the versioned surface. The CLI owns file access. `omr --draft` always
writes what it read from whole pages and lists measures to check. Without it, `omr` is
deliberately a review-first, high-contrast PNG subset; its limits and no-silent-write rule are in the
[proposal contract](docs/omr-proposal-contract.md) and [validation boundary](docs/omr-validation.md).

## Documentation

Start with the [documentation guide](docs/README.md) for current contracts and
[roadmap](ROADMAP.md) for planned work. The most common references are the
[notation coverage matrix](docs/notation-coverage.md),
[migration notes](docs/migrations.md), [browser contract](docs/browser-rendering.md), and
[PDF export boundary](docs/pdf-export.md). For music-analysis comparisons,
use the [music21 analysis parity table](docs/music21-analysis-parity.md), the [source-positioned evaluation contract](docs/analysis-evaluation.md)
and its task-specific evidence before making a music21 parity claim. Current results against
Verovio, alphaTab and music21 are on one page: the [benchmark summary](docs/benchmarks/README.md).

The [Japanese overview](README_ja.md), [Chinese overview](README_zh.md),
[security contract](docs/security/threat-model.md), and [contribution guide](CONTRIBUTING.md)
remain separate entry points.

## Development

```bash
cargo fmt --all -- --check
cargo test --workspace --all-features --locked
cargo clippy --workspace --all-features --locked --all-targets -- -D warnings
```

Run focused package, fuzz, WASM, browser, or external-tool checks when changing those surfaces.
Fixture provenance and capability boundaries are part of the review contract.
[`scripts/README.md`](scripts/README.md) lists the CI, build, and evidence scripts by purpose.

### Size-oriented WASM builds

The CI size budgets and browser smoke tests use the following release build
settings. Apply them to `wasm-pack build` for full, viewer, playback-only, and
optional `measured-print` packages. The settings affect WASM build commands,
not native release profiles.

```sh
CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=thin \
  wasm-pack build crates/wasm --target web --release
```

For measured print, add `--features measured-print`. A plain `wasm-pack build`
without these environment variables uses the default Cargo release settings
and may produce larger artifacts. Performance depends on the score and runtime;
the size-oriented build can be slower for some operations.

## License

The two optional learned models of `acorde-analysis` are not covered by the licence below;
see [crates/analysis/MODELS.md](crates/analysis/MODELS.md).

MIT OR Apache-2.0, at your option. The built-in music symbols are outlines of the Leland font,
© MuseScore BVBA, under the [SIL Open Font License 1.1](crates/render-svg/fonts/leland-outlines/LICENSE.txt);
scores you render are not affected by it. The accordion reed recordings in `acorde-soundfont`
(`recorded-reeds`, built into the CLI and the browser package) are from TinySOL under
[CC BY 4.0](crates/soundfont/assets/ATTRIBUTION.md); keep that credit when you distribute them.
