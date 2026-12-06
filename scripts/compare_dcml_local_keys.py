#!/usr/bin/env python3
"""Score local-key estimates against DCML `localkey` labels.

Reads the case list of a DCML protocol (default
docs/archive/analysis-dcml-local-key-protocol-v1.json), checks every score
and label file against its recorded SHA-256, removes <Harmony> elements
from each MS3 score, and compares at every labelled position:

* Acorde: `acorde analyze-local-keys` with each requested variant
  (`--variant "path"` or `--variant "window --radius 4"`, repeatable);
* music21 10.5.2 (with --music21): `analysis.floatingKey.KeyAnalyzer` on
  MusicXML written by `acorde convert`, raw key per measure, smoothed with
  each window in --windows.

The gold key at a label row is its DCML local key (a numeral, possibly
chained with '/', read against the global key's major or natural-minor
scale). A prediction is exact when tonic spelling and mode both match.
Positions are (mc - 1, onset); repeated rows at one position count once.

Usage: compare_dcml_local_keys.py ACORDE DCML_ROOT SPLIT [--music21]
       [--variant ARGS]... [--windows 1,2,4] [--out JSON] [--protocol JSON]
"""
import argparse, csv, hashlib, json, re, subprocess, tempfile
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from fractions import Fraction
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PROTOCOL = ROOT / "docs/archive/analysis-dcml-local-key-protocol-v1.json"
LETTER_FIFTHS = {"F": -1, "C": 0, "G": 1, "D": 2, "A": 3, "E": 4, "B": 5}
MAJOR_DEGREES = [0, 2, 4, -1, 1, 3, 5]
MINOR_DEGREES = [0, 2, -3, -1, 1, -4, -2]
NUMERALS = ["I", "II", "III", "IV", "V", "VI", "VII"]


def tonic_fifths(name):
    """'Eb' -> -3, 'f#' -> 6 (case gives the mode elsewhere)."""
    letter, accidentals = name[0].upper(), name[1:]
    return LETTER_FIFTHS[letter] + 7 * (accidentals.count("#") - accidentals.count("b"))


def resolve_numeral(numeral, tonic, minor):
    match = re.fullmatch(r"([#b]*)([IViv]+)", numeral)
    if not match:
        raise ValueError(f"unreadable local key {numeral!r}")
    accidentals, roman = match.groups()
    degree = NUMERALS.index(roman.upper())
    offset = (MINOR_DEGREES if minor else MAJOR_DEGREES)[degree]
    offset += 7 * (accidentals.count("#") - accidentals.count("b"))
    return tonic + offset, roman.islower()


def gold_key(globalkey, localkey):
    tonic, minor = tonic_fifths(globalkey), globalkey[0].islower()
    for numeral in reversed(localkey.split("/")):
        tonic, minor = resolve_numeral(numeral, tonic, minor)
    return tonic, "minor" if minor else "major"


def gold(path):
    rows = {}
    with open(path, newline="", encoding="utf-8") as handle:
        for row in csv.DictReader(handle, delimiter="\t"):
            if not row.get("localkey") or not row.get("globalkey"):
                continue
            position = (int(row["mc"]) - 1, Fraction(row["mc_onset"]))
            rows.setdefault(position, gold_key(row["globalkey"], row["localkey"]))
    return rows


def acorde_keys(binary, path, variant):
    report = json.loads(subprocess.check_output(
        [str(binary), "analyze-local-keys", str(path), "--method", *variant.split()],
        stderr=subprocess.DEVNULL))
    keys = {}
    for item in report["local_keys"]:
        fifths, mode = item["key"]["fifths"], item["key"]["mode"]
        keys[item["measure"]] = (fifths + 3 if mode == "minor" else fifths, mode)
    return keys


