#!/usr/bin/env python3
"""Count the notated elements of MusicXML files that survive a round trip.

    scripts/compare_musicxml_roundtrip.py --acorde target/release/acorde FILE_OR_DIR...

    scripts/compare_musicxml_roundtrip.py --music21 FILE_OR_DIR...

With --music21 each input is converted by the installed music21 instead. With --converted DIR
the outputs of another tool are compared: each input `name` is read back from
`DIR/name.musicxml`. Only --music21 needs more than the Python standard library. --json FILE
also writes the totals.
"""

import argparse
import collections
import json
import pathlib
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from fractions import Fraction as F


def load(p):
    b = pathlib.Path(p).read_bytes()
    if b[:2] == b"PK":
        z = zipfile.ZipFile(p)
        c = ET.fromstring(z.read("META-INF/container.xml"))
        b = z.read(
            [e for e in c.iter() if e.tag.endswith("rootfile")][0].get("full-path")
        )
    return ET.fromstring(b)


def t(e, p, d=""):
    return (e.findtext(p) or d).strip()


def num(s):
    try:
        return str(F(s))
    except (ValueError, ZeroDivisionError):
        return s


def key(e):
    if e.find("fifths") is not None:
        return (
            "f",
            num(t(e, "fifths")),
            t(e, "mode") if t(e, "mode") not in ("", "none") else "major",
        )
    return ("n",) + tuple(
        (c.tag, num((c.text or "").strip()))
        for c in e
        if c.tag in ("key-step", "key-alter")
    )


def time(e):
    if e.find("senza-misura") is not None:
        return ("senza",)
    return (
        (e.get("symbol") or "normal",)
        + tuple((c.text or "").strip() for c in e if c.tag in ("beats", "beat-type"))
        + tuple((c.text or "").strip() for i in e.findall("interchangeable") for c in i)
    )


def clef(e):
    return (
        t(e, "sign"),
        t(e, "line") or {"G": "2", "F": "4", "C": "3"}.get(t(e, "sign"), ""),
        num(t(e, "clef-octave-change", "0")),
    )


