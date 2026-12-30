# Using acorde without writing Rust

You do not need to write Rust to use acorde. The command-line tool, the local MCP server, the
Python package, and the WebAssembly (WASM) bindings for JavaScript all expose the same parser, layout, and SVG
renderer as the Rust crates.

The `acorde` CLI, which also contains the MCP server, is available as a **prebuilt executable**
for macOS, Linux, and Windows on [GitHub Releases](https://github.com/kent-tokyo/acorde/releases).
It needs no Rust toolchain. The WebAssembly bindings are published on npm as
[`acorde-wasm`](https://www.npmjs.com/package/acorde-wasm), so they need no Rust toolchain
either. The Python package is published on PyPI as
[`acorde-py`](https://pypi.org/project/acorde-py/) with prebuilt wheels. You never write or edit
Rust code.

| I want to… | Use | Rust toolchain needed? | Rust code needed? |
|---|---|---|---|
| Convert, validate, render, or analyze files from a shell or script (Python, Node.js, Make, …) | CLI (`acorde`) | No (prebuilt) | No |
| Let an AI assistant read, check, and edit scores | Local MCP server (`acorde mcp`) | No (prebuilt) | No |
| Parse, render, convert, or analyze scores inside a Python program | PyPI package (`acorde-py`) | No (prebuilt wheels) | No |
| Render or play scores in a web page or JavaScript app | npm package (`acorde-wasm`) | No (prebuilt) | No |
| Use the score model directly inside a Rust program | Rust crates | Yes | Yes |

## 1. Download the CLI

Open the latest [GitHub Release](https://github.com/kent-tokyo/acorde/releases/latest) and
download the archive for your platform:

| Platform | Archive |
|---|---|
| macOS (Apple silicon) | `acorde-<version>-aarch64-apple-darwin.tar.gz` |
| macOS (Intel) | `acorde-<version>-x86_64-apple-darwin.tar.gz` |
| Linux x86_64 (static, any distribution) | `acorde-<version>-x86_64-unknown-linux-musl.tar.gz` |
| Linux ARM64 (static, any distribution) | `acorde-<version>-aarch64-unknown-linux-musl.tar.gz` |
| Windows x86_64 | `acorde-<version>-x86_64-pc-windows-msvc.zip` |

Each archive has a matching `.sha256` file. Extract it and put `acorde` (`acorde.exe` on
Windows) in a folder on your `PATH`, for example `~/.local/bin` or `/usr/local/bin`:

```sh
tar -xzf acorde-<version>-aarch64-apple-darwin.tar.gz
mv acorde-<version>-aarch64-apple-darwin/acorde /usr/local/bin/
acorde --help
```

The executables are not code-signed. On macOS, a file downloaded with a browser may be blocked
by Gatekeeper; run `xattr -d com.apple.quarantine /usr/local/bin/acorde` once to allow it. On
Windows, SmartScreen may ask you to confirm the first run.

### Alternative: install with Cargo

If you already have a Rust toolchain (1.89 or later, from [rustup.rs](https://rustup.rs/)), you
can build and install the same CLI instead:

```sh
cargo install acorde-cli --locked
```

## 2. Command-line tool

The CLI includes every
optional input format (MusicXML/MXL, MIDI, ABC, MEI, MSCZ/MSCX, Guitar Pro 3–8, Humdrum `**kern`,
Plaine & Easie), so no feature flags are needed.

```sh
acorde render tune.abc tune.svg
acorde preview tune.abc tune-preview.svg --measures 4 --width 320
acorde convert tune.abc tune.musicxml
acorde validate score.musicxml --strict   # fail on anything acorde would not import
acorde analyze-roman score.musicxml --key "f# minor"
```

Other languages can call the CLI as a subprocess (from Python, the
[`acorde-py` package](#5-python) is usually simpler). Report commands print JSON to stdout, and the
`--fail-on-*` flags turn a selected problem into a non-zero exit code. For example, in Python:

```python
import json, subprocess

subprocess.run(["acorde", "render", "tune.abc", "tune.svg"], check=True)
report = json.loads(
    subprocess.run(
        ["acorde", "render-report", "tune.abc", "tune.svg"],
        check=True, capture_output=True, text=True,
    ).stdout
)
```

The [CLI README](../crates/cli/README.md) lists all commands.

## 3. Local MCP server for AI assistants

### One-file bundle

`acorde-<version>.mcpb` on [GitHub Releases](https://github.com/kent-tokyo/acorde/releases) is an
[MCP bundle](https://github.com/anthropics/mcpb) with the executables for macOS, Linux, and
Windows inside. Open it in a client that supports MCP bundles, such as Claude Desktop, and choose
the folder that holds your scores. The bundle is read-only: it can preview edits but not save
files. The server is listed in the [MCP Registry](https://registry.modelcontextprotocol.io) as
`io.github.kent-tokyo/acorde`.

### Any MCP client

After installing the CLI, `acorde mcp` serves score tools to an MCP client over stdio. It does not
open a network port. Add it to your MCP client's configuration, for example:

```json
{
  "mcpServers": {
    "acorde": {
      "command": "acorde",
      "args": ["mcp", "--root", "/path/to/scores"]
    }
  }
}
```

If the client cannot find `acorde` on its `PATH`, use the full path, such as
`/usr/local/bin/acorde` (or `~/.cargo/bin/acorde` after `cargo install`). The server is
read-only by default. Add `--allow-write` to let it write exported scores. The assistant can read
notes as compact text (`C4/4`, `[C4 E4 G4]/2`), analyze harmony, and rewrite measures; edits are
previewed and applied in an undoable session. The tools and
their limits are listed in the [CLI README](../crates/cli/README.md).

## 4. WebAssembly for browsers and JavaScript

Install the npm package:

```sh
npm install acorde-wasm
```

In a browser or with a bundler (Vite, webpack 5, …), import the default entry point and call
`init()` once. It loads `acorde_wasm_bg.wasm` from next to the module:

```html
<div id="score"></div>
<script type="module">
  import init, { parse_abc_render_svg } from "acorde-wasm";

  await init();
  const abc = "X:1\nT:Example\nM:4/4\nL:1/4\nK:C\nC D E F | G A B c |]";
  document.getElementById("score").innerHTML = parse_abc_render_svg(abc, "{}");
</script>
```

Without a bundler, point the import at a CDN that serves npm packages, for example
`https://cdn.jsdelivr.net/npm/acorde-wasm/web/acorde_wasm.js`, or copy the package's `web/`
folder into your site.

In Node.js, use `acorde-wasm/node`. It loads synchronously and needs no `init()`:

```js
import { readFileSync } from "node:fs";
import { parse_musicxml_render_svg } from "acorde-wasm/node";

const svg = parse_musicxml_render_svg(readFileSync("score.musicxml", "utf8"), "{}");
```

The full JavaScript API, smaller viewer-only and playback-only builds, and size-oriented
build settings are described in the [browser contract](browser-rendering.md),
[browser checks](browser-support.md), and the [viewer](wasm-viewer-profile.md) and
[playback-only](wasm-playback-profile.md) profiles. Those smaller profiles are not on npm;
build them with wasm-pack as below.

### Small previews of the first measures

For a song list or a file picker, the preview functions render only the first measures on one
system, without the title, at a small staff size (8 px between staff lines, 480 px wide by
default):

```js
import init, { parse_abc_preview_svg } from "acorde-wasm";

await init();
item.innerHTML = parse_abc_preview_svg(abc, JSON.stringify({ measures: 4, width: 320 }));
```

There is one for each common input: `parse_abc_preview_svg`, `parse_musicxml_preview_svg`,
`parse_mxl_preview_svg`, `parse_midi_preview_svg`, `parse_mscz_preview_svg`, and
`render_score_preview_svg` for score JSON (from 3.2.0). Every option is optional:

| Field | Default | Meaning |
|---|---|---|
| `measures` | `4` | Measures from the start, 1–64 (a pickup counts as one) |
| `width` | `480` | SVG width in pixels |
| `staff_size` | `8` | Distance between staff lines in pixels |
| `measures_per_system` | all on one system | Wrap after this many measures |
| `show_title` | `false` | Keep score-level text such as the title |
| `interactive` | `false` | Emit `data-*` note hooks for click handling |

The CLI has the same preview as `acorde preview`, and Rust code can call
`acorde_render_svg::render_preview_svg`.

### Building the module yourself

To use an unreleased commit or a smaller profile, build with a Rust toolchain
([rustup.rs](https://rustup.rs/), Rust 1.89 or later) and
[wasm-pack](https://rustwasm.github.io/wasm-pack/):

```sh
cargo install wasm-pack
git clone https://github.com/kent-tokyo/acorde.git
cd acorde
wasm-pack build crates/wasm --target web --release
```

The output in `crates/wasm/pkg/` is plain JavaScript, a `.wasm` file, and TypeScript
declarations. Use `--target bundler` for webpack or Vite, and `--target nodejs` for Node.js.
`node scripts/build-npm-package.mjs` builds the same package that is published to npm.

## 5. Python

Install the package from PyPI. The distribution is `acorde-py`; the module is `acorde`:

```sh
pip install acorde-py
```

```python
import acorde

score = acorde.load("tune.musicxml")           # also .mxl .mid .abc .mscz .mei .gp .krn .pae
acorde.save(score, "tune.svg", width=900)
acorde.save(score.transpose(2), "tune-up.mid")
print(score.analyze_roman_numerals(key="C major")[:3])
```

Wheels cover Linux (x86_64 and ARM64), macOS (Intel and Apple silicon), and Windows x86_64 for
CPython 3.10 and later. The full Python API is in [Using acorde from Python](python.md).

## Not available yet

- npm packages for the smaller viewer-only and playback-only WASM profiles.
- npm versions for releases before 3.1.0.
- Python packages for 3.3.0 and earlier releases.
- Score editing, playback, and PDF export from the Python package (use the CLI or WASM).
- Code-signed or notarized executables.
- Prebuilt executables for releases before 3.1.0.
