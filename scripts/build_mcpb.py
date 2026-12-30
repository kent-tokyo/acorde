#!/usr/bin/env python3
"""Pack the released CLI archives into one MCP bundle and write its registry entry.

Reads the five `acorde-<tag>-<target>` archives of a GitHub Release, checks each against its
`.sha256` file, and writes `acorde-<tag>.mcpb` (every platform in one file) and `server.json`
for the MCP Registry. `mcp/manifest.json` and `mcp/server.json` are the templates; version, URL
and hash are filled in here. The same archives always give the same bytes.

    python3 -B scripts/build_mcpb.py --tag v3.7.0 --archives DIR --out DIR
"""

from __future__ import annotations

import argparse
import hashlib
import json
import tarfile
import zipfile
from pathlib import Path

TARGETS = {
    "aarch64-apple-darwin": "tar.gz",
    "x86_64-apple-darwin": "tar.gz",
    "aarch64-unknown-linux-musl": "tar.gz",
    "x86_64-unknown-linux-musl": "tar.gz",
    "x86_64-pc-windows-msvc": "zip",
}
NOTICES = ("LICENSE-MIT", "LICENSE-APACHE", "LICENSE-LELAND-OFL", "ATTRIBUTION-REEDS.md")
RELEASES = "https://github.com/kent-tokyo/acorde/releases/download"


def read_archive(path: Path, names: list[str]) -> dict[str, bytes]:
    """Return the named files of a release archive after checking its published hash."""
    expected = Path(f"{path}.sha256").read_text(encoding="utf-8").split()[0]
    if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
        raise SystemExit(f"{path.name}: SHA-256 does not match {path.name}.sha256")
    folder = path.name.removesuffix(".tar.gz").removesuffix(".zip")
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            return {name: archive.read(f"{folder}/{name}") for name in names}
    with tarfile.open(path) as archive:
        return {name: archive.extractfile(f"{folder}/{name}").read() for name in names}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--tag", required=True)
    parser.add_argument("--archives", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    templates = Path(__file__).resolve().parent.parent / "mcp"
    version = args.tag.removeprefix("v")

    manifest = json.loads((templates / "manifest.json").read_text(encoding="utf-8"))
    manifest["version"] = version
    # Path in the bundle -> (contents, executable).
    files = {
        "manifest.json": (json.dumps(manifest, indent=2).encode() + b"\n", False),
        "server/launch.sh": ((templates / "launch.sh").read_bytes(), True),
    }
    for target, extension in TARGETS.items():
        exe = "acorde.exe" if "windows" in target else "acorde"
        archive = args.archives / f"acorde-{args.tag}-{target}.{extension}"
        contents = read_archive(archive, [exe, *NOTICES])
        files[f"server/acorde-{target}{Path(exe).suffix}"] = (contents[exe], True)
        files.update({name: (contents[name], False) for name in NOTICES})

    args.out.mkdir(parents=True, exist_ok=True)
    bundle = args.out / f"acorde-{args.tag}.mcpb"
    with zipfile.ZipFile(bundle, "w") as output:
        for name, (data, executable) in sorted(files.items()):
            info = zipfile.ZipInfo(name)  # fixed 1980 timestamp
            info.create_system = 3
            info.external_attr = (0o100755 if executable else 0o100644) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            output.writestr(info, data, compresslevel=9)

    server = json.loads((templates / "server.json").read_text(encoding="utf-8"))
    server["version"] = version
    server["packages"] = [
        {
            "registryType": "mcpb",
            "identifier": f"{RELEASES}/{args.tag}/{bundle.name}",
            "fileSha256": hashlib.sha256(bundle.read_bytes()).hexdigest(),
            "transport": {"type": "stdio"},
        }
    ]
    (args.out / "server.json").write_text(json.dumps(server, indent=2) + "\n", encoding="utf-8")
    print(f"{bundle} {bundle.stat().st_size} bytes")


if __name__ == "__main__":
    main()
