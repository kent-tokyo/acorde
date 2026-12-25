#!/usr/bin/env python3
"""Freeze harmony protocol v3 (2026-12-25) for the second freely licensed model.

Development stays that of v2. The holdout is six corpora no free model has
been trained, tuned or scored on. Cases and hashes come from protocol v1.

Usage: freeze_free_harmony_protocol_v3.py OUT_JSON
"""
import json, sys
from pathlib import Path

from freeze_free_harmony_protocol import DEVELOPMENT, V1

HOLDOUT = ["beethoven_piano_sonatas", "c_schumann_lieder", "couperin_concerts",
           "cpe_bach_keyboard", "jc_bach_sonatas", "schumann_kinderszenen"]


def main():
    v1 = json.loads(V1.read_text())
    cases = []
    for case in v1["cases"]:
        corpus = case["id"].split("/")[0]
        if corpus in DEVELOPMENT or corpus in HOLDOUT:
            cases.append(case | {"split": "holdout" if corpus in HOLDOUT else "development"})
    protocol = {
        "schema_version": 1,
        "task": v1["task"], "source": v1["source"], "inputs": v1["inputs"],
        "scoring": v1["scoring"], "comparator": v1["comparator"],
        "training_data": (
            "PDMX (scores marked public domain or CC0 without a licence conflict), OpenScore "
            "Lieder (CC0) and generated progressions. No DCML labels or scores."),
        "gate": (
            "Scored once with the model frozen, the current default model (free-harmony-v1) and "
            "the new one on the same cases. The new model replaces it only if root and root+type "
            "are both at least 0.02 higher and its file is at most 150 KB. A miss is reported; no "
            "model, setting or scoring change follows on this holdout."),
        "cases": cases,
    }
    Path(sys.argv[1]).write_text(json.dumps(protocol, indent=1, ensure_ascii=False) + "\n")
    for split in ("development", "holdout"):
        print(split, sum(c["split"] == split for c in cases))


if __name__ == "__main__":
    main()
