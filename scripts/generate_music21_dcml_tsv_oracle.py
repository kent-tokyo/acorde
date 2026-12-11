#!/usr/bin/env python3
"""Oracle for Acorde's DCML harmony-table reader (`read_dcml_harmonies`):
music21 10.5.2's `romanText.tsvConverter.TsvHandler(path, dcml_version=2)`.

Collects every distinct label (global key, local key, chord, numeral, form,
figbass, changes, relative root, chord type) from DCML v2 harmony tables,
writes them as one table (measure = row number, onsets cycling through a few
fractions, every eleventh row in a second ending), reads that table with
music21, and appends music21's reading to each row: `m21_figure`, `m21_key`
and `m21_pitches`, `@none` for NoChord, or `!` for a label music21 raises on.
Only labels are kept, no music.

Usage: generate_music21_dcml_tsv_oracle.py OUT_TSV HARMONIES_TSV...
"""
import csv, os, sys, tempfile
from music21 import harmony
from music21.romanText import tsvConverter

COLUMNS = ["mc", "mn", "mn_onset", "timesig", "volta", "label", "globalkey",
           "localkey", "pedal", "chord", "numeral", "form", "figbass",
           "changes", "relativeroot", "cadence", "phraseend", "chord_type"]
KEY = ["globalkey", "localkey", "chord", "numeral", "form", "figbass",
       "changes", "relativeroot", "chord_type"]
ONSETS = ["0", "1/4", "1/2", "3/8", "5/16", "2/3"]


def main():
    seen = {}
    for path in sorted(sys.argv[2:]):
        with open(path, encoding="utf-8") as handle:
            for row in csv.DictReader(handle, delimiter="\t"):
                label = tuple(row.get(column) or "" for column in KEY)
                seen.setdefault(label, None)
    labels = sorted(seen)
    with tempfile.TemporaryDirectory() as tmp:
        table = os.path.join(tmp, "labels.tsv")
        with open(table, "w", encoding="utf-8", newline="") as handle:
            writer = csv.writer(handle, delimiter="\t", lineterminator="\n")
            writer.writerow(COLUMNS)
            for index, label in enumerate(labels):
                row = dict.fromkeys(COLUMNS, "")
                row.update(zip(KEY, label))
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
            except Exception:  # music21 raises on some labels
                readings.append(["!", "", ""])
                continue
            if isinstance(result, harmony.NoChord):
                readings.append(["@none", "", ""])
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
            out.write("\t".join([line, repr(float(tab.beat)), *reading]) + "\n")


if __name__ == "__main__":
    main()
