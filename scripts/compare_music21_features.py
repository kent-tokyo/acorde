#!/usr/bin/env python3
"""Compare Acorde `analyze-features` with music21's jSymbolic and native
feature extractors.

A feature agrees on a score when both tools produce the same vector
(tolerance 1e-8), or both decline to produce one (music21 raises
JSymbolicFeatureException or NativeFeatureException, or leaves the value
None; Acorde reports null).

Chord symbols are removed before extraction, as Acorde does not sound them;
ChordBassMotion, which reads them, is taken from the unchanged score.
music21's LanguageFeature is not compared.

Usage: python3 -B scripts/compare_music21_features.py ACORDE_BIN SCORE...
"""
import json
import statistics
import subprocess
import sys

import music21
from music21.features import base as featuresBase
from music21.features import jSymbolic
from music21.features import native


TEXTURE = {"MaximumNumberOfIndependentVoices", "AverageNumberOfIndependentVoices",
           "VariabilityOfNumberOfIndependentVoices"}


def texture_without_split_chords(score):
    """T1-T3 recomputed from chordify of the tie-joined score with music21's
    duplicate chords removed: after stripTies, chordify emits a second chord
    at the same offset for a joined note that crossed a bar line, so the
    chords are re-sliced at every boundary and their parts united."""
    chords = score.stripTies().chordify(addPartIdAsGroup=True, removeRedundantPitches=False)
    spans = [(c.offset, c.offset + c.quarterLength, {g for p in c.pitches for g in p.groups})
             for c in chords.flatten().getElementsByClass("Chord") if c.quarterLength > 0]
    bounds = sorted({t for a, b, _ in spans for t in (a, b)})
    found = []
    for lo, hi in zip(bounds, bounds[1:]):
        groups = set()
        for a, b, g in spans:
            if a <= lo and b >= hi:
                groups |= g
        if groups:
            found.append(len(groups))
    if not found:
        return {name: None for name in TEXTURE}
    return {"MaximumNumberOfIndependentVoices": [max(found)],
            "AverageNumberOfIndependentVoices": [sum(found) / len(found)],
            "VariabilityOfNumberOfIndependentVoices": [statistics.pstdev(found)]}


def extract(cls, score):
    try:
        vector = list(cls(score).extract().vector)
        return None if all(v is None for v in vector) else vector
    except (jSymbolic.JSymbolicFeatureException, native.NativeFeatureException,
            featuresBase.FeatureException):
        # music21 declines: no notes, or an all-zero histogram to normalize.
        return None
    except (ZeroDivisionError, statistics.StatisticsError):
        # music21 divides by an empty list: no attack differences at all.
        return None
    except Exception as error:  # noqa: BLE001 - record music21 crashes
        return f"error: {type(error).__name__}"


def feature_name(cls):
    name = cls.__name__
    return name[: -len("Feature")] if name.endswith("Feature") else name


def music21_features(path):
    original = music21.converter.parse(path)
    score = music21.converter.parse(path)
    for symbol in list(score.recurse().getElementsByClass("ChordSymbol")):
        symbol.activeSite.remove(symbol)
    out = {feature_name(cls): extract(cls, score) for cls in jSymbolic.featureExtractors}
    native_out = {}
    for cls in native.featureExtractors:
        if cls is native.LanguageFeature:
            continue
        source = original if cls is native.ChordBassMotionFeature else score
        native_out[feature_name(cls)] = extract(cls, source)
    return out, native_out, texture_without_split_chords(score)


def same(a, b):
    if a is None or b is None:
        return a is None and b is None
    if isinstance(a, str) or isinstance(b, str):
        return False
    # music21 rounds offsets in seconds near 1e-9, so allow 1e-8.
    return len(a) == len(b) and all(abs(x - y) < 1e-8 for x, y in zip(a, b))


def main(binary, paths):
    per_feature = {}
    for path in paths:
        theirs, theirs_native, fixed_texture = music21_features(path)
        raw = json.loads(subprocess.run([binary, "analyze-features", path], check=True,
                                        capture_output=True, text=True).stdout)
        rows = [(f, theirs, "") for f in raw["features"]]
        rows += [(f, theirs_native, "native ") for f in raw["native_features"]]
        for feature, reference, prefix in rows:
            name = feature["name"]
            theirs_value = reference.get(name)
            name = prefix + name
            row = per_feature.setdefault(name, {"id": feature["id"], "scores": 0, "agree": 0, "first_difference": None})
            row["scores"] += 1
            if name in fixed_texture:
                row.setdefault("agree_without_split_chords", 0)
                row["agree_without_split_chords"] += int(same(fixed_texture[name], feature["values"]))
            if same(theirs_value, feature["values"]):
                row["agree"] += 1
            elif row["first_difference"] is None:
                row["first_difference"] = {"path": path.split("/")[-1],
                                           "music21": theirs_value, "acorde": feature["values"]}
    total = sum(r["scores"] for r in per_feature.values())
    agree = sum(r["agree"] for r in per_feature.values())
    json.dump({"music21": music21.__version__, "features": len(per_feature),
               "feature_scores": total, "agree": agree, "per_feature": per_feature},
              sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
