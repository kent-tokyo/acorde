#!/usr/bin/env python3
"""Compare Acorde's melodic search on whole scores with music21 10.5.2's
`search.base`: for every part of every MusicXML file, the five string
encodings of `part.flatten().notesAndRests` and `mostCommonMeasureRhythms`
(counts, rhythm strings and measure lists), plus the
`approximateNoteSearch` ranking of all files against the first, per method.

Usage: compare_music21_search_scores.py ACORDE_BIN FILE.musicxml...
"""
import json, subprocess, sys
from music21 import converter, search

METHODS = {"notes": search.approximateNoteSearch,
           "no-rhythm": search.approximateNoteSearchNoRhythm,
           "only-rhythm": search.approximateNoteSearchOnlyRhythm,
           "weighted": search.approximateNoteSearchWeighted}


def acorde(binary, *args):
    return json.loads(subprocess.run([binary, *args], check=True, capture_output=True,
                                     text=True).stdout)


def main():
    binary, files = sys.argv[1], sys.argv[2:]
    parts = agree = rhythm_agree = 0
    differences = []
    for path in files:
        score = converter.parse(path)
        for index, part in enumerate(score.parts):
            parts += 1
            notes = part.flatten().notesAndRests
            expected = {
                "notes": [ord(c) for c in search.translateStreamToString(notes)],
                "no_rhythm": [ord(c) for c in search.translateStreamToStringNoRhythm(notes)],
                "only_rhythm": [ord(c) for c in search.translateStreamToStringOnlyRhythm(notes)],
                "diatonic": search.translateDiatonicStreamToString(notes),
                "intervals_and_speed": [ord(c) for c in search.translateIntervalsAndSpeed(part.flatten().notesAndRests.stream())],
            }
            actual = acorde(binary, "search-melody", path, "--part", str(index), "--encodings")["encodings"]
            if actual == expected:
                agree += 1
            else:
                differences.append({"file": path, "part": index, "kind": "encodings",
                                    "fields": [k for k in expected if expected[k] != actual[k]]})
            measures = list(part.getElementsByClass("Measure"))
            rhythms = [{"count": d["number"], "rhythm": [ord(c) for c in d["rhythmString"]],
                        "measures": [measures.index(m) for m in d["measures"]]}
                       for d in search.mostCommonMeasureRhythms(part)]
            if rhythms == acorde(binary, "most-common-rhythms", path, "--part", str(index)):
                rhythm_agree += 1
            else:
                differences.append({"file": path, "part": index, "kind": "rhythms"})
    rankings = {}
    streams = [converter.parse(f).parts[0] for f in files]
    for name, method in METHODS.items():
        for i, s in enumerate(streams):
            s.oracleIndex = i
        ranked = method(streams[0], streams)
        expected = [[files[s.oracleIndex], s.matchProbability] for s in ranked]
        actual = [[r["file"], r["match_probability"]]
                  for r in acorde(binary, "similar-melodies", files[0], *files, "--method", name)]
        rankings[name] = expected == actual
    print(json.dumps({"files": len(files), "parts": parts, "encodings_agree": agree,
                      "rhythms_agree": rhythm_agree, "rankings_agree": rankings,
                      "differences": differences[:40]}, indent=1))


if __name__ == "__main__":
    main()
