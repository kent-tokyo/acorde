#!/usr/bin/env python3
"""Cut Bravura Text down to what measured print sets with its music face.

The full font is 3.0 MB, most of it Latin letters and staff-position ligatures. `TextFont`
only hands the music face the code points below, so the rest never reaches the output.

    pip install fonttools==4.69.1
    python3 scripts/subset_music_font.py BravuraText.otf

The input is the upstream file named in `fonts/bravura-text/source.json`. A modified font may
not keep the reserved name "Bravura" (SIL OFL 1.1), so the result is "Acorde Music Text".
"""

import hashlib
import json
import pathlib
import sys

from fontTools import subset
from fontTools.ttLib import TTFont

DIRECTORY = pathlib.Path(__file__).parent.parent / "crates/render-svg/fonts/bravura-text"
OUTPUT = DIRECTORY / "AcordeMusicText.otf"
# The ranges of `TextFont::print_runs`, the space and the Unicode notes (U+2669-266C). U+EB90-EB9F (raise a glyph to a staff
# position) are left out: their ligatures are 2 MB and score text does not use them.
UNICODES = "U+0020,U+E000-EB8F,U+EBA0-F8FF,U+1D100-1D1FF,U+2669-266F"
NAME = "Acorde Music Text"


def main(source: str) -> None:
    record = json.loads((DIRECTORY / "source.json").read_text())
    expected = record["files"][0]["sha256"]
    if hashlib.sha256(pathlib.Path(source).read_bytes()).hexdigest() != expected:
        sys.exit("input is not the Bravura Text recorded in source.json")
    options = subset.Options(layout_features=["*"], hinting=False, recalc_timestamp=False)
    font = TTFont(source, recalcTimestamp=False)
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=subset.parse_unicodes(UNICODES))
    subsetter.subset(font)
    for entry in font["name"].names:
        if entry.nameID in (1, 3, 4, 16, 18, 21):
            entry.string = NAME
        elif entry.nameID == 6:
            entry.string = NAME.replace(" ", "")
    cff = font["CFF "].cff
    cff.fontNames = [NAME.replace(" ", "")]
    top = cff.topDictIndex[0]
    for key in ("FullName", "FamilyName"):
        if key in top.rawDict or hasattr(top, key):
            setattr(top, key, NAME)
    font.save(OUTPUT)
    record["modified"] = True
    record["subset"] = {
        "file": OUTPUT.name,
        "script": "scripts/subset_music_font.py",
        "sha256": hashlib.sha256(OUTPUT.read_bytes()).hexdigest(),
        "bytes": OUTPUT.stat().st_size,
    }
    (DIRECTORY / "source.json").write_text(json.dumps(record, indent=2) + "\n")


if __name__ == "__main__":
    main(sys.argv[1])
