# Render MusicXML to SVG sheet music

You have a MusicXML (or compressed `.mxl`) file and want to see it as sheet music. Pick the
section for the language you use. The same file and options always produce the same SVG.

## Command line

Get `acorde` from [GitHub Releases](https://github.com/kent-tokyo/acorde/releases).

```sh
acorde render score.musicxml score.svg --width 900 --measures-per-system 4
acorde preview score.musicxml thumbnail.svg --measures 4 --width 320
```

## Python

```sh
pip install acorde-py
```

```python
import acorde

score = acorde.load("score.musicxml")
svg = score.render_svg({"width": 900, "measures_per_system": 4})
```

## JavaScript (browser)

```sh
npm install acorde-wasm
```

```js
import init, { parse_musicxml_render_svg } from "acorde-wasm";

await init();
const xml = await (await fetch("score.musicxml")).text();
document.getElementById("score").innerHTML = parse_musicxml_render_svg(xml, "{}");
```

## JavaScript (Node.js)

```js
import { readFileSync, writeFileSync } from "node:fs";
import { parse_musicxml_render_svg } from "acorde-wasm/node";

const xml = readFileSync("score.musicxml", "utf8");
writeFileSync("score.svg", parse_musicxml_render_svg(xml, "{}"));
```

For `.mxl` files use `parse_mxl_render_svg` with the file bytes.

## Rust

```toml
[dependencies]
acorde = "3.7"
acorde-render-svg = "3.7"
```

```rust
use acorde_render_svg::{SvgRenderOptions, render_svg};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let xml = std::fs::read_to_string("score.musicxml")?;
    let score = acorde::io::parse_musicxml(&xml)?;
    let svg = render_svg(&score, &SvgRenderOptions::default())?;
    std::fs::write("score.svg", svg)?;
    Ok(())
}
```

For paged output and PDF, see [print layout](../print-layout.md) and [PDF export](../pdf-export.md).
For other renderers, see [how acorde compares](../comparison.md).
