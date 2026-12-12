#!/usr/bin/env python3
"""Freeze a print holdout candidate before any reserved source is opened.

Usage: freeze_print_holdout.py OUT CHECKOUT SELECTION MUSESCORE [LABEL]
CHECKOUT is a clean worktree with release `print_mxl`, `measured_print` and
`acorde` built. SELECTION's SHA-256 is recorded; the selection must be committed.
"""
import datetime, hashlib, json, pathlib, subprocess, sys

OUT, R, SELECTION, MSCORE = map(pathlib.Path, sys.argv[1:5])
LABEL = sys.argv[5] if len(sys.argv) > 5 else "final holdout candidate"
sha = lambda p: hashlib.sha256(pathlib.Path(p).read_bytes()).hexdigest()
git = lambda *a: subprocess.run(["git", "-C", str(R), *a], capture_output=True, text=True, check=True).stdout

assert OUT.exists() is False, "freeze already exists"
assert git("status", "--porcelain", "--untracked-files=no") == "", "worktree has tracked changes"
assert git("ls-files", "--error-unmatch", str(SELECTION.resolve().relative_to(R.resolve()))), "selection not committed"
files = sorted(git("ls-files", "crates").split()) + ["Cargo.toml", "Cargo.lock"]
metadata = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=R,
                          capture_output=True, text=True, check=True).stdout
target = pathlib.Path(json.loads(metadata)["target_directory"])
artifacts = [target / "release/examples/print_mxl", target / "release/examples/measured_print",
             R / "crates/pdf/tests/fixtures/Tuffy.ttf"]
# The fallback text faces for characters Tuffy lacks, in order: Japanese titles,
# lyrics and instrument names in PDMX (IPAGothic, from v107), then the simplified
# Chinese ones IPAGothic lacks (WenQuanYi Zen Hei, from v112). The evaluator passes
# them to both examples.
FALLBACK_FONTS = [
    (pathlib.Path("/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf"), "fonts-ipafont-gothic"),
    (pathlib.Path("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"), "fonts-wqy-zenhei"),
]
for fallback_font, package in FALLBACK_FONTS:
    assert fallback_font.exists(), f"install {package}"
    artifacts.append(fallback_font)
version = subprocess.run([str(MSCORE), "--version"], capture_output=True, text=True,
                         env={"QT_QPA_PLATFORM": "offscreen", "PATH": "/usr/bin:/bin"}).stdout.strip().splitlines()[-1]
freeze = {
    "classification": f"{LABEL}, frozen before sources are opened",
    "frozen_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
    "source_commit": git("rev-parse", "HEAD").strip(),
    "selection": str(SELECTION),
    "selection_sha256": sha(SELECTION),
    "source_files_sha256": {f: sha(R / f) for f in files},
    "artifacts_sha256": {str(p): sha(p) for p in artifacts},
    "native_cli_audit_tool": {"path": str(target / "release/acorde"), "sha256": sha(target / "release/acorde")},
    "verovio": "6.4.1",
    "staff_space_mm": 1.8,
    "measures_per_system_cap": 64,
    "musescore": {"version": version, "binary": str(MSCORE), "binary_sha256": sha(MSCORE)},
    "holdout_status": "unopened",
}
OUT.write_text(json.dumps(freeze, indent=2) + "\n")
print(OUT, sha(OUT), len(files), "source files")
