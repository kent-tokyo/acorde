#!/usr/bin/env python3
"""Score cadence detectors on the frozen DCML protocol.

Reads docs/archive/analysis-dcml-cadence-protocol-v1.json, checks every
score and label file against its recorded SHA-256, removes <Harmony>
elements from each MS3 score, and scores:

* acorde-learned:  `acorde analyze-cadences --method learned`
* acorde-phrase:   `acorde analyze-cadences --method phrase`
* acorde-vertical: `acorde analyze-cadences --infer-key` (existing rule)
* music21-recipe-v1 (optional, needs music21 10.5.2): the recipe from
  scripts/compare_mozart_cadence_tools.py on MusicXML written by
  `acorde convert`.

Usage: compare_dcml_cadences.py ACORDE DCML_ROOT SPLIT [--music21] [--out JSON] [--protocol JSON]
DCML_ROOT holds one clone per corpus at the recorded commit.
"""
import argparse, csv, hashlib, json, re, subprocess, sys, tempfile
from collections import Counter
from fractions import Fraction
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PROTOCOL = ROOT / "docs/archive/analysis-dcml-cadence-protocol-v1.json"  # default; see --protocol
KIND = {"PAC": "authentic", "IAC": "authentic", "HC": "half", "DC": "deceptive",
        "EC": "evaded", "PC": "plagal"}


def frac(value):
    return Fraction(value).limit_denominator(960)


def gold(path):
    labels = {}
    with open(path, newline="", encoding="utf-8") as handle:
        for row in csv.DictReader(handle, delimiter="\t"):
            kind = KIND.get((row.get("cadence") or "").split("|")[0])
            if kind:
                labels[(int(row["mc"]) - 1, frac(Fraction(row["mc_onset"]) * 4))] = kind
    return labels


def run(binary, *args):
    return json.loads(subprocess.check_output([str(binary), *map(str, args)],
                                              stderr=subprocess.DEVNULL))


def acorde_phrase(binary, path):
    report = run(binary, "analyze-cadences", path, "--method", "phrase")
    return {(c["measure"], frac(c["beat"])): c["kind"].lower() for c in report["phrase_cadences"]}


def acorde_learned(binary, path):
    report = run(binary, "analyze-cadences", path, "--method", "learned")
    return {(c["measure"], frac(c["beat"])): c["kind"].lower() for c in report["learned_cadences"]}


def acorde_vertical(binary, path):
    slices = run(binary, "analyze-set-classes", path)["set_classes"]
    first = {}
    for item in slices:
        s = item["slice"]
        for a in s["sources"]:
            first.setdefault((a["measure"], a["part"], a["staff"], a["voice"], a["note"]),
                             (s["measure"], frac(s["beat"])))
    found = {}
    for c in run(binary, "analyze-cadences", path, "--infer-key")["cadence_candidates"]:
        a = c["to"]
        position = first.get((a["measure"], a["part"], a["staff"], a["voice"], a["note"]))
        if position is not None:
            found.setdefault(position, c["kind"].lower())
    return found


def music21_recipe(binary, path, work):
    sys.path.insert(0, str(ROOT / "scripts"))
    from compare_mozart_cadence_tools import music21_cadences
    xml = work / (path.stem + ".musicxml")
    subprocess.check_call([str(binary), "convert", str(path), str(xml)],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    found = {}
    for measure, beat, kind in music21_cadences(xml)[1]:
        found.setdefault((measure, frac(beat)), kind.lower())
    return found


def f1(counts):
    p = counts["correct"] / max(counts["predicted"], 1)
    r = counts["correct"] / max(counts["gold"], 1)
    return round(2 * p * r / (p + r), 4) if p + r else 0.0


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("acorde")
    parser.add_argument("dcml_root", type=Path)
    parser.add_argument("split", choices=["development", "holdout"])
    parser.add_argument("--music21", action="store_true")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--protocol", type=Path, default=PROTOCOL)
    args = parser.parse_args()
    protocol = json.loads(args.protocol.read_text())
    tools = {"acorde-learned": acorde_learned, "acorde-phrase": acorde_phrase,
             "acorde-vertical": acorde_vertical}
    if args.music21:
        tools["music21-recipe-v1"] = None
    totals = {tool: {} for tool in tools}
    failures = {}
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        for case in protocol["cases"]:
            if case["split"] != args.split:
                continue
            corpus = case["id"].split("/")[0]
            score = args.dcml_root / corpus / case["score_path"]
            labels = args.dcml_root / corpus / case["labels_path"]
            for path, key in ((score, "score_sha256"), (labels, "labels_sha256")):
                if hashlib.sha256(path.read_bytes()).hexdigest() != case[key]:
                    parser.error(f"{path}: SHA-256 differs from the protocol")
            stripped = work / (case["id"].replace("/", "__") + ".mscx")
            stripped.write_text(re.sub(r"\s*<Harmony>.*?</Harmony>", "",
                                       score.read_text(encoding="utf-8"), flags=re.S),
                                encoding="utf-8")
            expected = gold(labels)
            for tool in tools:
                try:
                    found = (music21_recipe(args.acorde, stripped, work)
                             if tool.startswith("music21")
                             else tools[tool](args.acorde, stripped))
                except subprocess.CalledProcessError:
                    # A score the tool cannot read predicts nothing; its labels still count.
                    found = {}
                    failures.setdefault(tool, []).append(case["id"])
                for group in ("all", corpus):
                    counts = totals[tool].setdefault(group, Counter())
                    counts["gold"] += len(expected)
                    counts["predicted"] += len(found)
                    counts["correct"] += sum(expected.get(p) == k for p, k in found.items())
                    for kind in set(expected.values()) | set(found.values()):
                        counts[f"gold_{kind}"] += sum(k == kind for k in expected.values())
                        counts[f"predicted_{kind}"] += sum(k == kind for k in found.values())
                        counts[f"correct_{kind}"] += sum(
                            k == kind and expected.get(p) == k for p, k in found.items())
    result = {tool: {group: {**counts, "f1": f1(counts)} for group, counts in groups.items()}
              for tool, groups in totals.items()}
    text = json.dumps({"protocol": args.protocol.name, "split": args.split,
                       "unreadable": failures, "results": result},
                      indent=2, sort_keys=True)
    if args.out:
        args.out.write_text(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