def items(root):
    c = collections.Counter()
    for pi, part in enumerate(root.findall("part")):
        div = 1
        hidden = set()
        for mi, m in enumerate(part.findall("measure")):
            cur = last = F(0)

            def add(k, *v):
                # Some files round triplet durations to their divisions, so a later
                # onset reads 683/1024 where it means 2/3.
                v = tuple(F(round(x * 192), 192) if isinstance(x, F) else x for x in v)
                c[(k, pi, mi) + v] += 1

            for e in m:
                dur = (
                    F(t(e, "duration", "0") or 0) / div
                    if e.tag in ("note", "backup", "forward")
                    else F(0)
                )
                if e.tag == "attributes":
                    if e.find("divisions") is not None:
                        div = F(t(e, "divisions"))
                    for x in e.findall("clef"):
                        add("clef", cur, x.get("number") or "1", clef(x))
                    for x in e.findall("key"):
                        add("key", cur, x.get("number") or "*", key(x))
                    for x in e.findall("time"):
                        add("time", cur, x.get("number") or "*", time(x))
                elif e.tag == "backup":
                    cur -= dur
                elif e.tag == "forward":
                    cur += dur
                elif e.tag == "note":
                    ch = e.find("chord") is not None
                    on = last if ch else cur
                    if e.find("rest") is not None and e.get("print-object") == "no":
                        # a hidden rest is the same silence as <forward>
                        if not ch:
                            last = cur
                            cur += dur
                        continue
                    p = e.find("pitch")
                    u = e.find("unpitched")
                    r = e.find("rest")
                    g = "g" if e.find("grace") is not None else ""
                    if p is not None:
                        k = t(p, "step") + num(t(p, "alter", "0")) + t(p, "octave")
                    elif u is not None:
                        k = "x" + t(u, "display-step") + t(u, "display-octave")
                    else:
                        k = "rest"
                    if e.find("cue") is not None:
                        g += "c"
                    if k == "rest":
                        add(
                            "rest",
                            on,
                            dur,
                            (
                                t(r, "display-step") + t(r, "display-octave")
                                if r is not None
                                else ""
                            ),
                        )
                    else:
                        add("note", on, k, dur, g)
                    for l in e.findall("lyric"):
                        if t(l, "text"):
                            add("lyric", on, t(l, "text"))
                    if e.find("notehead") is not None and t(e, "notehead") != "normal":
                        add("notehead", on, t(e, "notehead"))
                    if e.find("accidental") is not None:
                        add("accidental", on, k, t(e, "accidental"))
                    for n in e.findall("notations"):
                        for x in n:
                            if x.tag == "tuplet":
                                # A hidden start prints nothing, and neither does the
                                # stop that ends it, however the file spells that.
                                pair = (pi, t(e, "voice", "1"), x.get("number") or "1")
                                if x.get("type") == "start" and (
                                    n.get("print-object") == "no"
                                    or (
                                        x.get("bracket") == "no"
                                        and x.get("show-number") == "none"
                                    )
                                ):
                                    hidden.add(pair)
                                    continue
                                if x.get("type") == "stop" and pair in hidden:
                                    hidden.discard(pair)
                                    continue
                            if x.tag in ("articulations", "ornaments", "technical"):
                                for y in x:
                                    add(
                                        {
                                            "articulations": "articulation",
                                            "ornaments": "ornament",
                                            "technical": "technical",
                                        }[x.tag],
                                        on,
                                        y.tag,
                                        y.get("type")
                                        or {"strong-accent": "up", "tremolo": "single"}.get(y.tag, ""),
                                    )
                            elif x.tag == "dynamics":
                                for y in x:
                                    add(
                                        "dynamics",
                                        on,
                                        (
                                            (y.text or "").strip()
                                            if y.tag == "other-dynamics"
                                            else y.tag
                                        ),
                                    )
                            elif x.tag in (
                                "slur",
                                "tied",
                                "tuplet",
                                "glissando",
                                "slide",
                            ):
                                add(x.tag, on, x.get("type") or "")
                            else:
                                add(
                                    x.tag,
                                    on,
                                    x.get("type")
                                    or ("upright" if x.tag == "fermata" else ""),
                                )
                    if not ch:
                        last = cur
                        cur += dur
                elif e.tag == "direction":
                    on = cur + F(t(e, "offset", "0") or 0) / div
                    for d in e.findall("direction-type"):
                        for x in d:
                            if x.tag == "words":
                                if (x.text or "").strip():
                                    add("words", on, " ".join(x.text.split()))
                            elif x.tag == "dynamics":
                                for y in x:
                                    add(
                                        "dynamics",
                                        on,
                                        (
                                            (y.text or "").strip()
                                            if y.tag == "other-dynamics"
                                            else y.tag
                                        ),
                                    )
                            elif x.tag == "metronome":
                                add(
                                    "tempo",
                                    on,
                                    tuple(
                                        (y.tag, (y.text or "").strip())
                                        for y in x
                                        if y.tag
                                        in ("beat-unit", "per-minute", "beat-unit-dot")
                                    ),
                                )
                            elif x.tag == "rehearsal":
                                add("rehearsal", on, (x.text or "").strip())
                            else:
                                add(
                                    x.tag,
                                    on,
                                    x.get("type")
                                    or ("upright" if x.tag == "fermata" else ""),
                                )
                elif e.tag == "harmony":
                    add(
                        "harmony",
                        cur,
                        (
                            t(e, "root/root-step") + num(t(e, "root/root-alter", "0"))
                            if e.find("root") is not None
                            else t(e, "function") + t(e, "numeral/numeral-root")
                        ),
                        t(e, "kind"),
                        t(e, "bass/bass-step"),
                        tuple(
                            sorted(
                                (
                                    t(x, "degree-type"),
                                    t(x, "degree-value"),
                                    num(t(x, "degree-alter", "0")),
                                )
                                for x in e.findall("degree")
                            )
                        ),
                    )
                elif e.tag == "figured-bass":
                    add(
                        "figured",
                        cur,
                        tuple(t(x, "figure-number") for x in e.findall("figure")),
                    )
                elif e.tag == "barline":
                    if t(e, "bar-style") not in ("", "regular"):
                        add("barline", t(e, "bar-style"))
                    if e.find("repeat") is not None:
                        add("repeat", e.find("repeat").get("direction"))
                    if e.find("ending") is not None:
                        add(
                            "ending",
                            e.find("ending").get("number"),
                            e.find("ending").get("type"),
                        )
    # identical tempo marks or dynamics at one place print on top of each other: count them once
    for k in c:
        if k[0] in ("tempo", "dynamics"):
            c[k] = 1
    return c


def expand(c, nst):
    # a key/time without a number applies to every staff
    o = collections.Counter()
    for k, v in c.items():
        if k[0] in ("key", "time"):
            n = nst.get(k[1], 1)
            for s in ([k[4]] if k[4] != "*" else [str(i + 1) for i in range(n)]):
                o[k[:4] + (s,) + k[5:]] += v
        else:
            o[k] += v
    return o


