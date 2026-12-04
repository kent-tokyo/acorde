#!/usr/bin/env python3
"""Prepare shared MusicXML independently of Acorde after a candidate freeze.

Usage: prepare_print_holdout.py SELECTION SOURCES FREEZE OUT MUSESCORE
The source hash/Git-blob inventory is verified before any score is parsed.
MuseScore exports MSCX (4.7.5 on macOS for v3, 3.2.3 on Linux for v4) and,
for v3, extracted parts. A known macOS teardown crash is recorded, never treated
as a clean exporter exit or a fidelity pass. With PRINT_HOLDOUT_PARTS=xml, a part
is the selected <part> of the source MusicXML with the others removed, and with
PRINT_BREAKS=stripped encoded system and page breaks are removed (both v4).
"""
import base64
import collections
import copy
import datetime
import hashlib
import json
import pathlib
import subprocess
import sys
import os
import platform
import re
import xml.etree.ElementTree as ET

from audit_print_musicxml import xml_events
from compare_print_corpus import source_root, strip_print_breaks, ROOT
from fetch_print_holdout import validate_selection


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def musescore(binary):
    if platform.system() == "Darwin":
        return ["arch", "-arm64", str(binary)]
    # MuseScore 3.2.3 refuses files saved by later 3.x releases unless forced.
    force = ["-f"] if os.environ.get("PRINT_HOLDOUT_MSCORE_FORCE") == "1" else []
    return [str(binary), *force]


def run_export(command, output, log):
    if output.exists():
        raise ValueError(f"refusing to reuse exporter output: {output}")
    result = subprocess.run(command, capture_output=True, timeout=180,
                            env={**os.environ, "QT_QPA_PLATFORM": "offscreen"})
    log.write_bytes(result.stdout + result.stderr)
    exists = output.is_file() and output.stat().st_size > 0
    known_teardown = result.returncode in (-6, 134) and b"mutex lock failed: Invalid argument" in result.stderr
    if not exists or (result.returncode != 0 and not known_teardown):
        raise RuntimeError(f"export failed ({result.returncode}); see {log.name}")
    return {"command": command, "exit_code": result.returncode,
            "known_teardown_crash": known_teardown, "log": log.name,
            "log_sha256": sha(log), "output_sha256": sha(output),
            "fidelity": "not established by successful output parsing"}


# MuseScore 3.2.3 exports a bracket (non-arpeggiate) on a chord of three or
# more notes as "bottom" on the lowest note, "top" on the highest, and an
# element with no name on each middle note, which is not well-formed XML.
# MusicXML has no middle value, so the nameless element is dropped (v32).
# A bracket the source moved by hand also carries relative-x and relative-y (v59).
NAMELESS_BRACKET = re.compile(
    rb'^[ \t]*< default-x="-?[0-9.]+" default-y="-?[0-9.]+"'
    rb'(?: relative-x="-?[0-9.]+")?(?: relative-y="-?[0-9.]+")?/>\r?\n', re.M)


def repair_nameless_brackets(path):
    data = path.read_bytes()
    repaired, count = NAMELESS_BRACKET.subn(b"", data)
    if count:
        path.write_bytes(repaired)
    return count


def selected_events(root, index):
    selected = copy.deepcopy(root)
    for i, part in enumerate(list(selected.findall("part"))):
        if i != index:
            selected.remove(part)
    # MuseScore may renumber source voice IDs while preserving their lanes.
    return xml_events(selected)


