# Analyze chords, keys and Roman numerals in Python

`acorde-py` reads a score file and returns chords, key candidates and Roman numerals as plain
dictionaries. Wheels are prebuilt for Linux, macOS and Windows (CPython 3.10 or later).

```sh
pip install acorde-py
```

```python
import acorde

score = acorde.load("chorale.musicxml")     # also .mxl .mid .abc .mscz .mei .krn ...

score.analyze()                             # chord labels, intervals, key candidates
score.estimate_keys()[0]                    # most likely key
score.analyze_roman_numerals(key="G major") # Roman numeral for each sounding slice
score.analyze_harmony()                     # chords, inversions, local keys

acorde.realize_roman_numeral("V65/V", "C major")["pitches"]  # ['F#5', 'A5', 'C6', 'D6']
```

The module is imported as `acorde`; the distribution is `acorde-py` because `acorde` on PyPI is
an unrelated project.

These results are estimates. Measured agreement with expert annotations and with
[music21](https://www.music21.org/music21docs/), including where music21 is broader, is in the
[benchmark summary](../benchmarks/README.md#analysis-against-music21-recorded).
See also the [Python guide](../python.md) and [how acorde compares](../comparison.md).
