# acorde-py

Python bindings for [acorde](https://github.com/kent-tokyo/acorde), a music score library
written in pure Rust. Parse, render to SVG, convert, transpose and analyze scores from Python.
Prebuilt wheels are published for Linux, macOS and Windows, so no Rust toolchain is needed.

```sh
pip install acorde-py
```

The distribution is named `acorde-py`; the module you import is `acorde`.

```python
import acorde

score = acorde.load("tune.musicxml")          # or .mxl .mid .abc .mscz .mscx .mei .gp .krn .pae
print(score, score.statistics())

svg = score.render_svg({"width": 900, "measures_per_system": 4})
acorde.save(score, "tune.svg")                # format chosen from the extension
acorde.save(score.transpose(2), "tune-up.mid")

score.analyze()                                # chords, intervals, key candidates (dicts)
score.analyze_roman_numerals(key="C major")
acorde.realize_roman_numeral("V65/V", "C major")
```

Inputs: MusicXML/MXL, MIDI, ABC, MuseScore (.mscz/.mscx), MEI, Guitar Pro 3–8,
Humdrum `**kern`, Plaine & Easie, MNX,
Capella (.capx), NoteWorthy Composer (.nwctxt), MuseData, bagpipe tunes (.bww). Outputs: SVG, MusicXML/MXL, MIDI, ABC, MuseScore, MEI, LilyPond,
Humdrum `**kern`, MNX (experimental) and acorde's JSON score model.

Full guide: [docs/python.md](https://github.com/kent-tokyo/acorde/blob/main/docs/python.md).
Licensed under MIT OR Apache-2.0.
The built-in music symbols are outlines of the Leland font (© MuseScore BVBA, SIL Open Font
License 1.1, see `LICENSE-LELAND-OFL`); scores you render are not affected by it.