def main():
    selection_path, sources, freeze_path, out, mscore = map(pathlib.Path, sys.argv[1:])
    selection = json.loads(selection_path.read_text())
    validate_selection(selection)
    freeze = json.loads(freeze_path.read_text())
    if freeze["selection_sha256"] != sha(selection_path):
        raise ValueError("selection changed since candidate freeze")
    for relative, digest in freeze["source_files_sha256"].items():
        if sha(ROOT / relative) != digest:
            raise ValueError(f"candidate source changed: {relative}")
    paths = []
    for work in selection["works"]:
        source = sources / work["group"] / (work["id"] + pathlib.Path(work["path"]).suffix)
        data = source.read_bytes()
        blob = hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest()
        if len(data) != work["bytes"] or blob != work["git_blob_sha1"]:
            raise ValueError(f"source identity mismatch: {source}")
        paths.append(source)
    out.mkdir(parents=True, exist_ok=True)
    report = {"classification": "reserved source preparation; no quality pass",
              "freeze_sha256": sha(freeze_path), "musescore_binary_sha256": sha(mscore),
              "opened_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(), "rows": []}
    for work, source in zip(selection["works"], paths):
        name = work["group"] + "-" + work["id"]
        row = {"score": name, "group": work["group"], "id": work["id"],
               "source_sha256": sha(source), "source": str(source), "exports": []}
        shared = out / (name + ".musicxml")
        try:
            if work["group"] == "part" and os.environ.get("PRINT_HOLDOUT_PARTS") == "xml":
                if source.suffix == ".mscx":
                    # An MS3 quartet (v16) is exported whole first; the part is
                    # then cut from that MusicXML like any other.
                    full = out / (name + "-full.musicxml")
                    row["exports"].append(run_export([*musescore(mscore), "-o", str(full), str(source)],
                        full, out / (name + "-full.log")))
                    row["dropped_nameless_bracket_elements"] = repair_nameless_brackets(full)
                    root = source_root(full)
                else:
                    root = source_root(source)
                # From v18 a selection cannot know a source's part count from
                # metadata, so it gives no index and the part is the rank's
                # first eight hex digits modulo the exported part count.
                index = work["part_index"] if "part_index" in work else \
                    int(work["selection_rank"][:8], 16) % len(root.findall("part"))
                if index >= len(root.findall("part")):
                    raise ValueError("part index past the source's parts")
                prepared = copy.deepcopy(root)
                kept = prepared.findall("part")[index].get("id")
                for i, part in enumerate(list(prepared.findall("part"))):
                    if i != index:
                        prepared.remove(part)
                part_list = prepared.find("part-list")
                for entry in list(part_list):
                    if entry.tag == "score-part" and entry.get("id") != kept:
                        part_list.remove(entry)
                    elif entry.tag == "part-group":
                        part_list.remove(entry)
                ET.indent(prepared)
                ET.ElementTree(prepared).write(shared, encoding="utf-8", xml_declaration=True)
                row["part_index"] = index
                row["part_name"] = part_list.find("score-part/part-name").text
                expected = selected_events(root, index)
                actual = xml_events(source_root(shared))
                if expected != actual:
                    raise ValueError("part extraction changed events")
                row["pitched_event_audit"] = {"source": sum(expected.values()), "prepared": sum(actual.values()),
                    "missing": [], "extra": []}
            elif work["group"] == "part":
                parts_json = out / (name + "-parts.json")
                row["exports"].append(run_export([*musescore(mscore), "--score-parts",
                    "-o", str(parts_json), str(source)], parts_json, out / (name + "-parts.log")))
                parts = json.loads(parts_json.read_text())
                index = work["part_index"] if "part_index" in work else \
                    int(work["selection_rank"][:8], 16) % len(parts["parts"])
                if len(parts["parts"]) != len(source_root(source).findall("part")):
                    raise ValueError("exported part inventory differs from source")
                row["part_index"] = index
                row["part_name"] = parts["parts"][index]
                part_mscz = out / (name + ".mscz")
                part_mscz.write_bytes(base64.b64decode(parts["partsBin"][index], validate=True))
                row["exports"].append(run_export([*musescore(mscore), "-o", str(shared), str(part_mscz)],
                    shared, out / (name + "-musicxml.log")))
                row["dropped_nameless_bracket_elements"] = repair_nameless_brackets(shared)
                prepared = source_root(shared)
                expected = selected_events(source_root(source), index)
                actual = xml_events(prepared)
                row["pitched_event_audit"] = {"source": sum(expected.values()), "prepared": sum(actual.values()),
                    "missing": [{"event": e, "count": n} for e, n in (expected-actual).items()],
                    "extra": [{"event": e, "count": n} for e, n in (actual-expected).items()]}
            elif source.suffix == ".mscx":
                row["exports"].append(run_export([*musescore(mscore), "-o", str(shared), str(source)],
                    shared, out / (name + "-musicxml.log")))
                row["dropped_nameless_bracket_elements"] = repair_nameless_brackets(shared)
                prepared = source_root(shared)
                original = ET.parse(source).getroot()
                # This coarse inventory detects lost/added notes, not duration,
                # voice, spelling, expression, or geometry fidelity.
                pitches = collections.Counter(n.text for n in original.findall("./Score/Staff/Measure/voice/Chord/Note/pitch"))
                row["mscx_midi_pitch_inventory"] = dict(pitches)
                row["prepared_pitched_events"] = sum(xml_events(prepared).values())
            else:
                prepared = source_root(source)
                ET.indent(prepared)
                ET.ElementTree(prepared).write(shared, encoding="utf-8", xml_declaration=True)
                if xml_events(source_root(source)) != xml_events(source_root(shared)):
                    raise ValueError("MXL unpacking changed events")
            if prepared.tag != "score-partwise" or not prepared.findall("part"):
                raise ValueError("expected nonempty partwise MusicXML")
            if os.environ.get("PRINT_BREAKS") == "stripped":
                # Verovio's default layout ignores encoded breaks; remove them
                # from the one shared input so both engines choose their own.
                prepared = source_root(shared)
                row["removed_print_breaks"] = strip_print_breaks(prepared)
                ET.ElementTree(prepared).write(shared, encoding="utf-8", xml_declaration=True)
            row.update(status="prepared", shared_input=str(shared), shared_input_sha256=sha(shared),
                       parts=len(prepared.findall("part")),
                       measures=[len(p.findall("measure")) for p in prepared.findall("part")])
        except Exception as error:
            row.update(status="failed", error=str(error))
        report["rows"].append(row)
        (out / "preparation.json").write_text(json.dumps(report, indent=2) + "\n")
        print(name, row["status"], flush=True)


if __name__ == "__main__":
    main()
