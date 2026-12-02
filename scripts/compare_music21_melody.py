#!/usr/bin/env python3
"""Compare Acorde `analyze-melody` with music21's melodic measures of each part.

music21 side, for every part of each score (`part.flatten()`):
`analysis.patel.nPVI` on `notesAndRests`, `patel.melodicIntervalVariability` on the part,
`metrical.thomassenMelodicAccent` on its single notes, `analysis.discrete.Ambitus`
(`getPitchSpan` and the `niceName` of `getSolution`), and
`analysis.segmentByRests.Segmenter.getSegmentsList` lengths.
Acorde side: `acorde analyze-melody SCORE`, one profile per part (one-staff parts).

A part agrees when every measure is equal (floats to 1e-9). Prints a JSON report
with agreement per measure.

Usage: python3 -B scripts/compare_music21_melody.py ACORDE_BIN SCORE...
"""
import json
import math
import subprocess
import sys

import music21
from music21.analysis import discrete, metrical, patel, segmentByRests

MEASURES = ["event_count", "npvi", "miv", "accents", "lowest", "highest", "ambitus", "segments"]


def close(a, b):
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(close(x, y) for x, y in zip(a, b))
    if isinstance(a, float) and isinstance(b, float):
        return math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-9)
    return a == b


def music21_parts(path):
    score = music21.converter.parse(path)
    out = []
    for part in score.parts:
        flat = part.flatten()
        events = list(flat.notesAndRests)
        notes = [n for n in flat.notes if n.isNote]
        ps = [n.pitch.ps for n in notes]
        try:
            npvi = float(patel.nPVI(flat.notesAndRests.stream()))
        except ZeroDivisionError:
            npvi = None
        try:
            miv = float(patel.melodicIntervalVariability(flat))
        except (ValueError, ZeroDivisionError):
            miv = None
        metrical.thomassenMelodicAccent(notes)
        accents = [float(n.editorial.melodicAccent) for n in notes]
        ambitus = discrete.Ambitus()
        span = ambitus.getPitchSpan(flat)
        low, high = (span[0].nameWithOctave, span[1].nameWithOctave) if span else (None, None)
        nice = ambitus.getSolution(flat).niceName if span else None
        segments = [len(s) for s in segmentByRests.Segmenter.getSegmentsList(part)]
        out.append({"event_count": len(events), "npvi": npvi, "miv": miv, "accents": accents,
                    "lowest": low, "highest": high, "ambitus": nice, "segments": segments,
                    "_ps": ps})
    return out


def acorde_parts(binary, path):
    raw = subprocess.run([binary, "analyze-melody", path], check=True, capture_output=True, text=True).stdout
    return [{"event_count": p["event_count"], "npvi": p["npvi"], "miv": p["melodic_interval_variability"],
             "accents": p["melodic_accents"], "lowest": p["lowest"], "highest": p["highest"],
             "ambitus": p["ambitus"], "segments": p["segments"]}
            for p in json.loads(raw)["melodies"]]


def main(binary, paths):
    report = {"music21": music21.__version__, "files": [], "parts": 0, "parts_agree": 0,
              "measures": {m: [0, 0] for m in MEASURES}}
    for path in paths:
        name = path.rsplit("/", 1)[-1]
        try:
            m, a = music21_parts(path), acorde_parts(binary, path)
        except Exception as error:  # record and keep going
            report["files"].append({"path": name, "error": str(error)})
            continue
        if len(m) != len(a):
            report["files"].append({"path": name, "error": f"{len(m)} music21 parts, {len(a)} Acorde profiles"})
            continue
        diffs = []
        for index, (mp, ap) in enumerate(zip(m, a)):
            report["parts"] += 1
            bad = [k for k in MEASURES if not close(mp[k], ap[k])]
            for k in MEASURES:
                report["measures"][k][1] += 1
                report["measures"][k][0] += k not in bad
            if not bad:
                report["parts_agree"] += 1
            for k in bad:
                diffs.append({"part": index, "measure": k, "music21": repr(mp[k])[:200], "acorde": repr(ap[k])[:200]})
        report["files"].append({"path": name, "parts": len(m), "first_differences": diffs[:5]})
    report["measures"] = {k: f"{v[0]} / {v[1]}" for k, v in report["measures"].items()}
    json.dump(report, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
