#!/usr/bin/env python3
"""Compare Acorde `analyze-set-classes` with music21 `chordify` + `forteClass`.

For each input score, both tools reduce the score to sounding slices. A slice
agrees when its absolute offset, duration, pitch-class content and Forte class
are equal. Prints a JSON report with per-file and total agreement.

Usage: python3 -B scripts/compare_music21_chordify.py ACORDE_BIN SCORE...
"""
import json
import subprocess
import sys
from fractions import Fraction

import music21


def frac(x):
    return Fraction(x).limit_denominator(10000)


def music21_slices(path):
    score = music21.converter.parse(path)
    # Chord symbols are annotations, not sounding notes; music21 would
    # otherwise realize them as chord tones.
    for symbol in list(score.recurse().getElementsByClass("ChordSymbol")):
        symbol.activeSite.remove(symbol)
    out = {}
    for c in score.chordify().flatten().getElementsByClass("Chord"):
        if c.quarterLength == 0:
            continue
        pcs = tuple(sorted({p.pitchClass for p in c.pitches}))
        out[frac(c.offset)] = (frac(c.quarterLength), pcs, c.forteClass)
    return merge(out)


def acorde_slices(binary, path):
    raw = subprocess.run([binary, "analyze-set-classes", path], check=True,
                         capture_output=True, text=True).stdout
    out = {}
    for obs in json.loads(raw)["set_classes"]:
        s = obs["slice"]
        pcs = tuple(sorted({m % 12 for m in s["midi"]}))
        out[frac(s["offset"])] = (frac(s["duration"]), pcs, obs["forte_class"])
    return merge(out)


def merge(slices):
    """Join adjacent slices with equal content: music21 splits at tie
    boundaries while Acorde splits at every written note boundary."""
    merged = {}
    last = None
    for offset in sorted(slices):
        dur, pcs, name = slices[offset]
        if last is not None:
            lo, (ldur, lpcs, lname) = last, merged[last]
            if lo + ldur == offset and lpcs == pcs:
                merged[lo] = (ldur + dur, pcs, name)
                continue
        merged[offset] = (dur, pcs, name)
        last = offset
    return merged


def main(binary, paths):
    report = {"music21": music21.__version__, "files": [], "agree": 0, "music21_slices": 0, "acorde_slices": 0}
    for path in paths:
        try:
            m, a = music21_slices(path), acorde_slices(binary, path)
        except Exception as error:  # record and keep going
            report["files"].append({"path": path, "error": str(error)})
            continue
        agree = sum(1 for k, v in m.items() if a.get(k) == v)
        diffs = [str(k) for k in sorted(set(m) | set(a)) if m.get(k) != a.get(k)][:5]
        report["files"].append({"path": path, "music21": len(m), "acorde": len(a), "agree": agree, "first_differences": diffs})
        report["agree"] += agree
        report["music21_slices"] += len(m)
        report["acorde_slices"] += len(a)
    json.dump(report, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
