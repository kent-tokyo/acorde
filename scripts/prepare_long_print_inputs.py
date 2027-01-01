#!/usr/bin/env python3
"""Fetch the retired v114 print cohort and write one plain MusicXML file per input.

The 24 long scores are used for speed and memory only; they are no longer a holdout.
MSCX sources are exported with MuseScore (3.2.3 on Linux, run under xvfb-run when it is
installed), a "part" input keeps the selected part, and MXL is unpacked.

    python3 -B scripts/prepare_long_print_inputs.py WORK --musescore /path/to/mscore

PDMX_DIR may hold a downloaded `mxl.tar.gz` (1.9 GB); otherwise it is downloaded.
"""

import argparse
import copy
import json
import shutil
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path

from compare_print_corpus import source_root
from fetch_print_holdout import fetch
from prepare_print_holdout import repair_nameless_brackets

SELECTION = Path(__file__).resolve().parents[1] / "benchmarks/print/parity-holdout-selection-v114.json"


def keep_part(root: ET.Element, work: dict) -> ET.Element:
    parts = root.findall("part")
    index = work.get("part_index", int(work["selection_rank"][:8], 16) % len(parts))
    root = copy.deepcopy(root)
    kept = root.findall("part")[index].get("id")
    for i, part in enumerate(list(root.findall("part"))):
        if i != index:
            root.remove(part)
    part_list = root.find("part-list")
    for entry in list(part_list):
        if entry.tag == "part-group" or (entry.tag == "score-part" and entry.get("id") != kept):
            part_list.remove(entry)
    return root


def prepare(work_dir: Path, musescore: Path) -> list[Path]:
    sources, out = work_dir / "sources", work_dir / "inputs"
    out.mkdir(parents=True, exist_ok=True)
    fetch(SELECTION, sources, allow_fetch=True)
    wrapper = [shutil.which("xvfb-run"), "-a"] if shutil.which("xvfb-run") else []
    written = []
    for work in json.loads(SELECTION.read_text())["works"]:
        source = sources / work["group"] / (work["id"] + Path(work["path"]).suffix)
        target = out / f"{work['group']}-{work['id']}.musicxml"
        if source.suffix == ".mscx":
            target.unlink(missing_ok=True)
            subprocess.run([*wrapper, str(musescore), "-f", "-o", str(target), str(source)],
                           capture_output=True, timeout=180)
            if not target.is_file():
                raise RuntimeError(f"MuseScore did not export {source}")
            repair_nameless_brackets(target)
            root = source_root(target)
        else:
            root = source_root(source)
        if work["group"] == "part":
            root = keep_part(root, work)
        ET.ElementTree(root).write(target, encoding="utf-8", xml_declaration=True)
        written.append(target)
    return written


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("work_dir", type=Path)
    parser.add_argument("--musescore", type=Path, required=True)
    args = parser.parse_args()
    print(f"wrote {len(prepare(args.work_dir.resolve(), args.musescore.resolve()))} inputs")


if __name__ == "__main__":
    main()
