#!/usr/bin/env python3
"""Compare Acorde `read-romantext` with music21's RomanText reader.

For every file, music21 10.5.2 (`converter.parse(path, format='romantext')`)
and Acorde each list the measures they build and, in each measure, every
Roman numeral or no-chord rest: offset in the measure, length, key, figure,
realized pitches with octaves, and the pivot reading (`I//IV`). A file
agrees when both lists are equal (offsets and lengths within 1e-9).

Usage: python3 -B scripts/compare_music21_romantext.py ACORDE_BIN FILE...
"""
import json
import subprocess
import sys

import music21
from music21 import roman, note, stream


def key_name(k):
    tonic = k.tonic.name
    return f"{tonic.lower()} minor" if k.mode == "minor" else f"{tonic} major"


def music21_rows(path):
    score = music21.converter.parse(path, format="romantext")
    part = score.parts[0]
    measures = []
    for m in part.getElementsByClass(stream.Measure):
        events = []
        for el in m.getElementsByClass([roman.RomanNumeral, note.Rest]):
            row = {"offset": float(el.offset), "length": float(el.quarterLength)}
            if isinstance(el, roman.RomanNumeral):
                row["figure"] = el.figure
                row["key"] = key_name(el.key) if el.key is not None else None
                row["pitches"] = [p.nameWithOctave for p in el.pitches]
                pivot = getattr(el, "pivotChord", None)
                if pivot is not None:
                    row["pivot"] = {"figure": pivot.figure, "key": key_name(pivot.key)}
            else:
                row["rest"] = True
            events.append(row)
        ts = m.timeSignature
        measures.append({"number": m.number, "suffix": m.numberSuffix or "",
                         "time_signature": ts.ratioString if ts else None,
                         "events": events})
    return measures


def same_event(a, b):
    if abs(a["offset"] - b["offset"]) > 1e-9 or abs(a["length"] - b["length"]) > 1e-9:
        return False
    keys = set(a) | set(b)
    keys -= {"offset", "length"}
    return all(a.get(k) == b.get(k) for k in keys)


def main(binary, paths):
    files = []
    totals = {"files": 0, "agree_files": 0, "events": 0, "agree_events": 0,
              "music21_errors": 0, "acorde_errors": 0}
    for path in paths:
        totals["files"] += 1
        try:
            theirs = music21_rows(path)
        except Exception as error:  # noqa: BLE001 - music21 refuses the file
            totals["music21_errors"] += 1
            files.append({"path": path, "music21_error": f"{type(error).__name__}"})
            continue
        result = subprocess.run([binary, "read-romantext", path], capture_output=True, text=True)
        if result.returncode != 0:
            totals["acorde_errors"] += 1
            files.append({"path": path, "acorde_error": result.stderr.strip()[:200]})
            continue
        ours = json.loads(result.stdout)["measures"]
        mine = [e for m in ours for e in m["events"]]
        their_events = [e for m in theirs for e in m["events"]]
        agree = 0
        first = None
        layout_same = [(m["number"], m["time_signature"]) for m in theirs] == \
            [(m["number"], m["time_signature"]) for m in ours]
        for m_t, m_o in zip(theirs, ours):
            for a, b in zip(m_t["events"], m_o["events"]):
                if m_t["number"] == m_o["number"] and same_event(a, b):
                    agree += 1
                elif first is None:
                    first = {"measure": m_t["number"], "music21": a, "acorde": b}
            if first is None and len(m_t["events"]) != len(m_o["events"]):
                first = {"measure": m_t["number"], "music21": m_t["events"], "acorde": m_o["events"]}
        totals["events"] += len(their_events)
        totals["agree_events"] += agree
        ok = layout_same and agree == len(their_events) == len(mine)
        totals["agree_files"] += int(ok)
        entry = {"path": path, "events": len(their_events), "agree": agree, "measures_match": layout_same}
        if not ok:
            entry["first_difference"] = first
        files.append(entry)
    json.dump({"music21": music21.__version__, **totals, "files_detail": files}, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
