#!/usr/bin/env python3
"""Oracle for Acorde's DCML harmony-table reader (`read_dcml_harmonies`):
music21 10.5.2's `romanText.tsvConverter.TsvHandler(path, dcml_version=2)`.

Writes one DCML v2 harmony table of generated labels (no corpus data): global
and local keys, numerals with forms, figured bass, added and replaced tones,
relative roots and chord types, drawn with a fixed seed, plus no-chord rows,
rows with only a numeral, and rows with no chord at all. music21 reads the
table, and its reading is appended to each row: `m21_beat`, then
`m21_figure`, `m21_key` and `m21_pitches`, `@none` for NoChord, or `!` for a
label music21 raises on. Labels whose reading needs a triple sharp or flat
are left out: music21 stops at quadruple accidentals (it raises past them
and respells some), which no corpus label comes near.

Usage: generate_music21_dcml_tsv_oracle.py OUT_TSV [ROWS]
"""
import csv, os, random, sys, tempfile
from music21 import harmony
from music21.pitch import AccidentalException
from music21.romanText import tsvConverter

COLUMNS = ["mc", "mn", "mn_onset", "timesig", "volta", "label", "globalkey",
           "localkey", "pedal", "chord", "numeral", "form", "figbass",
           "changes", "relativeroot", "cadence", "phraseend", "chord_type"]
TONICS = ["C", "G", "D", "A", "E", "B", "F#", "C#", "F", "Bb", "Eb", "Ab",
          "Db", "Gb", "Cb"]
DEGREES = ["I", "II", "III", "IV", "V", "VI", "VII"]
ONSETS = ["0", "1/4", "1/2", "3/8", "5/16", "2/3", "0.75", "11/8"]


def numeral(rng, accidentals=("", "", "", "b", "#")):
    degree = rng.choice(DEGREES)
    return rng.choice(accidentals) + (degree if rng.random() < 0.5 else degree.lower())


def changes(rng):
    tokens = []
    for _ in range(rng.choice([1, 1, 1, 2, 2, 3])):
        token = rng.choice(["", "", "", "+", "-"])
        token += rng.choice(["", "", "", "", "^", "v"])
        token += rng.choice(["", "", "", "#", "b", "##", "bb"])
        token += str(rng.choice([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 11, 13]))
        tokens.append(token)
    return "".join(tokens)


def label(rng):
    global_key = rng.choice(TONICS)
    if rng.random() < 0.45:
        global_key = global_key.lower()
    local = numeral(rng)
    if rng.random() < 0.05:
        local += "/" + numeral(rng)
    roll = rng.random()
    if roll < 0.02:
        return global_key, local, "@none", "@none", "", "", "", "", ""
    if roll < 0.04:
        return global_key, local, "", "", "", "", "", "", ""
    if roll < 0.06:
        aug = rng.choice(["Ger", "It", "Fr"])
        return global_key, local, aug + "6", aug, "", "6", "", "", aug
    num = numeral(rng)
    form = rng.choice(["", "", "", "", "o", "%", "M", "+", "+M"])
    figbass = rng.choice(["", "", "6", "64", "7", "65", "43", "2"])
    change = changes(rng) if rng.random() < 0.3 else ""
    relative = ""
    if rng.random() < 0.25:
        relative = numeral(rng)
        if rng.random() < 0.1:
            relative += "/" + numeral(rng)
    seventh = figbass in ("7", "65", "43", "2")
    if not seventh:
        chord_type = {"o": "o", "+": "+"}.get(form, "M" if num.isupper() else "m")
    elif form == "" and num.lstrip("#b").isupper():
        chord_type = "Mm7"
    else:
        chord_type = {"o": "o7", "%": "%7", "M": "MM7", "+": "+7", "+M": "+M7"}.get(form, "mm7")
    chord = num + form + figbass + (f"({change})" if change else "") + (f"/{relative}" if relative else "")
    if rng.random() < 0.05:
        chord = ""  # music21 then builds the figure from the columns
    return global_key, local, chord, num, form, figbass, change, relative, chord_type


def main():
    rows = int(sys.argv[2]) if len(sys.argv) > 2 else 14000
    rng = random.Random(20261211)
    with tempfile.TemporaryDirectory() as tmp:
        table = os.path.join(tmp, "labels.tsv")
        with open(table, "w", encoding="utf-8", newline="") as handle:
            writer = csv.writer(handle, delimiter="\t", lineterminator="\n")
            writer.writerow(COLUMNS)
            for index in range(rows):
                row = dict.fromkeys(COLUMNS, "")
                (row["globalkey"], row["localkey"], row["chord"], row["numeral"],
                 row["form"], row["figbass"], row["changes"], row["relativeroot"],
                 row["chord_type"]) = label(rng)
                row.update(mc=index + 1, mn=index + 1,
                           mn_onset=ONSETS[index % len(ONSETS)], timesig="4/4",
                           volta="2" if index % 11 == 10 else "")
                writer.writerow([row[column] for column in COLUMNS])
        handler = tsvConverter.TsvHandler(table, dcml_version=2)
        handler.tsvToChords()
        readings = []
        for tab in handler.chordList:
            try:
                result = tab.tabToM21()
            except AccidentalException:
                readings.append(None)
                continue
            except Exception:  # music21 raises on some labels
                readings.append(["!", "", ""])
                continue
            if isinstance(result, harmony.NoChord):
                readings.append(["@none", "", ""])
            elif any("###" in name or "---" in name
                     for name in [result.key.tonic.name]
                     + [p.name for p in result.pitches]):
                readings.append(None)
            else:
                readings.append([result.figure,
                                 f"{result.key.tonic.name} {result.key.mode}",
                                 " ".join(p.nameWithOctave for p in result.pitches)])
        with open(table, encoding="utf-8") as handle:
            lines = handle.read().splitlines()
    assert len(readings) == len(lines) - 1
    with open(sys.argv[1], "w", encoding="utf-8") as out:
        out.write(lines[0] + "\tm21_beat\tm21_figure\tm21_key\tm21_pitches\n")
        for line, tab, reading in zip(lines[1:], handler.chordList, readings):
            if reading is not None:
                out.write("\t".join([line, repr(float(tab.beat)), *reading]) + "\n")


if __name__ == "__main__":
    main()