def music21_keys(binary, path, work, windows):
    import music21
    from music21.analysis.floatingKey import KeyAnalyzer
    xml = work / (path.stem + ".musicxml")
    subprocess.check_call([str(binary), "convert", str(path), str(xml)],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    score = music21.converter.parse(str(xml), forceSource=True)
    raw = KeyAnalyzer(score).getRawKeyByMeasure()
    present = [index for index, key in enumerate(raw) if key is not None]
    result = {}
    for window in windows:
        # A fresh analyzer per window: KeyAnalyzer caches mutable smoothing state.
        analyzer = KeyAnalyzer(score)
        analyzer.rawKeyByMeasure = raw
        analyzer.windowSize = window
        smoothed = analyzer.smoothInterpretationByMeasure()
        result[window] = {index: (tonic_fifths(k.tonic.name.replace("-", "b")), k.mode)
                          for index, k in zip(present, smoothed)}
    return len(raw), result


def score_case(task):
    case, root, binary, variants, windows, use_music21 = task
    corpus = case["id"].split("/")[0]
    score = root / corpus / case["score_path"]
    labels = root / corpus / case["labels_path"]
    for path, key in ((score, "score_sha256"), (labels, "labels_sha256")):
        if hashlib.sha256(path.read_bytes()).hexdigest() != case[key]:
            raise SystemExit(f"{path}: SHA-256 differs from the protocol")
    expected = gold(labels)
    tools = {}
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        stripped = work / (case["id"].replace("/", "__") + ".mscx")
        stripped.write_text(re.sub(r"\s*<Harmony>.*?</Harmony>", "",
                                   score.read_text(encoding="utf-8"), flags=re.S),
                            encoding="utf-8")
        error = None
        for variant in variants:
            try:
                tools[f"acorde {variant}"] = acorde_keys(binary, stripped, variant)
            except subprocess.CalledProcessError as failure:
                tools[f"acorde {variant}"] = {}
                error = f"acorde: {failure}"
        if use_music21:
            try:
                _, by_window = music21_keys(binary, stripped, work, windows)
                for window, keys in by_window.items():
                    tools[f"music21 window {window}"] = keys
            except Exception as failure:  # music21 raises many types
                for window in windows:
                    tools[f"music21 window {window}"] = {}
                error = f"music21: {type(failure).__name__}: {failure}"
    rows = []
    for (measure, onset), key in sorted(expected.items()):
        rows.append({"measure": measure, "onset": str(onset), "gold": key,
                     **{tool: keys.get(measure) for tool, keys in tools.items()}})
    return {"id": case["id"], "corpus": corpus, "error": error, "rows": rows,
            "tools": list(tools)}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("acorde", type=Path)
    parser.add_argument("dcml_root", type=Path)
    parser.add_argument("split", choices=["development", "holdout"])
    parser.add_argument("--music21", action="store_true")
    parser.add_argument("--variant", action="append")
    parser.add_argument("--windows", default="1,2,4,8")
    parser.add_argument("--jobs", type=int, default=8)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--rows", type=Path, help="write per-position rows (JSON lines)")
    parser.add_argument("--protocol", type=Path, default=PROTOCOL)
    args = parser.parse_args()
    protocol = json.loads(args.protocol.read_text())
    variants = args.variant or ["path"]
    windows = [int(w) for w in args.windows.split(",")]
    tasks = [(case, args.dcml_root, args.acorde.resolve(), variants, windows, args.music21)
             for case in protocol["cases"] if case["split"] == args.split]
    with ProcessPoolExecutor(args.jobs) as pool:
        cases = list(pool.map(score_case, tasks))
    totals = {}
    for case in cases:
        for row in case["rows"]:
            for tool in case["tools"]:
                for group in ("all", case["corpus"]):
                    counts = totals.setdefault(tool, {}).setdefault(group, Counter())
                    counts["positions"] += 1
                    counts["available"] += row[tool] is not None
                    counts["exact"] += row[tool] is not None and tuple(row[tool]) == tuple(row["gold"])
                    pc = lambda key: (key[0] * 7 % 12, key[1])
                    counts["pc_mode"] += row[tool] is not None and pc(row[tool]) == pc(row["gold"])
    if args.rows:
        with args.rows.open("w") as handle:
            for case in cases:
                for row in case["rows"]:
                    handle.write(json.dumps({"id": case["id"], **row}) + "\n")
    result = {"protocol": args.protocol.name, "split": args.split, "cases": len(cases),
              "errors": {case["id"]: case["error"] for case in cases if case["error"]},
              "results": {tool: {group: dict(counts) for group, counts in groups.items()}
                          for tool, groups in totals.items()}}
    text = json.dumps(result, indent=2, sort_keys=True)
    if args.out:
        args.out.write_text(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
