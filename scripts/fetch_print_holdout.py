#!/usr/bin/env python3
"""Fetch/verify pinned print sources without parsing scores or rendering the holdout."""

import argparse
import hashlib
import json
import re
import subprocess
from pathlib import Path, PurePosixPath
from urllib.parse import quote

REPOSITORIES = {
    "OpenScore/Lieder", "OpenScore/StringQuartets", "DCMLab/cpe_bach_keyboard",
    "DCMLab/chopin_mazurkas", "DCMLab/schumann_kinderszenen",
    "DCMLab/mozart_piano_sonatas", "DCMLab/beethoven_piano_sonatas",
    "DCMLab/debussy_other_piano_pieces", "DCMLab/grieg_lyric_pieces",
    "DCMLab/tchaikovsky_seasons", "DCMLab/dvorak_silhouettes",
    "DCMLab/bartok_bagatelles", "DCMLab/liszt_pelerinage", "DCMLab/medtner_tales",
    "DCMLab/rachmaninoff_piano", "DCMLab/scarlatti_sonatas",
    "DCMLab/couperin_clavecin", "DCMLab/debussy_suite_bergamasque", "DCMLab/handel_keyboard",
    "DCMLab/jc_bach_sonatas", "DCMLab/poulenc_mouvements_perpetuels", "DCMLab/ravel_piano",
    "DCMLab/wf_bach_sonatas", "DCMLab/bach_en_fr_suites", "DCMLab/debussy_childrens_corner",
    "DCMLab/debussy_estampes", "DCMLab/debussy_images", "DCMLab/debussy_pour_le_piano",
    "DCMLab/debussy_preludes", "DCMLab/frescobaldi_fiori_musicali",
    "DCMLab/debussy_deux_arabesques", "DCMLab/debussy_etudes", "DCMLab/kozeluh_sonatas",
    "DCMLab/schulhoff_suite_dansante_en_jazz", "DCMLab/sweelinck_keyboard",
    "DCMLab/ABC", "DCMLab/corelli", "DCMLab/pleyel_quartets",
    "DCMLab/mendelssohn_quartets", "DCMLab/couperin_concerts",
    "DCMLab/pergolesi_stabat_mater", "DCMLab/kleine_geistliche_konzerte",
    "DCMLab/monteverdi_madrigals", "DCMLab/peri_euridice", "DCMLab/bach_chorales",
    "PDMX",
}
# PDMX (from v103) is a Zenodo record, not a Git repository: a work names its
# member of the pinned mxl.tar.gz, and git_blob_sha1 is the Git blob id of
# that member's bytes.
PDMX_RECORDS = {"zenodo:15571083": "https://zenodo.org/records/15571083/files/{}?download=1"}


def validate_selection(selection):
    works = selection["works"]
    counts = {group: 0 for group in ("piano", "vocal", "chamber", "part")}
    identities = set()
    for work in works:
        if work["group"] not in counts or work["repository"] not in REPOSITORIES:
            raise ValueError("unexpected group or repository")
        path = PurePosixPath(work["path"])
        if path.is_absolute() or ".." in path.parts or path.suffix not in (".mxl", ".mscx"):
            raise ValueError("unsafe source path")
        if not re.fullmatch(r"[A-Za-z0-9_-][A-Za-z0-9._-]*", work["id"]) or ".." in work["id"]:
            raise ValueError("unsafe source id")
        if work["repository"] == "PDMX":
            if (work["revision"] not in PDMX_RECORDS or work.get("archive") != "mxl.tar.gz"
                    or not re.fullmatch(r"[0-9a-f]{32}", work.get("archive_md5", ""))
                    or not re.fullmatch(r"[0-9a-f]{40}", work["git_blob_sha1"])):
                raise ValueError("PDMX source must name the pinned record and archive")
        else:
            for key in ("revision", "git_blob_sha1"):
                if not re.fullmatch(r"[0-9a-f]{40}", work[key]):
                    raise ValueError("source must use a full pinned Git hash")
        identity = (work["repository"], work["work_id"])
        if identity in identities:
            raise ValueError("a work appears more than once")
        identities.add(identity)
        counts[work["group"]] += 1
    # Six inputs per group; piano may have fewer when the reserved keyboard pool
    # runs short (v11: two corpora with MS3 files remain), and parts when the
    # string-quartet pool does (v15: five unseen works remain), but never none.
    # From v102 the OpenScore Lieder songs are nearly used up, and kent chose
    # (2026-12-11) to run the cohort with what remains: every group keeps at
    # least one input.
    vocal_low = selection.get("classification", "").startswith("reserved final v102 ")
    if (set(counts) != {"piano", "vocal", "chamber", "part"}
            or any(not (1 if vocal_low else 6) <= counts[g] <= 6 for g in ("vocal", "chamber"))
            or not 2 <= counts["piano"] <= 6
            or not (1 if vocal_low else 2) <= counts["part"] <= 6):
        raise ValueError(f"expected six inputs per group (piano and part two to six): {counts}")


