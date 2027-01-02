# acorde-wasm

WebAssembly bindings for [acorde](https://github.com/kent-tokyo/acorde), a music notation
library written in pure Rust. Parse MusicXML/MXL, MIDI, ABC, MEI, MuseScore (MSCZ/MSCX) and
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

## Playing a score

`acorde-wasm/player` plays a score in the browser with acorde's built-in SF2 synthesizer on
Web Audio. Bring your own SF2 or SF3 SoundFont (see [SoundFonts](#soundfonts)). Dynamics, articulations, pedal and tempo changes are played; ornaments are played
out in the key; bends, slides, glissandi and vibrato move the pitch.

```js
import init, { parse_musicxml } from "acorde-wasm";
import { AcordePlayer } from "acorde-wasm/player";

await init();
const scoreJson = parse_musicxml(xml);
const soundfont = await (await fetch("/GeneralUser.sf2")).arrayBuffer();
const player = await AcordePlayer.create({ scoreJson, soundfont });

// Note addresses are `part:staff:measure:voice:note`, as in rendered SVG `data-` attributes.
player.onposition = (seconds, notes) => highlight(notes);
playButton.onclick = () => player.play(); // Browsers start audio after a user gesture.
pauseButton.onclick = () => player.pause();
player.seek(12.5);
```

Practice controls:

```js
player.playbackRate = 0.75;                  // slower, same pitch (0.25 to 4)
player.playbackRange = { start: 8, end: 16 }; // seconds of the score at speed 1
player.loop = true;
player.countIn = true;                       // one measure of clicks before the start
player.setPartMuted(1, true);                // or setPartSolo, setPartVolume
player.metronomeVolume = 0.5;                // with options: { metronome: {} }
```

Part volume scales note velocity, so it applies from the next note.

The sound has a room reverb, oversampled samples, a peak limiter and, on sustaining
instruments, level changes during held notes under a hairpin. Accordion, bandoneon and concertina
parts (recognized by name or General MIDI program 21 and 23) play with recorded accordion reeds
(TinySOL, IRCAM Studio On Line, [CC BY 4.0](https://zenodo.org/records/3685367), edited for
acorde; keep this credit when you distribute them) rather than the SoundFont's samples: accordion register switches, octave reeds without beating
for the bandoneon and a single reed for the concertina. Pass `options: { reverb: 0.1 }`
for a drier room, or `options: { sound: "dry" }` for the bare synthesis of earlier releases.

The recordings are `reeds.bin` (1.1 MB), a separate file in the package so that apps which only
show scores do not download it. `AcordePlayer` fetches it next to `player.js` when the score has
such a part; pass `reeds` (a URL or the bytes) to serve it from elsewhere. If you use
`ScoreSynth` yourself, call `load_reed_recordings(bytes)` first, or those parts are synthesized.

### SoundFonts

No SoundFont is bundled. For a sound close to MuseScore's default playback, use its
[MS Basic.sf3](https://github.com/musescore/MuseScore/tree/master/share/sound) (about 51 MB,
MIT licence; keep the acknowledgements in `MS Basic_License.md` if you redistribute it).
Only the samples a score uses are decoded.

`create` also accepts `options` (partial `PlaybackOptions`, for example
`{ bpm_override: 90, metronome: {} }`), an existing `audioContext`, and a `destination` node.
For lower-level control, the `ScoreSynth` class renders the same audio block by block into
`Float32Array`s.

## More

- [Using acorde without Rust](https://github.com/kent-tokyo/acorde/blob/main/docs/without-rust.md)
- [Browser rendering contract and full API](https://github.com/kent-tokyo/acorde/blob/main/docs/browser-rendering.md)
- TypeScript declarations are included.

Licensed under MIT or Apache-2.0, at your option.
The built-in music symbols are outlines of the Leland font (© MuseScore BVBA, SIL Open Font
License 1.1, see `LICENSE-LELAND-OFL`); scores you render are not affected by it.
The accordion reed recordings are from TinySOL (CC BY 4.0, see `ATTRIBUTION-REEDS.md`); keep that
credit when you redistribute the package.
