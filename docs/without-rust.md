# Using acorde without writing Rust

You do not need to write Rust to use acorde. The command-line tool, the local MCP server, and
the WebAssembly (WASM) bindings for JavaScript all expose the same parser, layout, and SVG
renderer as the Rust crates.

At present, acorde is published only as source crates on [crates.io](https://crates.io/crates/acorde).
There are **no prebuilt CLI binaries on GitHub Releases and no npm package**. To get the CLI,
MCP server, or WASM module, you therefore need a Rust toolchain **once**, at install or build
time. You do not need it after that, and you never write or edit Rust code.

| I want to… | Use | Rust toolchain needed? | Rust code needed? |
|---|---|---|---|
| Convert, validate, render, or analyze files from a shell or script (Python, Node.js, Make, …) | CLI (`acorde`) | Once, to install | No |
| Let an AI assistant read, check, and edit scores | Local MCP server (`acorde mcp`) | Once, to install the CLI | No |
| Render or play scores in a web page or JavaScript app | WASM bindings (`acorde-wasm`) | Once, to build the module | No |
| Use the score model directly inside a Rust program | Rust crates | Yes | Yes |

## 1. Install the Rust toolchain once

Follow [rustup.rs](https://rustup.rs/). On macOS and Linux:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

On Windows, run `rustup-init.exe` from the same page. acorde requires Rust 1.89 or later
(`rustup update` upgrades an older installation).

## 2. Command-line tool

```sh
cargo install acorde-cli --locked
acorde --help
```

`cargo install` places the `acorde` executable in `~/.cargo/bin`. The CLI includes every
optional input format (MusicXML/MXL, MIDI, ABC, MEI, MSCZ/MSCX, Guitar Pro 3–8, Humdrum `**kern`,
Plaine & Easie), so no feature flags are needed.

```sh
acorde render tune.abc tune.svg
acorde convert tune.abc tune.musicxml
acorde validate score.musicxml
acorde analyze-roman score.musicxml --key "f# minor"
```

Other languages can call the CLI as a subprocess. Report commands print JSON to stdout, and the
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
`/Users/you/.cargo/bin/acorde`. The server is read-only by default. Add `--allow-write` to let it
write exported scores. Edits are previewed and applied in an undoable session. The tools and
their limits are listed in the [CLI README](../crates/cli/README.md).

## 4. WebAssembly for browsers and JavaScript

Build the module once with [wasm-pack](https://rustwasm.github.io/wasm-pack/):

```sh
cargo install wasm-pack
git clone https://github.com/kent-tokyo/acorde.git
cd acorde
wasm-pack build crates/wasm --target web --release
```

The output in `crates/wasm/pkg/` is plain JavaScript, a `.wasm` file, and TypeScript
declarations. Copy that folder into your site or app. Nothing else from Rust is needed at
runtime.

```html
<div id="score"></div>
<script type="module">
  import init, { parse_abc_render_svg } from "./pkg/acorde_wasm.js";

  await init();
  const abc = "X:1\nT:Example\nM:4/4\nL:1/4\nK:C\nC D E F | G A B c |]";
  document.getElementById("score").innerHTML = parse_abc_render_svg(abc, "{}");
</script>
```

Use `--target bundler` instead of `--target web` for webpack or Vite, and `--target nodejs` for
Node.js. Smaller viewer-only and playback-only builds, size-oriented build settings, and the
full JavaScript API are described in the [browser contract](browser-rendering.md),
[browser checks](browser-support.md), and the [viewer](wasm-viewer-profile.md) and
[playback-only](wasm-playback-profile.md) profiles.

## Not available yet

- Prebuilt `acorde` executables for macOS, Windows, or Linux on GitHub Releases.
- A published npm package for the WASM bindings.
- A Python package.

Until these exist, a Rust toolchain is required once to install or build acorde.