def staves(r):
    return {
        i: max([int(t(a, "staves", "1") or 1) for a in p.iter("attributes")] + [1])
        for i, p in enumerate(r.findall("part"))
    }


def get(p):
    r = load(p)
    return expand(items(r), staves(r))


def compare(src, out):
    a = get(src)
    try:
        b = get(out)
    except (OSError, ET.ParseError):
        b = None
    res = {}
    for k in a:
        res.setdefault(k[0], [0, 0, []])[1] += a[k]
    if b is not None:
        for k in a:
            kept = min(a[k], b[k])
            res[k[0]][0] += kept
            if kept < a[k]:
                res[k[0]][2].append(k)
    return res, (b - a if b is not None else None)


def score(kept, total, extra):
    recall = kept / total if total else 1.0
    precision = kept / (kept + extra) if kept + extra else 1.0
    f1 = 2 * recall * precision / (recall + precision) if recall + precision else 0.0
    return recall, precision, f1


def inputs(paths):
    for path in map(pathlib.Path, paths):
        if path.is_dir():
            yield from sorted(
                p for p in path.rglob("*") if p.suffix in (".xml", ".mxl", ".musicxml")
            )
        else:
            yield path


def music21_convert(source, out):
    """Write `source` with music21 (120 s per file where the platform has alarms)."""
    import signal
    import warnings

    from music21 import converter

    def expired(*_):
        raise TimeoutError

    alarm = getattr(signal, "alarm", None)
    if alarm:
        signal.signal(signal.SIGALRM, expired)
        alarm(120)
    try:
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            converter.parse(str(source), forceSource=True).write("musicxml", fp=str(out))
        return True
    except Exception:
        return False
    finally:
        if alarm:
            alarm(0)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--acorde", help="acorde binary used to convert each input")
    group.add_argument("--converted", help="directory holding another tool's outputs")
    group.add_argument("--music21", action="store_true", help="convert each input with music21")
    parser.add_argument("--json", help="write the totals to this file")
    parser.add_argument("paths", nargs="+")
    args = parser.parse_args()
    totals = collections.defaultdict(lambda: [0, 0, 0])
    full = exact = count = extra_count = 0
    extras = collections.defaultdict(lambda: [0, 0])
    failed = []
    with tempfile.TemporaryDirectory() as scratch:
        for path in inputs(args.paths):
            try:
                load(path)
            except (ET.ParseError, KeyError, zipfile.BadZipFile):
                print(f"skipped unreadable input {path.name}")
                continue
            count += 1
            if args.acorde:
                out = pathlib.Path(scratch, f"{count}.musicxml")
                source = path
                if path.suffix == ".xml":
                    source = pathlib.Path(scratch, f"{count}-in.musicxml")
                    source.write_bytes(path.read_bytes())
                run = subprocess.run(
                    [args.acorde, "convert", str(source), str(out)], capture_output=True
                )
                if run.returncode:
                    failed.append(path.name)
            elif args.music21:
                out = pathlib.Path(scratch, f"{count}.musicxml")
                if not music21_convert(path, out):
                    failed.append(path.name)
            else:
                out = pathlib.Path(args.converted, f"{path.name}.musicxml")
            result, extra = compare(path, out)
            complete = out.exists() and all(
                kept == total for kept, total, _ in result.values()
            )
            full += complete
            exact += complete and not extra
            added = collections.Counter()
            for key_, n in (extra or {}).items():
                added[key_[0]] += n
            extra_count += sum(added.values())
            for kind, n in added.items():
                extras[kind][0] += n
                extras[kind][1] += 1
            for kind, (kept, total, _) in result.items():
                totals[kind][0] += kept
                totals[kind][1] += total
                totals[kind][2] += kept < total
    print(
        f"{full} of {count} files keep every compared element "
        f"({exact} with nothing added either); {len(failed)} failed to convert"
    )
    recall, precision, f1 = score(
        sum(v[0] for v in totals.values()), sum(v[1] for v in totals.values()), extra_count
    )
    print(f"recall {recall:.5f} precision {precision:.5f} F1 {f1:.5f}")
    if args.json:
        report = {"files": count, "complete": full, "complete_nothing_added": exact,
                  "failed": len(failed), "recall": recall, "precision": precision, "f1": f1}
        pathlib.Path(args.json).write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    for kind, (kept, total, files) in sorted(
        totals.items(), key=lambda item: -item[1][2]
    ):
        print(f"{kind:12} {kept:>8}/{total:<8} files with losses: {files}")
    for kind, (n, files) in sorted(extras.items(), key=lambda item: -item[1][1]):
        print(f"{kind:12} {n:>8} added      files with additions: {files}")


if __name__ == "__main__":
    main()
