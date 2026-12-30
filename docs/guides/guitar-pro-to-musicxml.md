# Convert Guitar Pro files to MusicXML or MIDI

If you have tabs in Guitar Pro 3–8 (`.gp3`, `.gp4`, `.gp5`, `.gpx`, `.gp`) and need them
somewhere else, acorde can write them out as MusicXML, MIDI or SVG. It only reads Guitar Pro
files; it cannot create them.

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

## Check the result

Support is a documented subset. Run `acorde report song.gp5` to see what was not imported, and
keep the original file. See the [notation coverage matrix](../notation-coverage.md). To play
tablature interactively in a web page, alphaTab may suit you better;
see [how acorde compares](../comparison.md).
