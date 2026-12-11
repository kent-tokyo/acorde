#!/usr/bin/env python3
"""Train the learned cadence detector (crates/analysis/src/cadence_model_v1.bin).

Reads the development split of DCML cadence protocol v3, strips <Harmony>
from each MS3 score, dumps candidate features with
`acorde analyze-cadences --method features`, labels each candidate with
the DCML cadence at its position (PAC/IAC -> 1, HC -> 2, DC/EC/PC -> 3,
none -> 0), and fits scikit-learn's HistGradientBoostingClassifier
(150 rounds, 8 leaves, learning rate 0.1, L2 1.0, random_state 0).
With --loco it instead scores each development corpus with a model trained
on the others and prints F1 per threshold.

Usage: train_dcml_cadence_model.py ACORDE DCML_ROOT (--out MODEL_BIN | --loco)
Needs numpy and scikit-learn (1.8).
"""
import argparse, csv, json, re, struct, subprocess, tempfile
from fractions import Fraction
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PROTOCOL = ROOT / "docs/archive/analysis-dcml-cadence-protocol-v3.json"
CLASS = {"PAC": 1, "IAC": 1, "HC": 2, "DC": 3, "EC": 3, "PC": 3}
PARAMS = dict(max_iter=150, max_leaf_nodes=8, learning_rate=0.1, l2_regularization=1.0,
              random_state=0)


def position(measure, beat):
    return measure, round(beat * 960)


def dataset(acorde, dcml_root):
    import numpy as np
    xs, ys, corpora = [], [], []
    with tempfile.TemporaryDirectory() as tmp:
        for case in json.loads(PROTOCOL.read_text())["cases"]:
            if case["split"] != "development":
                continue
            corpus = case["id"].split("/")[0]
            gold = {}
            with open(dcml_root / corpus / case["labels_path"], newline="", encoding="utf-8") as f:
                for row in csv.DictReader(f, delimiter="\t"):
                    kind = CLASS.get((row.get("cadence") or "").split("|")[0])
                    if kind:
                        gold[position(int(row["mc"]) - 1,
                                      float(Fraction(row["mc_onset"]) * 4))] = kind
            stripped = Path(tmp) / "score.mscx"
            stripped.write_text(re.sub(r"\s*<Harmony>.*?</Harmony>", "",
                                       (dcml_root / corpus / case["score_path"]).read_text(
                                           encoding="utf-8"), flags=re.S), encoding="utf-8")
            out = subprocess.check_output([acorde, "analyze-cadences", str(stripped),
                                           "--method", "features"], text=True)
            for line in out.splitlines():
                item = json.loads(line)
                xs.append(item["features"])
                ys.append(gold.get(position(item["measure"], item["beat"]), 0))
                corpora.append(corpus)
    return (np.array(xs, dtype=np.float32), np.array(ys, dtype=np.int8), np.array(corpora))


def export(model, path, features):
    data = bytearray(b"ACM1") + struct.pack("<BHH", 4, features, len(model._predictors))
    data += struct.pack("<4d", *model._baseline_prediction.ravel())
    for round_ in model._predictors:
        for tree in round_:
            data += struct.pack("<B", len(tree.nodes))
            for node in tree.nodes:
                data += struct.pack("<BBdBBf", int(node["is_leaf"]), int(node["feature_idx"]),
                                    float(node["num_threshold"]), int(node["left"]),
                                    int(node["right"]), float(node["value"]))
    path.write_bytes(data)


def main():
    import numpy as np
    from sklearn.ensemble import HistGradientBoostingClassifier
    parser = argparse.ArgumentParser()
    parser.add_argument("acorde")
    parser.add_argument("dcml_root", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--loco", action="store_true")
    args = parser.parse_args()
    x, y, corpora = dataset(args.acorde, args.dcml_root)
    if args.out:
        export(HistGradientBoostingClassifier(**PARAMS).fit(x, y), args.out, x.shape[1])
    if args.loco:
        probabilities = np.zeros((len(y), 4))
        for corpus in np.unique(corpora):
            train = corpora != corpus
            model = HistGradientBoostingClassifier(**PARAMS).fit(x[train], y[train])
            probabilities[~train] = model.predict_proba(x[~train])
        for threshold in (0.15, 0.2, 0.25, 0.3, 0.35):
            kind = probabilities[:, 1:3].argmax(1) + 1
            predicted = np.where(probabilities[:, 1:3].max(1) > threshold, kind, 0)
            gold = int((y > 0).sum())
            found = int((predicted > 0).sum())
            correct = int(((predicted == y) & (y > 0)).sum())
            p, r = correct / max(found, 1), correct / max(gold, 1)
            print(json.dumps({"threshold": threshold, "gold": gold, "predicted": found,
                              "correct": correct, "f1": round(2 * p * r / max(p + r, 1e-9), 4)}))


if __name__ == "__main__":
    main()
