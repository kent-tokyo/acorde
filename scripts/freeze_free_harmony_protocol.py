#!/usr/bin/env python3
"""Freeze harmony protocol v2 (2026-12-25) for the freely licensed model.

The model trains on no DCML data, so DCML serves only to choose settings
(development) and to score once (holdout). Every case is taken from protocol
v1 with its hashes; the holdout corpora were not used to choose anything about
this model. The holdout of v1, already scored, is listed as `reference`.

Usage: freeze_free_harmony_protocol.py OUT_JSON
"""
import json, sys
from pathlib import Path

V1 = Path(__file__).resolve().parents[1] / "docs/archive/analysis-dcml-harmony-protocol-v1.json"
DEVELOPMENT = ["corelli", "grieg_lyric_pieces", "monteverdi_madrigals", "mozart_piano_sonatas",
               "scarlatti_sonatas", "schubert_winterreise"]
HOLDOUT = ["ABC", "chopin_mazurkas", "dvorak_silhouettes", "handel_keyboard",
           "tchaikovsky_seasons"]


def main():
    v1 = json.loads(V1.read_text())
    cases = []
    for case in v1["cases"]:
        corpus = case["id"].split("/")[0]
        split = ("development" if corpus in DEVELOPMENT else
                 "holdout" if corpus in HOLDOUT else
                 "reference" if case["split"] == "holdout" else None)
        if split:
            cases.append(case | {"split": split})
    protocol = {
        "schema_version": 1,
        "task": v1["task"], "source": v1["source"], "inputs": v1["inputs"],
        "scoring": v1["scoring"], "comparator": v1["comparator"],
        "training_data": (
            "PDMX (Zenodo record 15571083, scores marked public domain or CC0 without a licence "
            "conflict) and generated progressions. No DCML labels or scores."),
        "gate": (
            "Scored once with the model frozen. Targets on the holdout: root >= 0.68, root+type "
            ">= 0.58, key not below `analyze-local-keys --method regions`, every measure above "
            "music21's, and at most 150 KB added to the default WASM build. A missed target is "
            "reported as missed; no model, setting or scoring change follows on this holdout."),
        "cases": cases,
    }
    Path(sys.argv[1]).write_text(json.dumps(protocol, indent=1, ensure_ascii=False) + "\n")
    for split in ("development", "holdout", "reference"):
        print(split, sum(c["split"] == split for c in cases))


if __name__ == "__main__":
    main()
