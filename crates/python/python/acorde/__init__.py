"""acorde: parse, render, convert and analyze music scores.

Python bindings for the Rust library `acorde <https://github.com/kent-tokyo/acorde>`_.
Install with ``pip install acorde-py``; import as ``acorde``.

>>> import acorde
>>> score = acorde.Score.from_abc("X:1\\nT:Scale\\nM:4/4\\nL:1/4\\nK:C\\nCDEF|GABc|]\\n")
>>> svg = score.render_svg()
>>> score.to_musicxml()[:5]
'<?xml'
"""

from __future__ import annotations

import os
from pathlib import Path
from typing import Union

from ._acorde import (
    AcordeError,
    Score,
    __version__,
    _read_bytes,
    realize_roman_numeral,
    scale_pitches,
)

__all__ = [
    "AcordeError",
    "Score",
    "__version__",
    "load",
    "realize_roman_numeral",
    "save",
    "scale_pitches",
]

PathLike = Union[str, "os.PathLike[str]"]

_TEXT_READERS = {
    ".abc": Score.from_abc,
    ".musicxml": Score.from_musicxml,
    ".xml": Score.from_musicxml,
    ".mscx": Score.from_mscx,
    ".mei": Score.from_mei,
    ".krn": Score.from_kern,
    ".mnx": Score.from_mnx,
    ".pae": Score.from_pae,
    ".json": Score.from_json,
}
_BINARY_READERS = {
    ".mxl": Score.from_mxl,
    ".bww": Score.from_bww,
    ".capx": Score.from_capx,
    ".md": Score.from_musedata,
    ".musedata": Score.from_musedata,
    ".nwctxt": Score.from_nwctxt,
    ".mid": Score.from_midi,
    ".midi": Score.from_midi,
    ".mscz": Score.from_mscz,
    ".gp": Score.from_gp,
    ".gpx": Score.from_gp,
    ".gp3": Score.from_gp,
    ".gp4": Score.from_gp,
    ".gp5": Score.from_gp,
}


def _decode_text(data: bytes) -> str:
    # UTF-16 MusicXML (with BOM) is common from older notation programs.
    if data.startswith((b"\xff\xfe", b"\xfe\xff")):
        return data.decode("utf-16")
    return data.decode("utf-8-sig")


def load(path: PathLike) -> Score:
    """Read a score file, choosing the format from its extension.

    Supported: ``.musicxml``/``.xml``, ``.mxl``, ``.mid``/``.midi``, ``.abc``, ``.mscz``,
    ``.mscx``, ``.mei``, ``.gp``/``.gpx``/``.gp3``/``.gp4``/``.gp5``, ``.krn``, ``.pae``, ``.mnx``,
    ``.capx``, ``.nwctxt``, ``.md``/``.musedata``, ``.bww``,
    ``.json`` (acorde's score model).
    """
    path = Path(path)
    ext = path.suffix.lower()
    if ext in _BINARY_READERS:
        return _BINARY_READERS[ext](_read_bytes(path))
    if ext in _TEXT_READERS:
        return _TEXT_READERS[ext](_decode_text(_read_bytes(path)))
    raise ValueError(f"unsupported score file extension: {path.suffix or path.name}")


def save(score: Score, path: PathLike, **options: object) -> None:
    """Write ``score`` to ``path``, choosing the format from its extension.

    Supported: ``.svg`` (``options`` are passed to :meth:`Score.render_svg`),
    ``.musicxml``/``.xml``, ``.mid``/``.midi``, ``.abc``, ``.mscz``, ``.mscx``, ``.mei``,
    ``.mxl``, ``.ly`` (LilyPond), ``.krn``, ``.mnx``, ``.json``.
    """
    path = Path(path)
    ext = path.suffix.lower()
    if ext == ".svg":
        path.write_text(score.render_svg(options or None), encoding="utf-8")
        return
    text_writers = {
        ".musicxml": score.to_musicxml,
        ".xml": score.to_musicxml,
        ".abc": score.to_abc,
        ".mscx": score.to_mscx,
        ".mei": score.to_mei,
        ".ly": score.to_lilypond,
        ".krn": score.to_kern,
        ".mnx": score.to_mnx,
        ".json": score.to_json,
    }
    binary_writers = {
        ".mid": score.to_midi,
        ".midi": score.to_midi,
        ".mscz": score.to_mscz,
        ".mxl": score.to_mxl,
    }
    if ext in text_writers:
        path.write_text(text_writers[ext](), encoding="utf-8")
    elif ext in binary_writers:
        path.write_bytes(binary_writers[ext]())
    else:
        raise ValueError(f"unsupported output extension: {path.suffix or path.name}")
