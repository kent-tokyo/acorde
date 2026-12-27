# Using acorde from Python

The `acorde-py` package on [PyPI](https://pypi.org/project/acorde-py/) gives Python direct access
to acorde's parsers, SVG renderer, converters and analysis. Wheels are prebuilt for Linux
(x86_64, ARM64, glibc and musl), macOS (Intel and Apple silicon) and Windows x86_64, for
CPython 3.10 and later, so `pip` needs no Rust toolchain.

```sh
pip install acorde-py
```

The distribution is named `acorde-py` because the name `acorde` on PyPI belongs to an unrelated
project. The module you import is `acorde`:

```python
import acorde
print(acorde.__version__)
```

The package version follows the Rust crates: each `acorde-py` release has the same version
number as the acorde release it is built from. The first release on PyPI is 3.3.1.

## Read, render and convert

```python
import acorde

score = acorde.load("tune.musicxml")   # format chosen from the extension
print(score)                           # <acorde.Score title="..." parts=1 measures=32>
print(score.statistics())              # {'measure_count': 32, 'note_count': 211, ...}

acorde.save(score, "tune.svg", width=900, measures_per_system=4)
acorde.save(score, "tune.mid")
acorde.save(score.transpose(-3), "tune-in-a.musicxml")
```

`load` reads `.musicxml`/`.xml`, `.mxl`, `.mid`/`.midi`, `.abc`, `.mscz`, `.mscx`, `.mei`,
`.gp`/`.gpx`/`.gp3`/`.gp4`/`.gp5`, `.krn` (Humdrum `**kern`), `.pae` (Plaine & Easie), `.mnx`, `.capx` (Capella), `.nwctxt` (NoteWorthy Composer), `.md`/`.musedata` (MuseData), `.bww` (bagpipe) and
`.json` (acorde's score model). `save` writes `.svg`, `.musicxml`/`.xml`, `.mid`/`.midi`,
`.mxl`, `.abc`, `.mscz`, `.mscx`, `.mei`, `.ly` (LilyPond), `.krn`, `.mnx` and `.json`.

To work with strings or bytes instead of files, use the constructors and `to_*` methods:

```python
score = acorde.Score.from_abc("X:1\nT:Example\nM:4/4\nL:1/4\nK:C\nC D E F | G A B c |]\n")

svg = score.render_svg()                              # whole score
svg = score.render_svg({"width": 600, "interactive": True})
preview = score.render_preview_svg({"measures": 2})   # small first-measures thumbnail

xml = score.to_musicxml()      # str
midi = score.to_midi()         # bytes
mscz = score.to_mscz()         # bytes
```

| Read | Write |
|---|---|
| `Score.from_musicxml(str)`, `Score.from_mxl(bytes)` | `to_musicxml() -> str` |
| `Score.from_midi(bytes)` | `to_midi() -> bytes` |
| `Score.from_abc(str)` | `to_abc() -> str` |
| `Score.from_mscz(bytes)`, `Score.from_mscx(str)` | `to_mscz() -> bytes`, `to_mscx() -> str` |
| `Score.from_mei(str)` | `to_mei() -> str` |
| `Score.from_gp(bytes)`, `Score.from_kern(str)`, `Score.from_pae(str)` | — |
| `Score.from_json(str)` | `to_json() -> str`, `to_dict() -> dict` |

`render_svg` options (all optional): `width` (px), `staff_size` (px between staff lines),
`measures_per_system`, `interactive` (emit `data-*` note hooks), `staff_gap` (staff spaces),
`auto_beam_unmarked`, `smufl_font`. `render_preview_svg` options: `measures` (default 4),
`width` (480), `staff_size` (8), `measures_per_system`, `show_title`, `interactive`.

## Analyze

Analysis methods return plain dicts and lists, with the same fields as the JSON printed by the
CLI's `analyze*` commands.

```python
score = acorde.load("chorale.musicxml")

score.analyze()                                  # chord labels, intervals, key candidates
score.estimate_keys()[0]                         # best key by the Aarden-Essen profile
score.analyze_roman_numerals(key="g minor")      # or local_radius=2 for per-measure keys
score.analyze_melody()                           # range, intervals and contour per part
score.chordify()                                 # one chord stream, as a new Score

acorde.realize_roman_numeral("V65/V", "C major")["pitches"]   # ['F#5', 'A5', 'C6', 'D6']
acorde.scale_pitches("harmonic minor", "A4")
```

`analyze_harmony()` reads chords, inversions, local keys and Roman numerals. `analyze_cadences()`
(learned cadence detector) needs a model trained on CC BY-NC-SA 4.0 data
([licence](../crates/analysis/MODELS.md)): the released wheels do not include it and raise
`RuntimeError`; build from source with `maturin develop --features learned-models`, which also
switches `analyze_harmony()` to the model trained on that data.

Analysis needs a structurally valid score; `score.validate()` returns the errors and warnings.

## Tables and notebooks

`score.notes()` returns one dict per sounding pitch (rests are left out), so it feeds
pandas directly. `onset` counts quarter notes from the start of the written score
(repeats are not expanded) and `pitch` is the written pitch.

```python
import pandas as pd

notes = pd.DataFrame(score.notes())
notes.groupby("part_name")["midi"].agg(["min", "max", "count"])
```

In Jupyter, a score shown as the last value of a cell is drawn as SVG.

Many files at once:

```python
from pathlib import Path

rows = []
for path in Path("corpus").glob("**/*.mxl"):
    try:
        score = acorde.load(path)
    except (acorde.AcordeError, ValueError) as error:
        print(path, error)
        continue
    rows.append({"file": path.name, "key": score.estimate_keys()[0]["key"], **score.statistics()})
pd.DataFrame(rows)
```

## Coming from music21

| music21 | acorde |
|---|---|
| `converter.parse(path)` | `acorde.load(path)` |
| `score.write("musicxml", path)` / `"midi"` | `acorde.save(score, path)` |
| `score.show()` in a notebook | `score` (last value of a cell) |
| `score.flatten().notes` | `score.notes()` |
| `score.transpose("M2")` | `score.transpose(2)` (semitones) |
| `score.analyze("key")` | `score.estimate_keys()[0]["key"]` |
| `score.chordify()` | `score.chordify()` |
| `roman.romanNumeralFromChord` over a score | `score.analyze_roman_numerals()` |
| `roman.RomanNumeral("V65/V", "C").pitches` | `acorde.realize_roman_numeral("V65/V", "C major")["pitches"]` |
| `scale.MajorScale("D").getPitches()` | `acorde.scale_pitches("major", "D4")` |

Scores are immutable: there is no stream to edit in place. Transposition is by semitones,
so enharmonic spelling follows acorde's rules, not a named interval.

## Errors

Parse, render and analysis failures raise `acorde.AcordeError` (a subclass of `ValueError`).
Missing files raise `OSError`, and an unknown file extension raises `ValueError`. Scores are
immutable: `transpose` and `chordify` return new `Score` objects.

## Not included yet

The Python package covers reading, writing, rendering, transposition and the main analyses.
Score editing commands, playback events, PDF export, SoundFont rendering and the arrangement
APIs are available through the [CLI](without-rust.md#2-command-line-tool), the
[WASM bindings](without-rust.md#4-webassembly-for-browsers-and-javascript) or Rust.

## Building from source

With a Rust toolchain (1.89 or later) and [maturin](https://www.maturin.rs/):

```sh
git clone https://github.com/kent-tokyo/acorde.git
cd acorde/crates/python
pip install maturin pytest
maturin develop --release
pytest tests
```
