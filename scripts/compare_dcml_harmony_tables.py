#!/usr/bin/env python3
"""Compare `acorde read-dcml-harmonies` with music21 10.5.2's
`TsvHandler(path, dcml_version=2)` on DCML harmony tables, row by row:
measure, ending, beat, and figure, key and pitches (or NoChord, or an error).

Usage: compare_dcml_harmony_tables.py ACORDE_BIN HARMONIES_TSV...
"""
import json, subprocess, sys
from music21 import harmony
from music21.romanText import tsvConverter


def music21_rows(path):
    handler = tsvConverter.TsvHandler(path, dcml_version=2)
    handler.tsvToChords()
    for tab in handler.chordList:
        volta = int(tab.volta) if str(tab.volta).strip() else None
        row = (tab.mn, volta, float(tab.beat))
        try:
            result = tab.tabToM21()
        except Exception:
            yield row + ("!",)
            continue
        if isinstance(result, harmony.NoChord):
            yield row + ("@none",)
        else:
            yield row + (result.figure, f"{result.key.tonic.name} {result.key.mode}",
                         tuple(p.nameWithOctave for p in result.pitches))


def acorde_rows(binary, path):
    output = subprocess.run([binary, "read-dcml-harmonies", path], check=True,
                            capture_output=True, text=True).stdout
    for row in json.loads(output):
        head = (row["mn"], row["volta"], row["beat"])
        if row.get("no_chord"):
            yield head + ("@none",)
        elif "error" in row:
            yield head + ("!",)
        else:
            yield head + (row["figure"], row["key"], tuple(row["pitches"]))


def main():
    binary, paths = sys.argv[1], sys.argv[2:]
    agree = rows = 0
    differences = []
    for path in paths:
        expected = list(music21_rows(path))
        actual = list(acorde_rows(binary, path))
        rows += len(expected)
        if len(actual) != len(expected):
            differences.append({"file": path, "rows": [len(actual), len(expected)]})
            continue
        for ours, theirs in zip(actual, expected):
            if ours[:2] == theirs[:2] and abs(ours[2] - theirs[2]) < 1e-9 and ours[3:] == theirs[3:]:
                agree += 1
            elif len(differences) < 50:
                differences.append({"file": path, "acorde": ours, "music21": theirs})
    print(json.dumps({"tables": len(paths), "rows": rows, "agree": agree,
                      "differences": differences}, indent=1))


if __name__ == "__main__":
    main()
