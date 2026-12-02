#!/usr/bin/env python3
"""Compare Acorde `analyze-roman` with music21 Roman numeral analysis of whole scores.

music21 side, for each score: `key = score.analyze('key')`, then
`roman.romanNumeralFromChord(chord, key, preferSecondaryDominants=...)` for
every chord of `score.chordify()`, plus `analysis.harmonicFunction.romanToFunction`.
Acorde side: `acorde analyze-roman SCORE [--secondary]`.

Adjacent slices with the same spelled pitches are joined on both sides (the
tools split held notes at different boundaries). A slice agrees when its
offset, length, spelled pitches, key, figure, Roman numeral, scale degree,
functionality score and harmonic function are all equal. Prints a JSON report.

Usage: python3 -B scripts/compare_music21_roman.py ACORDE_BIN [--secondary] SCORE...
"""
import json
import subprocess
import sys
from fractions import Fraction

import music21
from music21 import roman
from music21.analysis import harmonicFunction


def frac(x):
    return Fraction(x).limit_denominator(10000)


def spelled(pitches):
    unique = {}
    for p in pitches:
        unique.setdefault(p.nameWithOctave, p)
    ordered = sorted(unique.values(), key=lambda p: (p.ps, "CDEFGAB".index(p.step)))
    return tuple(p.nameWithOctave for p in ordered)


def music21_slices(path, secondary):
    score = music21.converter.parse(path)
    for symbol in list(score.recurse().getElementsByClass("ChordSymbol")):
        symbol.activeSite.remove(symbol)
    k = score.analyze("key")
    out = {}
    for c in score.chordify().flatten().getElementsByClass("Chord"):
        if c.quarterLength == 0 or not c.pitches:
            continue
        rn = roman.romanNumeralFromChord(c, k, preferSecondaryDominants=secondary)
        function = harmonicFunction.romanToFunction(rn)
        out[frac(c.offset)] = (
            frac(c.quarterLength),
            spelled(c.pitches),
            (rn.key.tonic.name + " " + rn.key.mode).lower(),
            rn.figure,
            rn.romanNumeral,
            rn.scaleDegree,
            rn.functionalityScore,
            str(function) if function else None,
        )
    return merge(out)


def acorde_slices(binary, path, secondary):
    args = [binary, "analyze-roman", path] + (["--secondary"] if secondary else [])
    raw = subprocess.run(args, check=True, capture_output=True, text=True).stdout
    out = {}
    for obs in json.loads(raw)["roman_numerals"]:
        out[frac(obs["offset"])] = (
            frac(obs["duration"]),
            tuple(obs["pitches"]),
            obs["key"].lower(),
            obs["figure"],
            obs["roman_numeral"],
            obs["scale_degree"],
            obs["functionality_score"],
            obs["harmonic_function"],
        )
    return merge(out)


def merge(slices):
    merged = {}
    last = None
    for offset in sorted(slices):
        dur, *rest = slices[offset]
        if last is not None:
            ldur, *lrest = merged[last]
            if last + ldur == offset and lrest == rest:
                merged[last] = (ldur + dur, *rest)
                continue
        merged[offset] = (dur, *rest)
        last = offset
    return merged


def main(binary, args):
    secondary = "--secondary" in args
    paths = [a for a in args if a != "--secondary"]
    report = {"music21": music21.__version__, "prefer_secondary_dominants": secondary,
              "files": [], "agree": 0, "music21_slices": 0, "acorde_slices": 0}
    for path in paths:
        try:
            m, a = music21_slices(path, secondary), acorde_slices(binary, path, secondary)
        except Exception as error:  # record and keep going
            report["files"].append({"path": path, "error": str(error)})
            continue
        agree = sum(1 for k, v in m.items() if a.get(k) == v)
        diffs = [{"offset": str(k), "music21": repr(m.get(k)), "acorde": repr(a.get(k))}
                 for k in sorted(set(m) | set(a)) if m.get(k) != a.get(k)][:5]
        report["files"].append({"path": path.rsplit("/", 1)[-1], "music21": len(m), "acorde": len(a),
                                "agree": agree, "first_differences": diffs})
        report["agree"] += agree
        report["music21_slices"] += len(m)
        report["acorde_slices"] += len(a)
    json.dump(report, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
