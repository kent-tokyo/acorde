#!/usr/bin/env python3
"""Compare Acorde `analyze-key-profile` with music21 discrete key analysis.

For every score and profile it checks:
  * the pitch-class duration distribution,
  * all 24 key correlations (tolerance 1e-9) and the best key,
  * windowed analysis (overlapping windows of WINDOW quarter notes),
  * floatingKey.KeyAnalyzer per-measure keys (AardenEssen, radius 4), both
    as shipped and with its cache-aliasing bug removed (see floating_keys).

Usage: python3 -B scripts/compare_music21_key_profiles.py ACORDE_BIN SCORE...
"""
import copy
import json
import subprocess
import sys

import music21
from music21.analysis import discrete, floatingKey, windowed

PROFILES = {
    "krumhansl-kessler": discrete.KrumhanslKessler,
    "aarden-essen": discrete.AardenEssen,
    "simple-weights": discrete.SimpleWeights,
    "bellman-budge": discrete.BellmanBudge,
    "temperley-kostka-payne": discrete.TemperleyKostkaPayne,
}
WINDOW = 4
NAMES = ["C", "C#", "D", "E-", "E", "F", "F#", "G", "G#", "A", "B-", "B"]


def key_id(pc, mode):
    return f"{pc}{mode[:3]}"


def acorde(binary, path, profile, extra=()):
    out = subprocess.run([binary, "analyze-key-profile", path, "--profile", profile, *extra],
                         check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def main(binary, paths):
    totals = {p: {"scores": 0, "distribution": 0, "best": 0, "all_24": 0,
                  "windows": 0, "windows_agree": 0} for p in PROFILES}
    floating = {"measures": 0, "agree": 0, "scores": 0, "scores_all_agree": 0,
                "agree_with_cache_aliasing_fixed": 0}
    original = floatingKey.KeyAnalyzer.getInterpretationByMeasure
    for path in paths:
        score = music21.converter.parse(path)
        for symbol in list(score.recurse().getElementsByClass("ChordSymbol")):
            symbol.activeSite.remove(symbol)
        flat = score.flatten().notesAndRests.getElementsNotOfClass("Unpitched")
        for name, cls in PROFILES.items():
            t = totals[name]
            ours = acorde(binary, path, name, ["--window", str(WINDOW)])
            analyzer = cls()
            dist = analyzer._getPitchClassDistribution(flat.stream())
            t["scores"] += 1
            if all(abs(a - b) < 1e-9 for a, b in zip(dist, ours["pitch_class_durations"])):
                t["distribution"] += 1
            k = analyzer.getSolution(score)
            theirs = {key_id(x.tonic.pitchClass, x.mode): x.correlationCoefficient
                      for x in [k] + k.alternateInterpretations}
            mine = {key_id(x["tonic"], x["mode"]): x["correlation"] for x in ours["keys"]}
            best = ours["keys"][0]
            if key_id(best["tonic"], best["mode"]) == key_id(k.tonic.pitchClass, k.mode):
                t["best"] += 1
            if len(mine) == 24 and all(abs(theirs[i] - mine[i]) < 1e-9 for i in theirs):
                t["all_24"] += 1
            wa = windowed.WindowedAnalysis(score, cls())
            solutions, _ = wa.analyze(WINDOW, windowType="overlap")
            ours_w = ours["windows"]
            t["windows"] += len(solutions)
            for theirs_w, mine_w in zip(solutions, ours_w):
                p, mode, _ = theirs_w
                b = mine_w["best"]
                if p is None and b is None:
                    t["windows_agree"] += 1
                elif p is not None and b is not None and \
                        key_id(p.pitchClass, mode) == key_id(b["tonic"], b["mode"]):
                    t["windows_agree"] += 1
        ka = floatingKey.KeyAnalyzer(score)
        theirs_f = [key_id(x.tonic.pitchClass, x.mode) for x in ka.run()]
        ours_f = [key_id(x["tonic"], x["mode"]) for x in
                  acorde(binary, path, "aarden-essen", ["--floating-radius", "4"])["floating_keys"]]
        floatingKey.KeyAnalyzer.getInterpretationByMeasure = \
            lambda self, i: copy.copy(original(self, i))
        fixed = [key_id(x.tonic.pitchClass, x.mode) for x in floatingKey.KeyAnalyzer(score).run()]
        floatingKey.KeyAnalyzer.getInterpretationByMeasure = original
        floating["agree_with_cache_aliasing_fixed"] += sum(a == b for a, b in zip(fixed, ours_f))
        floating["scores"] += 1
        floating["measures"] += len(theirs_f)
        floating["agree"] += sum(a == b for a, b in zip(theirs_f, ours_f))
        floating["scores_all_agree"] += int(theirs_f == ours_f)
    json.dump({"music21": music21.__version__, "window_quarters": WINDOW,
               "profiles": totals, "floating_key_aarden_essen_radius_4": floating},
              sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
