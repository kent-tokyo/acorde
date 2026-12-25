#!/usr/bin/env python3
"""Score chord and local-key readings on DCML harmony protocol v1.

Checks every score and label file of the split against its recorded SHA-256,
removes <Harmony> elements from each MS3 score, and compares at every
labelled position: Acorde's `analyze-harmony`; with --baseline, Acorde's
`analyze-vertical --infer-key --arpeggiated-bars` chords with
`analyze-local-keys` keys; and with --music21, the protocol's music21 10.5.2
recipe. See the protocol for the scoring rules.

Usage: compare_dcml_harmony.py ACORDE DLC_ROOT SPLIT [--baseline] [--music21]
       [--corpus NAME]... [--out JSON]
"""
import argparse, csv, hashlib, json, re, subprocess, tempfile
from concurrent.futures import ProcessPoolExecutor
from fractions import Fraction
from pathlib import Path

from train_dcml_harmony_model import FIFTHS, PROTOCOL, QUALITIES, gold

NAMES = ["major", "minor", "dominant-seventh", "diminished", "diminished-seventh",
         "minor-seventh", "half-diminished-seventh", "major-seventh", "augmented",
         "german-sixth", "italian-sixth", "french-sixth"]
TEMPLATES = ["major", "minor", "dominant", "diminished", "diminished-seventh",
             "minor-seventh", "half-diminished", "major-seventh", "augmented"]
STEPS = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


def name_pc(name):
    return (STEPS[name[0]] + name.count("#") - name[1:].count("b")) % 12


def key_id(fifths, mode):
    return ((fifths * 7 + (9 if mode == "minor" else 0)) % 12, int(mode == "minor"))


def run(acorde, *args):
    return json.loads(subprocess.check_output([acorde, *map(str, args)],
                                              stderr=subprocess.DEVNULL))


def acorde_harmony(acorde, score):
    segments = run(acorde, "analyze-harmony", score)["segments"]
    return [(s["measure"], s["beat"], s["duration"], name_pc(s["root"]),
             NAMES.index(s["quality"]), key_id(s["key"]["fifths"], s["key"]["mode"]))
            for s in segments]


def acorde_baseline(acorde, score):
    report = run(acorde, "analyze-vertical", score, "--infer-key", "--arpeggiated-bars")
    keys = {k["measure"]: key_id(k["key"]["fifths"], k["key"]["mode"])
            for k in run(acorde, "analyze-local-keys", score, "--method", "regions")["local_keys"]}
    chords = {}
    for entry in report["sonorities"]:
        chord = entry["label"]["chord"]
        root = chord["root"]
        kind = TEMPLATES.index(chord["kind"]) if chord["kind"] in TEMPLATES else -1
        chords[(entry["measure"], entry["beat"])] = (
            (FIFTHS[root[0]] + 7 * (root.count("#") - root[1:].count("b"))) * 7 % 12, kind)
    return chords, keys


def music21_predict(acorde, score, positions):
    from music21 import analysis, chord, converter, note
    with tempfile.TemporaryDirectory() as tmp:
        xml = Path(tmp) / "score.musicxml"
        subprocess.run([acorde, "convert", str(score), str(xml)], check=True,
                       capture_output=True)
        parsed = converter.parse(str(xml), forceSource=True)
    analyzer = analysis.floatingKey.KeyAnalyzer(parsed)
    raw = analyzer.getRawKeyByMeasure()
    analyzer.rawKeyByMeasure = raw
    analyzer.windowSize = 2
    # Measures without a raw key have no smoothed one either.
    present = [i for i, k in enumerate(raw) if k is not None]
    smoothed = dict(zip(present, analyzer.smoothInterpretationByMeasure()))
    measures = list(parsed.parts[0].getElementsByClass("Measure"))
    flat = parsed.flatten().notes.stream()
    events = [(float(n.offset), float(n.offset + n.quarterLength),
               [p for p in n.pitches]) for n in flat if isinstance(n, (note.Note, chord.Chord))]
    result = {}
    for measure, beat in positions:
        if measure >= len(measures):
            continue
        at = float(measures[measure].offset) + beat
        pitches = [p for start, end, ps in events if start <= at + 1e-4 < end for p in ps]
        key = None
        if measure in smoothed:
            k = smoothed[measure]
            key = (k.tonic.pitchClass, int(k.mode == "minor"))
        root = quality = None
        if pitches:
            c = chord.Chord(pitches)
            try:
                root = c.root().pitchClass
                quality = {"major triad": 0, "minor triad": 1, "dominant seventh chord": 2,
                           "diminished triad": 3, "diminished seventh chord": 4,
                           "minor seventh chord": 5, "half-diminished seventh chord": 6,
                           "major seventh chord": 7, "augmented triad": 8,
                           "German augmented sixth chord": 9, "Italian augmented sixth chord": 10,
                           "French augmented sixth chord": 11}.get(c.commonName)
                if quality is None:
                    # Dyads and other sets still count by their triad quality.
                    quality = {"major": 0, "minor": 1, "diminished": 3,
                               "augmented": 8}.get(c.quality, -1)
            except Exception:
                pass
        result[(measure, beat)] = (root, quality, key)
    return result