def pdmx_members(works, output_dir, allow_fetch):
    """Read the selected members of the pinned PDMX archive (PDMX_DIR or a download)."""
    if not works:
        return {}
    import os
    import tarfile
    import tempfile
    record, archive, checksum = works[0]["revision"], works[0]["archive"], works[0]["archive_md5"]
    if any((w["revision"], w["archive"], w["archive_md5"]) != (record, archive, checksum) for w in works):
        raise ValueError("PDMX works must share one archive")
    if all((output_dir / w["group"] / (w["id"] + ".mxl")).exists() for w in works):
        return {}
    path = Path(os.environ.get("PDMX_DIR", tempfile.gettempdir())) / archive
    if not path.exists():
        if not allow_fetch:
            raise FileNotFoundError(path)
        subprocess.run(["curl", "--fail", "--location", "--silent", "--show-error", "-o", str(path),
                        PDMX_RECORDS[record].format(archive)], check=True)
    digest = hashlib.md5()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    if digest.hexdigest() != checksum:
        raise ValueError("PDMX archive differs from its pinned checksum")
    wanted, found = {w["path"] for w in works}, {}
    with tarfile.open(path, "r:gz") as members:
        for member in members:
            name = member.name.removeprefix("./")
            if member.isfile() and name in wanted:
                found[name] = members.extractfile(member).read()
    return found


def fetch(selection_path, output_dir, allow_fetch=False):
    data = selection_path.read_bytes()
    selection = json.loads(data)
    validate_selection(selection)
    records = []
    pdmx = pdmx_members([w for w in selection["works"] if w["repository"] == "PDMX"], output_dir, allow_fetch)
    for work in selection["works"]:
        target = output_dir / work["group"] / (work["id"] + Path(work["path"]).suffix)
        if target.is_symlink():
            raise ValueError(f"source target is a symlink: {target}")
        url = (f"https://raw.githubusercontent.com/{work['repository']}/{work['revision']}/"
               + quote(work["path"]))
        if work["repository"] == "PDMX":
            url = PDMX_RECORDS[work["revision"]].format(work["archive"]) + "#" + quote(work["path"])
        if target.exists():
            content = target.read_bytes()
        elif work["repository"] == "PDMX":
            content = pdmx[work["path"]]
        elif allow_fetch:
            response = subprocess.run(
                ["curl", "--fail", "--location", "--silent", "--show-error",
                 "--max-time", "60", "--max-filesize", "16777216", url],
                capture_output=True, check=True)
            content = response.stdout
        else:
            raise FileNotFoundError(target)
        blob = hashlib.sha1(f"blob {len(content)}\0".encode() + content).hexdigest()
        if blob != work["git_blob_sha1"] or len(content) != work["bytes"]:
            raise ValueError(f"source hash or length mismatch: {target}")
        target.parent.mkdir(parents=True, exist_ok=True)
        if not target.exists():
            target.write_bytes(content)
        records.append({"group": work["group"], "id": work["id"], "source_url": url,
                        "license": work["license"], "git_blob_sha1": blob,
                        "sha256": hashlib.sha256(content).hexdigest(), "bytes": len(content),
                        "local_path": str(target.relative_to(output_dir))})
        print(f"verified {work['group']}/{work['id']} ({len(content)} bytes)", flush=True)
    return {"schema_version": 1, "selection_sha256": hashlib.sha256(data).hexdigest(),
            "source_contents_inspected": False, "renders_inspected": False, "files": records}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("selection", type=Path)
    parser.add_argument("output_dir", type=Path)
    parser.add_argument("record", type=Path)
    parser.add_argument("--fetch", action="store_true", help="allow downloading absent files")
    args = parser.parse_args()
    result = fetch(args.selection, args.output_dir, args.fetch)
    args.record.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")


if __name__ == "__main__":
    main()
