#!/usr/bin/env python3
"""Freeze DCML cadence protocol v3 (2026-12-11).

Development: the nine corpora of protocol v2 (its holdout was scored and is
spent) plus Mozart's piano sonatas (used for cadence development before).
Holdout: Medtner's Forgotten Tales, W. F. Bach's sonatas, Clara Schumann's
lieder, Couperin's Pieces de clavecin and Rachmaninoff's piano pieces,
chosen by corpus on 2026-12-11 before any cadence rule change; only the
aggregate cadence-label count per corpus was looked at.

Usage: freeze_dcml_cadence_protocol_v3.py DCML_ROOT OUT_JSON
DCML_ROOT holds one clone per corpus at the commit recorded below.
"""
import hashlib, json, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
V2 = ROOT / "docs/archive/analysis-dcml-cadence-protocol-v2.json"
NEW = {
    "mozart_piano_sonatas": ("development", "5337257a5318711e6302cfe85c3f1a6ade3c6271"),
    "medtner_tales": ("holdout", "1d2e58ba8d329463829e45e75900af43be4256bf"),
    "wf_bach_sonatas": ("holdout", "379e50dd389dbdbcf77f5eb88ecac7841c7ed0e4"),
    "c_schumann_lieder": ("holdout", "9ed9255559c670a79a76bc1b21a911b16efe492d"),
    "couperin_clavecin": ("holdout", "3bd00fc56d3473b26f1bea5fe50d1a1f2458c462"),
    "rachmaninoff_piano": ("holdout", "a73f3246a764215863000357c81309b210a43f15"),
}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    root, out = Path(sys.argv[1]), Path(sys.argv[2])
    v2 = json.loads(V2.read_text())
    sources = dict(v2["sources"])
    cases = [dict(case, split="development") for case in v2["cases"]]
    for corpus, (split, commit) in NEW.items():
        head = subprocess.check_output(["git", "-C", str(root / corpus), "rev-parse", "HEAD"],
                                       text=True).strip()
        if head != commit:
            sys.exit(f"{corpus}: clone is at {head}, protocol needs {commit}")
        sources[corpus] = {"url": f"https://github.com/DCMLab/{corpus}", "commit": commit,
                           "license": "CC BY-NC-SA 4.0 (data not redistributed here)"}
        for score in sorted((root / corpus / "MS3").glob("*.mscx")):
            labels = root / corpus / "harmonies" / f"{score.stem}.harmonies.tsv"
            if not labels.exists():
                continue
            cases.append({"id": f"{corpus}/{score.stem}", "split": split,
                          "score_path": f"MS3/{score.name}", "score_sha256": sha(score),
                          "labels_path": f"harmonies/{labels.name}", "labels_sha256": sha(labels)})
    protocol = {
        "schema_version": 1,
        "task": v2["task"],
        "sources": sources,
        "selection": (
            "Every MS3 score with a harmonies TSV. Development: the nine corpora of protocol v2 "
            "(its holdout was scored and is spent) and Mozart's piano sonatas. Holdout: Medtner, "
            "W. F. Bach, Clara Schumann lieder, Couperin clavecin and Rachmaninoff piano, chosen "
            "by corpus on 2026-12-11 before any v3 rule change; only aggregate cadence-label "
            "counts per corpus were looked at, no holdout label positions were read."),
        "inputs": v2["inputs"],
        "scoring": v2["scoring"],
        "gate": (
            "The holdout is scored once with the candidate frozen before it is opened. The "
            "candidate is reported as an improvement only if its overall F1 and its overall "
            "recall on the holdout both exceed those of the v2 phrase rule run on the same "
            "inputs; per-class recall and the music21 recipe-v1 baseline are reported alongside."),
        "cases": cases,
    }
    out.write_text(json.dumps(protocol, indent=1, ensure_ascii=False) + "\n")
    print(len(cases), "cases;", sum(c["split"] == "holdout" for c in cases), "holdout")


if __name__ == "__main__":
    main()
