# acorde-wasm

WebAssembly bindings for [acorde](https://github.com/kent-tokyo/acorde), a music notation
library written in Rust. Parse MusicXML/MXL, MIDI, ABC, MEI, MuseScore (MSCZ/MSCX) and
Guitar Pro files, render them to SVG, analyze them, and compute playback events, in the
browser or in Node.js. No Rust toolchain is needed.

```sh
npm install acorde-wasm
```

The package version matches the acorde crates on crates.io.

## Browser and bundlers (Vite, webpack 5, …)

The default entry point is an ES module. Call `init()` once before any other function; it
fetches `acorde_wasm_bg.wasm` next to the module.

```js
import init, { parse_abc_render_svg, parse_abc_preview_svg } from "acorde-wasm";

await init();
const abc = "X:1\nT:Example\nM:4/4\nL:1/4\nK:C\nC D E F | G A B c |]";

// The whole score.
document.getElementById("score").innerHTML = parse_abc_render_svg(abc, "{}");

// A small preview of the first measures, for example in a song list.
document.getElementById("preview").innerHTML = parse_abc_preview_svg(
  abc,
  JSON.stringify({ measures: 4, width: 320 }),
);
```

## Node.js

`acorde-wasm/node` loads the module synchronously, so no `init()` is needed. It works with
both `import` and `require`.

```js
import { readFileSync } from "node:fs";
import { parse_musicxml_preview_svg } from "acorde-wasm/node";

const xml = readFileSync("score.musicxml", "utf8");
console.log(parse_musicxml_preview_svg(xml, "{}"));
```

## Previews

The `*_preview_svg` functions render only the first measures of a score on one system,
without the title, at a small staff size. They exist for ABC (`parse_abc_preview_svg`),
MusicXML (`parse_musicxml_preview_svg`, `parse_mxl_preview_svg`), MIDI
(`parse_midi_preview_svg`), MuseScore (`parse_mscz_preview_svg`), and score JSON
(`render_score_preview_svg`). Options, all optional:

| Field | Default | Meaning |
|---|---|---|
| `measures` | `4` | Measures from the start, 1–64 (a pickup counts as one) |
| `width` | `480` | SVG width in pixels |
| `staff_size` | `8` | Distance between staff lines in pixels |
| `measures_per_system` | all on one system | Wrap after this many measures |
| `show_title` | `false` | Keep score-level text such as the title |
| `interactive` | `false` | Emit `data-*` note hooks for click handling |

## More

- [Using acorde without Rust](https://github.com/kent-tokyo/acorde/blob/main/docs/without-rust.md)
- [Browser rendering contract and full API](https://github.com/kent-tokyo/acorde/blob/main/docs/browser-rendering.md)
- TypeScript declarations are included.

Licensed under MIT or Apache-2.0, at your option.
