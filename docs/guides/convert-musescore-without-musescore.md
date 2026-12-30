# Convert MuseScore files without installing MuseScore

Installing MuseScore on a server just to convert a few files is a nuisance. acorde reads
`.mscz` and `.mscx` itself and writes MusicXML, MIDI or SVG, with no display needed.

## Command line

Download the `acorde` executable from [GitHub Releases](https://github.com/kent-tokyo/acorde/releases)
(macOS, Linux, Windows), or run `cargo install acorde-cli`.

```sh
acorde convert song.mscz song.musicxml   # MusicXML (.mxl for compressed)
acorde convert song.mscz song.mid        # MIDI
acorde render song.mscz song.svg         # sheet music as SVG
```

To convert every file in a folder:

```sh
for f in *.mscz; do acorde convert "$f" "${f%.mscz}.musicxml"; done
```

## Python

```sh
pip install acorde-py
```

```python
import acorde

score = acorde.load("song.mscz")
acorde.save(score, "song.musicxml")
acorde.save(score, "song.mid")
```

## Check the result

acorde supports a documented subset of the MuseScore format, not all of it. To see what was
left out, run `acorde report song.mscz`, which prints the import warnings and losses as JSON.
The [notation coverage matrix](../notation-coverage.md) lists what is tested.

If you need output identical to MuseScore's own export or layout, use MuseScore's
[command line](https://musescore.org/en/handbook/4/command-line-usage) instead.
See [how acorde compares](../comparison.md).
