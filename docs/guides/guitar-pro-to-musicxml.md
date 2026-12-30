# Convert Guitar Pro files to MusicXML or MIDI

acorde reads Guitar Pro 3–8 files (`.gp3`, `.gp4`, `.gp5`, `.gpx`, `.gp`) and writes MusicXML,
MIDI and SVG. Guitar Pro is an input format only: acorde does not write it.

## Command line

Get `acorde` from [GitHub Releases](https://github.com/kent-tokyo/acorde/releases).

```sh
acorde convert song.gp5 song.musicxml
acorde convert song.gp5 song.mid
acorde performance-midi song.gp song.mid   # plays out bends, slides and vibrato
acorde render song.gp song.svg
```

## Python

```sh
pip install acorde-py
```

```python
import acorde

score = acorde.load("song.gp5")
acorde.save(score, "song.musicxml")
acorde.save(score, "song.mid")
```

## What to check

Support is a documented subset. Run `acorde report song.gp5` to see what was not imported, and
keep the original file. See the [notation coverage matrix](../notation-coverage.md). To play
tablature interactively in a web page, alphaTab may suit you better;
see [how acorde compares](../comparison.md).
