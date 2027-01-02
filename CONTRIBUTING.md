# Contributing to acorde

acorde is a synchronous, platform-neutral score library. Keep UI, filesystem access, audio
devices, fonts, PDF generation, and print dialogs in hosts such as Composer.

## Before opening a change

- Keep `core` independent from I/O and layout; do not add Tauri, async runtimes, or filesystem
  access to core, io, or layout.
- Add `#[serde(default)]` to model additions so existing score JSON remains readable.
- For a `Note` or `Measure` field, add the matching command/history behavior, parser and
  serializer support, and an explicit loss diagnostic for unsupported interchange formats.
- Put self-authored or permission-cleared score fixtures in `tests/fixtures`; do not fetch test
  corpora at runtime.
- State capability boundaries precisely. A deterministic local test is not an external-tool,
  browser, audio-quality, or publication-quality comparison.

## Source layout

Large modules are a parent file plus private submodules in a directory of the same name, re-exported
from the parent so public paths do not change (`render.rs` and `render/`, `commands.rs` and
`commands/`). Unit tests sit beside them in `tests.rs`.

| Area | Where to look |
| --- | --- |
| SVG rendering | `crates/render-svg/src/render/` (one file per notation topic) |
| Measured-print clearance pass | `crates/render-svg/src/print_preflight/` (`collect.rs` gathers ink, `place.rs` places marks) |
| Commands and undo | `crates/core/src/model/commands/` |
| Score model | `crates/core/src/model/score/` |
| Playback | `crates/core/src/model/playback/` |
| Print layout | `crates/layout/src/print/` |
| CLI subcommands | `crates/cli/src/*_commands.rs` |
| MusicXML reader | `crates/io/src/musicxml/parser/` (`start.rs`, `empty.rs`, `end*.rs` handle events) |
| MusicXML writer | `crates/io/src/musicxml/serializer/` (`measures.rs`, `attributes.rs`, `directions.rs`, `note*.rs`) |
| MuseScore and MEI readers | `crates/io/src/mscz/reader/`, `crates/io/src/mei/parse/reader/` |
| WASM bindings | `crates/wasm/src/full_api/` (one module per area) |

Add new code to the matching submodule, or a new one, rather than to the parent file. Items used
across sibling submodules are `pub(super)`.

## Required checks

```bash
cargo fmt --all -- --check
cargo test --workspace --all-features --locked
cargo clippy --workspace --all-features --locked --all-targets -- -D warnings
python3 -B scripts/check_release_consistency.py
git diff --check
python3 -B scripts/check_doc_links.py   # when Markdown files change
```

Run the focused feature, fuzz, WASM, browser, or package checks when the edited surface needs
them.

CI (`.github/workflows/ci.yml`) runs four jobs: `checks` (contracts, doc links, release
consistency, dependency policy, SemVer, package, MSRV, fuzz smoke), `test`, `wasm`, and
`browser`. On a pull request, `test` runs on Linux only; macOS and Windows run on pushes to
`main`, nightly, and on manual dispatch, as does the measured-print browser test. A new push
cancels the older run of the same pull request or of `main`. The free plan runs at most 20 jobs
at once (5 on macOS), so prefer adding steps to an existing job over adding a job. Keep commands transactional: invalid input must return a typed error without mutating the
score or recording history.

## Pure Rust

On Linux, macOS and Windows, the published crates, the CLI, the WASM module and the Python
extension build without compiling C or C++ code, and the workspace forbids `unsafe` in acorde's own
crates (dependencies may use it). Choose dependencies, and their features, that keep it so (for
example `flate2` with `rust_backend`). `cargo deny check bans` rejects the usual crates that
compile or link native code, such as `cc`, `cmake`, `bindgen` and `pkg-config`; see `deny.toml`.

Exceptions:

- `iana-time-zone-haiku` compiles a small C++ file, on Haiku OS only. It comes from `chrono`, which
  `lopdf`, `rmcp` and `schemars` use.
- `minicov` compiles C for the WASM test runner. It is a dev-dependency and is never shipped.
- The Python bindings need PyO3, whose generated code uses `unsafe`, and a short Python wrapper.
- The npm package adds `player.js`, which connects the Rust synthesizer to Web Audio.
- Fuzz targets (libFuzzer), and the Python and Node scripts for tests, comparisons and model
  training, are development tools and are not part of the library.

## Compatibility policy

The published crates follow [Cargo's SemVer rules](https://doc.rust-lang.org/cargo/reference/semver.html)
for Rust source compatibility, not only for stored score JSON. Serde defaults keep old JSON
readable, but they do not keep Rust struct literals or exhaustive `match` expressions compiling.

- **Patch releases** (`x.y.Z`) contain fixes only. Do not add public enum variants, public struct
  fields, or required trait items; do not remove or rename public items or change their
  signatures.
- **Minor releases** (`x.Y.0`) may add public items, such as new functions, types, or variants of an
  enum marked `#[non_exhaustive]`. They must not break code that compiled against the previous
  minor release.
- **Major releases** (`X.0.0`) are the only place for source-breaking changes. List each one, with the
  consumer action it needs, in [`docs/migrations.md`](docs/migrations.md).

`cargo semver-checks` runs in CI against the latest version on crates.io. If it reports a
breaking change, either make the change compatible (for example, add a constructor instead of a
new required field) or hold it for the next major release. Prefer `#[non_exhaustive]` on new public
error enums and on enums or structs that are expected to grow.

Since 3.0, public enums and structs with five or more public fields are `#[non_exhaustive]`. New
options, results, reports, notation records and edit commands get it at any size; follow the rules
in [the extensibility page](docs/api-extensibility.md) for new types. Arrangement modules
are behind the `unstable-arrangement` feature and are outside this policy; see
[the experimental tier](docs/api-extensibility.md#experimental-arrangement-tier-497). Run their tests
with `cargo test --all-features` or `--features unstable-arrangement`.

Before a release, `python3 -B scripts/check_release_consistency.py` must report that the
workspace version, internal dependency versions, `docs/scorecard.json`, the newest `CHANGELOG.md`
release heading, and the `ROADMAP.md` baseline agree. CI and the publish workflow run it.
After tagging, record the release print benchmark against Verovio with
`scripts/bench_release_print.py` on the same host as earlier runs (see
[performance checks](docs/performance.md#release-print-comparison-with-verovio)).

## Small, reviewable changes

Explain the supported semantic slice, intentional losses, test fixtures, and host-owned behavior.
Avoid claiming full compatibility with MusicXML, MEI, MIDI, MuseScore, Verovio, alphaTab, or
music21 unless a pinned, reproducible external comparison proves that exact claim.
