# Using acorde without writing Rust

You do not need to write Rust to use acorde. The command-line tool, the local MCP server, and
the WebAssembly (WASM) bindings for JavaScript all expose the same parser, layout, and SVG
renderer as the Rust crates.

The `acorde` CLI, which also contains the MCP server, is available as a **prebuilt executable**
for macOS, Linux, and Windows on [GitHub Releases](https://github.com/kent-tokyo/acorde/releases).
It needs no Rust toolchain. The WASM bindings are not published as an npm package yet, so the
WASM module still has to be built once with a Rust toolchain. You never write or edit Rust code.

| I want to… | Use | Rust toolchain needed? | Rust code needed? |
|---|---|---|---|
| Convert, validate, render, or analyze files from a shell or script (Python, Node.js, Make, …) | CLI (`acorde`) | No (prebuilt) | No |
| Let an AI assistant read, check, and edit scores | Local MCP server (`acorde mcp`) | No (prebuilt) | No |
| Render or play scores in a web page or JavaScript app | WASM bindings (`acorde-wasm`) | Once, to build the module | No |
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
acorde convert tune.abc tune.musicxml
acorde validate score.musicxml --strict   # fail on anything acorde would not import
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
`/usr/local/bin/acorde` (or `~/.cargo/bin/acorde` after `cargo install`). The server is
read-only by default. Add `--allow-write` to let it write exported scores. The assistant can read
notes as compact text (`C4/4`, `[C4 E4 G4]/2`), analyze harmony, and rewrite measures; edits are
previewed and applied in an undoable session. The tools and
their limits are listed in the [CLI README](../crates/cli/README.md).

## 4. WebAssembly for browsers and JavaScript

This is the one path that still needs a Rust toolchain ([rustup.rs](https://rustup.rs/), Rust
1.89 or later), because no npm package is published yet. Build the module once with
[wasm-pack](https://rustwasm.github.io/wasm-pack/):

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

- A published npm package for the WASM bindings.
- A Python package.
- Code-signed or notarized executables.
- Prebuilt executables for releases before 3.1.0.
