#!/usr/bin/env python3
"""Check every quartet Acorde `analyze-voice-leading` locates against music21.

For each quartet in the CLI output, music21 builds
`voiceLeading.VoiceLeadingQuartet(first_before, first_after, second_before,
second_after)` from the same pitches and answers the tests Acorde reports:
parallel fifth/octave/unison, hidden fifth/octave, voice crossing and overlap,
leapNotSetWithStep, similar/contrary motion, motionType and isProperResolution
(no key). A quartet agrees when every field is equal. Prints a JSON report.

Usage: python3 -B scripts/compare_music21_voice_leading.py ACORDE_BIN SCORE...
"""
import json
import subprocess
import sys

import music21
from music21 import pitch, voiceLeading

FIELDS = {
    "parallel_fifth": lambda q: q.parallelFifth(),
    "parallel_octave": lambda q: q.parallelOctave(),
    "parallel_unison": lambda q: q.parallelUnison(),
    "hidden_fifth": lambda q: q.hiddenFifth(),
    "hidden_octave": lambda q: q.hiddenOctave(),
    "voice_crossing": lambda q: q.voiceCrossing(),
    "voice_overlap": lambda q: q.voiceOverlap(),
    "leap_not_set_with_step": lambda q: q.leapNotSetWithStep(),
    "similar_motion": lambda q: q.similarMotion(),
    "contrary_motion": lambda q: q.contraryMotion(),
    "motion_type": lambda q: q.motionType().name.lower() if q.motionType() else "unclassified",
    "proper_resolution_without_key": lambda q: q.isProperResolution(),
}
SNAKE = {"antiparallel": "anti_parallel", "nomotion": "no_motion"}


def to_pitch(p):
    name = p["step"] + ("#" * p["alter"] if p["alter"] >= 0 else "-" * -p["alter"])
    return pitch.Pitch(name + str(p["octave"]))


def main(binary, paths):
    report = {"music21": music21.__version__, "files": [], "quartets": 0, "agree": 0,
              "fields": {k: 0 for k in FIELDS}}
    for path in paths:
        name = path.rsplit("/", 1)[-1]
        raw = subprocess.run([binary, "analyze-voice-leading", path], check=True,
                             capture_output=True, text=True).stdout
        diffs = []
        quartets = json.loads(raw)["quartets"]
        for q in quartets:
            m = voiceLeading.VoiceLeadingQuartet(*[to_pitch(q[k]["pitch"]) for k in
                                                   ("first_before", "first_after", "second_before", "second_after")])
            bad = []
            for field, test in FIELDS.items():
                expected = test(m)
                if field == "motion_type":
                    expected = SNAKE.get(expected, expected)
                ok = q[field] == expected
                report["fields"][field] += ok
                if not ok:
                    bad.append((field, expected, q[field]))
            report["quartets"] += 1
            report["agree"] += not bad
            if bad:
                diffs.append({"evidence": q["evidence"][0], "differences": repr(bad)})
        report["files"].append({"path": name, "quartets": len(quartets), "first_differences": diffs[:5]})
    report["fields"] = {k: f"{v} / {report['quartets']}" for k, v in report["fields"].items()}
    json.dump(report, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
