#!/usr/bin/env python3
"""Evaluate every prepared reserved input, retaining both engine failures.

Usage: evaluate_print_holdout.py PREPARATION FREEZE OUTPUT_DIR
Uses pinned artifacts from the freeze. Outputs are screening evidence, not an
automatic visual or source-fidelity pass. No downloads or source modifications.
"""
import collections
import hashlib
import json
import os
import pathlib
import re
import sys

import compare_print_corpus as c
from audit_print_musicxml import xml_events, score_events

# Acorde chooses how many measures fit a system from the paper width, as Verovio
# does: the cap only bounds print_mxl's search and no system reaches it (from v73;
# v1-v72 held Acorde to 8 measures per system while Verovio had no cap).
MEASURES_PER_SYSTEM = 64


def sha(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def save_json(path, value):
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, indent=2) + "\n")
    temporary.replace(path)


def main():
    preparation_path, freeze_path, output = map(pathlib.Path, sys.argv[1:])
    preparation = json.loads(preparation_path.read_text())
    freeze = json.loads(freeze_path.read_text())
    if preparation["freeze_sha256"] != sha(freeze_path):
        raise ValueError("candidate freeze differs from source preparation")
    for path, digest in freeze["artifacts_sha256"].items():
        if sha(path) != digest:
            raise ValueError(f"frozen artifact changed: {path}")
    artifact = lambda suffix: next(path for path in freeze["artifacts_sha256"] if path.endswith(suffix))
    printer = artifact("/examples/print_mxl")
    native = artifact("/examples/measured_print")
    font = artifact("/fixtures/Tuffy.ttf")
    # Freezes from v107 record fallback faces for text Tuffy cannot set (from v112
    # a second one for simplified Chinese), passed in the order they were frozen.
    fallbacks = [p for p in freeze["artifacts_sha256"] if p.endswith(("/ipag.ttf", "/wqy-zenhei.ttc"))]
    fonts_env = dict(os.environ, ACORDE_PRINT_FALLBACK_FONTS=os.pathsep.join(fallbacks)) if fallbacks else None
    audit_cli = freeze["native_cli_audit_tool"]["path"]
    if sha(audit_cli) != freeze["native_cli_audit_tool"]["sha256"]:
        raise ValueError("audit CLI changed")
    output = output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    records = []
    for prepared in preparation["rows"]:
        name = prepared["score"]
        row = {"score": name, "group": prepared["group"], "review": "pending",
               "freeze_sha256": sha(freeze_path), "preparation_status": prepared["status"],
               "evaluation_harness_sha256": sha(__file__),
               "measurement_harness_sha256": sha(c.__file__)}
        if prepared["status"] != "prepared":
            row.update(status="failed", stage="source-preparation", error=prepared.get("error"))
        else:
            source = pathlib.Path(prepared["shared_input"])
            if sha(source) != prepared["shared_input_sha256"]:
                raise ValueError(f"prepared input changed: {source}")
            row.update(source=str(source), shared_input_sha256=sha(source),
                       measures_per_system=MEASURES_PER_SYSTEM, acorde_print_strategy="measured", verovio_version="6.4.1")
            row["source_marks"] = c.expected_marks(c.source_root(source))
            try:
                report = json.loads(c.run(audit_cli, "report", source).stdout)
                expected, actual = xml_events(c.source_root(source)), score_events(report["score"])
                row["pitched_event_audit"] = {"source": sum(expected.values()), "imported": sum(actual.values()),
                    "missing": [{"event": k, "count": v} for k, v in (expected-actual).items()],
                    "extra": [{"event": k, "count": v} for k, v in (actual-expected).items()]}
                row["import_diagnostics"] = dict(collections.Counter(x["code"] for x in report["diagnostics"]))
            except Exception as error:
                row["import_error"] = str(error)
            for engine in ("acorde", "verovio"):
                try:
                    if engine == "acorde":
                        log = c.run(printer, source, font, output / f"{name}-acorde.pdf", str(MEASURES_PER_SYSTEM), "measured",
                                    env=fonts_env).stderr
                        (output / f"{name}-acorde.log").write_text(log)
                        c.run(native, source, font, output / f"{name}-native.json", env=fonts_env)
                    else:
                        result = c.run("node", c.ROOT / "scripts/export_verovio_pages.mjs", c.VEROVIO_NPM_PREFIX,
                                       source, output / f"{name}-verovio", "6.4.1")
                        (output / f"{name}-verovio.log").write_text(result.stderr)
                    svgs = sorted(output.glob(f"{name}-{engine}*.svg"), key=lambda p: int(p.stem.rsplit("-", 1)[1]))
                    measurement = c.measure(svgs, c.SELECTORS[engine], output / f"{name}-{engine}.html")
                    if engine == "acorde":
                        measurement["systems"] = sum(len(re.findall(r"\(\[", line)) for line in log.splitlines() if line.startswith("page "))
                        measurement["pdf_sha256"] = sha(output / f"{name}-acorde.pdf")
                        measurement["native_json_sha256"] = sha(output / f"{name}-native.json")
                    measurement["status"] = "rendered"
                    measurement["svg_sha256"] = {p.name: sha(p) for p in svgs}
                    row[engine] = measurement
                except Exception as error:
                    row[engine] = {"status": "failed", "error": str(error), "stderr": getattr(error, "stderr", None)}
            row["status"] = "rendered" if all(row[e]["status"] == "rendered" for e in ("acorde", "verovio")) else "failed"
        records.append(row)
        save_json(output / f"{name}-result.json", row)
        save_json(output / "evaluation.json", records)
        print(name, row["status"], flush=True)


if __name__ == "__main__":
    main()
