# Render ABC notation to SVG in JavaScript

The `acorde-wasm` npm package draws ABC tunes as SVG in the browser or Node.js. No server and
no Rust toolchain are needed.

```sh
npm install acorde-wasm
```

## Browser

```js
import init, { parse_abc_render_svg, parse_abc_preview_svg } from "acorde-wasm";

await init();
const abc = "X:1\nT:Example\nM:4/4\nL:1/4\nK:C\nC D E F | G A B c |]";

document.getElementById("score").innerHTML = parse_abc_render_svg(abc, "{}");

// A thumbnail of the first measures, for example for a song list.
document.getElementById("preview").innerHTML =
  parse_abc_preview_svg(abc, JSON.stringify({ measures: 4, width: 320 }));
```

## Node.js

```js
import { writeFileSync } from "node:fs";
import { parse_abc_render_svg } from "acorde-wasm/node";

const abc = "X:1\nM:4/4\nL:1/4\nK:G\nG A B c | d4 |]";
writeFileSync("tune.svg", parse_abc_render_svg(abc, "{}"));
```

acorde supports a documented subset of ABC. If you only handle ABC and want the widest ABC
support, [abcjs](https://abcjs.net) is made for that; acorde is useful when the same code must
also read MusicXML, MIDI, MuseScore or Guitar Pro files. See
[how acorde compares](../comparison.md).