def score_case(job):
    acorde, dlc_root, case, baseline, music21 = job
    corpus, stem = case["id"].split("/")
    score = dlc_root / corpus / "MS3" / f"{stem}.mscx"
    labels = dlc_root / corpus / "harmonies" / f"{stem}.harmonies.tsv"
    for path, key in ((score, "score_sha256"), (labels, "labels_sha256")):
        if hashlib.sha256(path.read_bytes()).hexdigest() != case[key]:
            raise ValueError(f"SHA-256 mismatch: {path}")
    rows = gold(labels)
    positions = list(rows)
    result = {"id": case["id"], "labels": len(rows), "systems": {}, "errors": {}}
    with tempfile.TemporaryDirectory() as tmp:
        stripped = Path(tmp) / "score.mscx"
        stripped.write_text(re.sub(r"\s*<Harmony>.*?</Harmony>", "",
                                   score.read_text(encoding="utf-8"), flags=re.S),
                            encoding="utf-8")
        predictions = {}
        try:
            segments = acorde_harmony(acorde, stripped)
            found = {}
            for measure, beat in positions:
                inside = [s for s in segments if (s[0], s[1]) <= (measure, beat + 1e-4)]
                if inside:
                    found[(measure, beat)] = (inside[-1][3], inside[-1][4], inside[-1][5])
            predictions["acorde"] = found
        except Exception as error:
            result["errors"]["acorde"] = type(error).__name__
        if baseline:
            try:
                chords, keys = acorde_baseline(acorde, stripped)
                found = {}
                order = sorted(chords)
                for measure, beat in positions:
                    inside = [p for p in order
                              if p[0] == measure and p[1] <= beat + 1e-4]
                    root, kind = chords[inside[-1]] if inside else (None, None)
                    found[(measure, beat)] = (root, kind, keys.get(measure))
                predictions["baseline"] = found
            except Exception as error:
                result["errors"]["baseline"] = type(error).__name__
        if music21:
            try:
                predictions["music21"] = music21_predict(acorde, stripped, positions)
            except Exception as error:
                result["errors"]["music21"] = f"{type(error).__name__}: {error}"[:300]
    # Duration to the next label, for the weighted measure.
    lengths = {}
    for (measure, beat), following in zip(positions, positions[1:] + [None]):
        same = following is not None and following[0] == measure
        lengths[(measure, beat)] = following[1] - beat if same else 1.0
    for system in ["acorde"] + ["baseline"] * baseline + ["music21"] * music21:
        counts = {"root": 0, "root+type": 0, "key": 0, "all": 0}
        weighted = dict(counts)
        for position, (root, quality, _, tonic, minor) in rows.items():
            answer = predictions.get(system, {}).get(position, (None, None, None))
            right_root = answer[0] == root
            right = {"root": right_root, "root+type": right_root and answer[1] == quality,
                     "key": answer[2] == (tonic, minor)}
            right["all"] = right["root+type"] and right["key"]
            for name, value in right.items():
                counts[name] += value
                weighted[name] += value * max(lengths[position], 0)
        result["systems"][system] = {"counts": counts, "weighted": weighted}
    result["weight"] = sum(max(v, 0) for v in lengths.values())
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("acorde")
    parser.add_argument("dlc_root", type=Path)
    parser.add_argument("split", choices=["development", "holdout", "reference"])
    parser.add_argument("--protocol", type=Path, default=PROTOCOL)
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--music21", action="store_true")
    parser.add_argument("--corpus", action="append")
    parser.add_argument("--every", type=int, default=1)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if args.music21:
        import music21
        if music21.__version__ != "10.5.2":
            parser.error(f"requires music21 10.5.2; found {music21.__version__}")
    cases = [c for c in json.loads(args.protocol.read_text())["cases"]
             if c["split"] == args.split
             and (not args.corpus or c["id"].split("/")[0] in args.corpus)][::args.every]
    acorde = str(Path(args.acorde).resolve())
    jobs = [(acorde, args.dlc_root, c, args.baseline, args.music21) for c in cases]
    with ProcessPoolExecutor(4) as pool:
        results = list(pool.map(score_case, jobs))
    summary = {}
    for corpus in sorted({r["id"].split("/")[0] for r in results}) + ["ALL"]:
        part = [r for r in results if corpus in ("ALL", r["id"].split("/")[0])]
        labels, weight = sum(r["labels"] for r in part), sum(r["weight"] for r in part)
        summary[corpus] = {"pieces": len(part), "labels": labels, "systems": {
            system: {
                "share": {k: round(sum(r["systems"][system]["counts"][k] for r in part)
                                   / max(labels, 1), 4)
                          for k in part[0]["systems"][system]["counts"]},
                "weighted": {k: round(sum(r["systems"][system]["weighted"][k] for r in part)
                                      / max(weight, 1), 4)
                             for k in part[0]["systems"][system]["weighted"]},
            } for system in part[0]["systems"]}}
    errors = {r["id"]: r["errors"] for r in results if r["errors"]}
    report = {"schema_version": 1, "split": args.split,
              "acorde_sha256": hashlib.sha256(Path(acorde).read_bytes()).hexdigest(),
              "summary": summary, "errors": errors, "pieces": results}
    if args.out:
        args.out.write_text(json.dumps(report, indent=1) + "\n")
    print(json.dumps(summary["ALL"], indent=1))
    print("errors:", len(errors))


if __name__ == "__main__":
    main()
