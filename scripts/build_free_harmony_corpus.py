#!/usr/bin/env python3
"""Training scores for the freely licensed harmony model.

Two sources: PDMX scores (Zenodo record 15571083) marked public domain or CC0
without a licence conflict and carrying chord symbols, and generated
progressions. A PDMX lead sheet (a single melody line) gets an accompaniment
realised from its chord symbols; a score that already has one is kept as it
sounds. Each output is a small MusicXML file and a JSON list of
[measure, beat, root pitch class, quality, inversion]; quality -1 means the
position has no label.

Usage: build_free_harmony_corpus.py PDMX_CSV MXL_TAR OUT_DIR [--pdmx N]
       [--generated N]
"""
import argparse, csv, io, json, random, tarfile, zipfile
import xml.etree.ElementTree as ET
from fractions import Fraction
from multiprocessing import Pool
from pathlib import Path

# DCML order: M m Mm7 o o7 mm7 %7 MM7 + Ger It Fr
TONES = [(0, 4, 7), (0, 3, 7), (0, 4, 7, 10), (0, 3, 6), (0, 3, 6, 9), (0, 3, 7, 10),
         (0, 3, 6, 10), (0, 4, 7, 11), (0, 4, 8), (0, 4, 6, 10), (0, 4, 6), (0, 4, 6, 10)]
KINDS = {"major": 0, "minor": 1, "dominant": 2, "dominant-ninth": 2, "dominant-11th": 2,
         "dominant-13th": 2, "diminished": 3, "diminished-seventh": 4, "minor-seventh": 5,
         "minor-ninth": 5, "minor-11th": 5, "half-diminished": 6, "major-seventh": 7,
         "major-ninth": 7, "augmented": 8, "augmented-seventh": 8, "major-sixth": 0,
         "minor-sixth": 1}
STEPS = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}
NAMES = [("C", 0), ("C", 1), ("D", 0), ("E", -1), ("E", 0), ("F", 0), ("F", 1), ("G", 0),
         ("A", -1), ("A", 0), ("B", -1), ("B", 0)]
TICKS = 480
MEASURES = 96


def number(node, path, default=0):
    text = node.findtext(path)
    try:
        return int(round(float(text)))
    except (TypeError, ValueError):
        return default


def parse(root):
    """[(length, fifths, notes, harmonies)] per measure, in quarter notes.
    notes: (part, onset, duration, midi); harmonies: (onset, root, quality, bass)."""
    measures, chords, fifths = [], 0, 0
    for part_index, part in enumerate(root.findall("part")):
        divisions, shift, beats, unit = 1, 0, 4, 4
        for index, measure in enumerate(part.findall("measure")[:MEASURES]):
            if index == len(measures):
                measures.append([Fraction(0), fifths, [], []])
            entry = measures[index]
            cursor, last, longest = Fraction(0), Fraction(0), Fraction(0)
            for item in measure:
                if item.tag == "attributes":
                    divisions = number(item, "divisions", divisions) or divisions
                    beats = number(item, "time/beats", beats) or beats
                    unit = number(item, "time/beat-type", unit) or unit
                    if item.find("transpose") is not None:
                        shift = (number(item, "transpose/chromatic")
                                 + 12 * number(item, "transpose/octave-change"))
                    if item.find("key/fifths") is not None:
                        fifths = number(item, "key/fifths") + shift * 7
                        fifths = (fifths + 6) % 12 - 6 if abs(fifths) > 7 else fifths
                        entry[1] = fifths
                elif item.tag == "backup":
                    cursor -= Fraction(number(item, "duration"), divisions)
                elif item.tag == "forward":
                    cursor += Fraction(number(item, "duration"), divisions)
                elif item.tag == "note":
                    if item.find("grace") is not None or item.find("cue") is not None:
                        continue
                    duration = Fraction(number(item, "duration"), divisions)
                    onset = last if item.find("chord") is not None else cursor
                    pitch = item.find("pitch")
                    if pitch is not None and duration > 0:
                        midi = (12 * (number(pitch, "octave") + 1) + shift
                                + STEPS.get(pitch.findtext("step"), 0) + number(pitch, "alter"))
                        entry[2].append((part_index, onset, duration, midi))
                    if item.find("chord") is None:
                        last, cursor = cursor, cursor + duration
                elif item.tag == "harmony":
                    step = item.findtext("root/root-step")
                    kind = (item.findtext("kind") or "").strip()
                    onset = cursor + Fraction(number(item, "offset"), divisions)
                    if step in STEPS:
                        base = (STEPS[step] + number(item, "root/root-alter") + shift) % 12
                        bass = item.findtext("bass/bass-step")
                        if bass in STEPS:
                            bass = (STEPS[bass] + number(item, "bass/bass-alter") + shift) % 12
                        else:
                            bass = None
                        entry[3].append((onset, base, KINDS.get(kind, -1), bass))
                        chords += 1
                    elif kind == "none":
                        entry[3].append((onset, 0, -1, None))
                longest = max(longest, cursor)
            nominal = Fraction(beats * 4, unit)
            entry[0] = max(entry[0], longest if longest else nominal)
    return measures, chords


def spell(midi):
    step, alter = NAMES[midi % 12]
    return step, alter, midi // 12 - 1


def note_xml(midi, ticks, voice, chord):
    if midi is None:
        return f"<note><rest/><duration>{ticks}</duration><voice>{voice}</voice></note>"
    step, alter, octave = spell(midi)
    return (f"<note>{'<chord/>' if chord else ''}<pitch><step>{step}</step>"
            f"{f'<alter>{alter}</alter>' if alter else ''}<octave>{octave}</octave></pitch>"
            f"<duration>{ticks}</duration><voice>{voice}</voice></note>")


def measure_xml(length, notes):
    """notes: (onset, duration, midi) laid into as many voices as they need."""
    total = int(length * TICKS)
    groups = {}
    for onset, duration, midi in notes:
        a = max(0, int(onset * TICKS))
        b = min(total, int((onset + duration) * TICKS))
        if b > a:
            groups.setdefault((a, b), set()).add(midi)
    voices = []
    for (a, b), midis in sorted(groups.items()):
        for voice in voices:
            if voice[-1][1] <= a:
                voice.append((a, b, midis))
                break
        else:
            voices.append([(a, b, midis)])
    out = []
    for number_, voice in enumerate(voices[:8] or [[]], 1):
        at = 0
        if number_ > 1:
            out.append(f"<backup><duration>{total}</duration></backup>")
        for a, b, midis in voice:
            if a > at:
                out.append(note_xml(None, a - at, number_, False))
            for i, midi in enumerate(sorted(midis)):
                out.append(note_xml(midi, b - a, number_, i > 0))
            at = b
        if at < total:
            out.append(note_xml(None, total - at, number_, False))
    return "".join(out)


def score_xml(measures):
    """measures: (length, fifths, notes)."""
    body = []
    previous = None
    for i, (length, fifths, notes) in enumerate(measures, 1):
        attributes = f"<divisions>{TICKS}</divisions>" if i == 1 else ""
        if fifths != previous:
            attributes += f"<key><fifths>{fifths}</fifths></key>"
            previous = fifths
        body.append(f'<measure number="{i}">'
                    + (f"<attributes>{attributes}</attributes>" if attributes else "")
                    + measure_xml(length, notes) + "</measure>")
    return ('<?xml version="1.0" encoding="UTF-8"?><score-partwise version="4.0"><part-list>'
            '<score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1">'
            + "".join(body) + "</part></score-partwise>")


def voicing(rng, root, quality, bass_pc, low=40):
    """(bass midi, upper chord midis)."""
    bass = low + (bass_pc - low) % 12
    tones = [(root + t) % 12 for t in TONES[quality]]
    start = rng.randrange(52, 64)
    upper = sorted(start + (pc - start) % 12 for pc in tones)
    if len(upper) > 3 and rng.random() < 0.3:
        upper.remove(rng.choice([u for u in upper if (u - root) % 12 == 7] or upper))
    if rng.random() < 0.25:
        upper = sorted(upper + [upper[0] + 12])
    return bass, upper


def accompany(rng, style, start, length, bass, upper):
    """(onset, duration, midi) notes filling [start, start + length)."""
    out = []
    end = start + length

    def put(at, duration, midis):
        if at < end:
            out.extend((at, min(duration, end - at), m) for m in midis)

    half, one, two = Fraction(1, 2), Fraction(1), Fraction(2)
    if style == "block":
        at = start
        step = rng.choice([one, two, two, length])
        while at < end:
            put(at, step, [bass, *upper])
            at += step
    elif style == "held":
        put(start, length, [bass, *upper])
    elif style in ("alberti", "arpeggio"):
        order = ([bass, upper[-1], upper[len(upper) // 2], upper[-1]] if style == "alberti"
                 else [bass, *upper, *upper[-2:0:-1]])
        step = rng.choice([half, half, one, Fraction(1, 4)])
        at, i = start, 0
        while at < end:
            put(at, step, [order[i % len(order)]])
            at += step
            i += 1
    elif style == "oompah":
        at, i = start, 0
        while at < end:
            put(at, one, [bass if i % 2 == 0 else bass + 12] if i % 2 == 0 else upper)
            at += one
            i += 1
    elif style == "waltz":
        put(start, one, [bass])
        at = start + one
        while at < end:
            put(at, one, upper)
            at += one
    elif style == "offbeat":
        at = start
        while at < end:
            put(at, one, [bass])
            put(at + half, half, upper)
            at += one
    elif style == "bass":
        put(start, length, [bass])
    elif style == "shell":
        put(start, length, [bass])
        put(start, length, rng.sample(upper, min(2, len(upper))))
    return out


STYLES = ["block", "block", "held", "alberti", "arpeggio", "oompah", "waltz", "offbeat",
          "bass", "shell"]


def inversion_of(root, quality, bass):
    if quality >= 9:
        return -1
    pcs = [(root + t) % 12 for t in TONES[quality]]
    return pcs.index(bass) if bass in pcs else -1


def timeline(measures):
    """(offset, measure, beat) of every measure start and every chord symbol."""
    starts, at = [], Fraction(0)
    for length, *_ in measures:
        starts.append(at)
        at += length
    symbols = []
    for i, (_, _, _, harmonies) in enumerate(measures):
        for onset, root, quality, bass in harmonies:
            symbols.append((starts[i] + max(onset, 0), root, quality, bass))
    symbols.sort(key=lambda s: s[0])
    return starts, at, symbols


def build_pdmx(seed, xml):
    rng = random.Random(seed)
    root = ET.fromstring(xml)
    if root.tag != "score-partwise":
        return None
    measures, chords = parse(root)
    if chords < 8:
        return None
    starts, end, symbols = timeline(measures)
    notes = [n for m in measures for n in m[2]]
    if len(notes) < 24:
        return None
    # A lead sheet sounds one note at a time.
    total = sum(n[2] for n in notes)
    sounding = Fraction(0)
    for m in measures:
        sounding += len({n[1] for n in m[2]}) and sum(
            {n[1]: n[2] for n in m[2]}.values())
    lead = total <= sounding * Fraction(5, 4)
    # Reject symbols that do not fit the notes (wrong transposition, etc.).
    fit, weight, i = 0, 0, 0
    for index, m in enumerate(measures):
        for _, onset, duration, midi in m[2]:
            at = starts[index] + onset
            current = None
            for s in symbols:
                if s[0] > at:
                    break
                current = s
            if current and current[2] >= 0:
                weight += duration
                if (midi - current[1]) % 12 in TONES[current[2]] or midi % 12 == current[3]:
                    fit += duration
    if not weight or fit / weight < (0.45 if lead else 0.55):
        return None

    added, labels = {}, []
    if lead:
        low_melody = min(n[3] for n in notes)
        drop = max(0, (67 - low_melody + 11) // 12) * 12
        style = rng.choice(STYLES)
        for k, (at, chord_root, quality, bass_pc) in enumerate(symbols):
            until = symbols[k + 1][0] if k + 1 < len(symbols) else end
            if quality < 0:
                labels.append((at, chord_root, -1, -1))
                continue
            if bass_pc is None:
                bass_pc = chord_root
                if rng.random() < 0.3:
                    tones = TONES[quality]
                    bass_pc = (chord_root + rng.choice(tones[1:])) % 12
            labels.append((at, chord_root, quality, inversion_of(chord_root, quality, bass_pc)))
            if rng.random() < 0.08:
                style = rng.choice(STYLES)
            bass, upper = voicing(rng, chord_root, quality, bass_pc)
            for index, start in enumerate(starts):
                a, b = max(at, start), min(until, start + measures[index][0])
                if b > a:
                    added.setdefault(index, []).extend(
                        (o - start, d, m) for o, d, m in accompany(rng, style, a, b - a, bass,
                                                                   upper))
    else:
        for at, chord_root, quality, bass_pc in symbols:
            inversion = -1
            if quality >= 0:
                # The inversion is read from the lowest note sounding here.
                low = [n[3] for index, m in enumerate(measures) for n in m[2]
                       if starts[index] + n[1] <= at < starts[index] + n[1] + n[2]]
                if low:
                    inversion = inversion_of(chord_root, quality, min(low) % 12)
            labels.append((at, chord_root, quality, inversion))
        drop = 0

    out, offsets = [], []
    for index, (length, fifths, part_notes, _) in enumerate(measures):
        merged = [(o, d, m + (drop if lead else 0)) for _, o, d, m in part_notes]
        out.append((length, fifths, merged + added.get(index, [])))
    positions = []
    for at, chord_root, quality, inversion in labels:
        index = max(i for i, s in enumerate(starts) if s <= at)
        positions.append([index, float(at - starts[index]), chord_root, quality, inversion])
    return score_xml(out), positions


# Scale degrees as (semitones above the tonic, quality).
MAJOR_CHORDS = {"I": (0, 0), "ii": (2, 1), "iii": (4, 1), "IV": (5, 0), "V": (7, 0),
                "vi": (9, 1), "viio": (11, 3), "V7": (7, 2), "ii7": (2, 5), "IVM7": (5, 7),
                "IM7": (0, 7), "vi7": (9, 5), "vii%7": (11, 6), "viio7": (11, 4),
                "V/V": (2, 2), "V/vi": (4, 2), "V/IV": (0, 2), "V/ii": (9, 2),
                "viio7/V": (6, 4), "viio7/vi": (8, 4), "viio7/ii": (1, 4), "iv": (5, 1),
                "bVI": (8, 0), "bII": (1, 0), "Ger": (8, 9), "It": (8, 10), "Fr": (8, 11)}
MINOR_CHORDS = {"I": (0, 1), "ii": (2, 3), "iii": (3, 0), "IV": (5, 1), "V": (7, 0),
                "vi": (8, 0), "viio": (11, 3), "V7": (7, 2), "ii7": (2, 6), "IVM7": (5, 5),
                "IM7": (0, 5), "vi7": (8, 7), "vii%7": (10, 2), "viio7": (11, 4),
                "V/V": (2, 2), "V/vi": (3, 2), "V/IV": (0, 2), "V/ii": (10, 0),
                "viio7/V": (6, 4), "viio7/vi": (7, 4), "viio7/ii": (4, 4), "iv": (5, 1),
                "bVI": (8, 0), "bII": (1, 0), "Ger": (8, 9), "It": (8, 10), "Fr": (8, 11)}
NEXT = {
    "I": "IV V V7 vi ii ii7 I iii viio V/V V/vi V/IV V/ii iv bVI IM7 viio7",
    "ii": "V V7 V viio7 I viio", "ii7": "V V7 V7 viio7", "iii": "vi IV ii",
    "IV": "V V7 I ii viio7/V Ger It viio vii%7", "V": "I I I vi V7 IV", "V7": "I I I I vi",
    "vi": "ii IV ii7 V iii V/ii", "vi7": "ii ii7", "viio": "I iii", "viio7": "I I V7",
    "vii%7": "I iii", "IVM7": "V7 viio ii7", "IM7": "IV vi vi7 IVM7", "iv": "V I V7",
    "V/V": "V V V7", "V/vi": "vi", "V/IV": "IV", "V/ii": "ii ii7", "viio7/V": "V V7 I",
    "viio7/vi": "vi", "viio7/ii": "ii", "bVI": "V iv bII Ger", "bII": "V V7", "Ger": "V I V",
    "It": "V", "Fr": "V",
}


def build_generated(seed, wander=False, ornate=False):
    """A progression as (MusicXML, labels); with `wander`, also the key of
    every bar, from phrases of uneven length in any closely related key."""
    rng = random.Random(seed)
    tonic, minor = rng.randrange(12), rng.random() < 0.4
    length = Fraction(rng.choice([4, 4, 3, 2]))
    style = rng.choice(["chorale", "chorale", *STYLES])
    home = (tonic, minor)
    measures, labels = [], []
    degree = "I"
    keys, change_at = [], rng.randrange(3, 14) if wander else 0
    length_in_bars = rng.choice([24, 32, 48]) if wander else 32
    last_upper, melody = None, rng.randrange(67, 79)
    for bar in range(length_in_bars):
        if wander:
            if bar == change_at:
                change_at += rng.randrange(2, 14)
                if (tonic, minor) != home and rng.random() < 0.45:
                    tonic, minor = home
                else:
                    step_up, other = rng.choice(
                        [(7, False), (7, False), (5, False), (3, True) if minor else (9, True),
                         (0, True), (5, True) if minor else (2, True), (7, True),
                         (8, True) if minor else (4, True), (10, True)])
                    tonic = (home[0] + step_up) % 12
                    minor = (not home[1]) if other else home[1]
                degree = "I"
        elif bar and bar % 8 == 0 and rng.random() < 0.6:
            tonic, minor = rng.choice([home, ((home[0] + 7) % 12, home[1]),
                                       ((home[0] + 5) % 12, home[1]),
                                       ((home[0] + (3 if home[1] else 9)) % 12, not home[1])])
            degree = "I"
        table = MINOR_CHORDS if minor else MAJOR_CHORDS
        parts = rng.choice([1, 1, 2, 2, int(length)])
        step = length / parts
        notes = []
        for k in range(parts):
            above, quality = table[degree]
            chord_root = (tonic + above) % 12
            tones = TONES[quality]
            inversion = 0
            if quality >= 9:
                bass_pc, inversion = chord_root, -1
            else:
                if rng.random() < 0.35:
                    inversion = rng.randrange(1, len(tones))
                bass_pc = (chord_root + tones[inversion]) % 12
            at = k * step
            labels.append([bar, float(at), chord_root, quality, inversion])
            pcs = [(chord_root + t) % 12 for t in tones]
            if style == "chorale":
                bass = 41 + (bass_pc - 41) % 12
                centers = last_upper or [55, 60, 65]
                rest = [p for p in pcs if p != bass_pc] or pcs
                while len(rest) < 3:
                    rest.append(rng.choice(pcs))
                upper = []
                for center, pc in zip(sorted(centers), rng.sample(rest, 3)):
                    upper.append(center - 6 + (pc - (center - 6)) % 12)
                last_upper = [min(76, max(50, u)) for u in upper]
                for voice in [bass, *upper]:
                    pieces = [(at, step, voice)]
                    if rng.random() < 0.18 and step >= 1:
                        # A suspension or passing note a step away.
                        other = voice + rng.choice([-2, -1, 1, 2])
                        half = step / 2
                        pieces = ([(at, half, other), (at + half, half, voice)]
                                  if rng.random() < 0.4
                                  else [(at, half, voice), (at + half, half, other)])
                    notes.extend(pieces)
            else:
                bass, upper = voicing(rng, chord_root, quality, bass_pc)
                notes.extend(accompany(rng, style, at, step, bass, upper))
                if style not in ("arpeggio",):
                    beat = at
                    while beat < at + step:
                        d = min(rng.choice([Fraction(1, 2), Fraction(1), Fraction(1)]),
                                at + step - beat)
                        pc = rng.choice(pcs)
                        melody = min(84, max(64, melody))
                        pitch = melody - 6 + (pc - (melody - 6)) % 12
                        if beat != at and rng.random() < 0.3:
                            pitch = melody + rng.choice([-2, -1, 1, 2])
                        melody = pitch
                        notes.append((beat, d, pitch))
                        beat += d
            degree = rng.choice(NEXT[degree].split())
        if ornate:
            notes = figurate(rng, notes, tonic, minor, length)
        fifths = ((tonic + (3 if minor else 0)) * 7 + 5) % 12 - 5
        keys.append((tonic, int(minor)))
        if wander:
            # A score keeps its signature while the music modulates.
            fifths = ((home[0] + (3 if home[1] else 0)) * 7 + 5) % 12 - 5
        measures.append((length, fifths, notes))
    xml = score_xml(measures)
    return (xml, labels, keys) if wander else (xml, labels)


def build_unlabelled(xml):
    """A polyphonic score without chord symbols, for self-training."""
    root = ET.fromstring(xml)
    if root.tag != "score-partwise":
        return None
    measures, chords = parse(root)
    notes = [n for m in measures for n in m[2]]
    if chords or len(measures) < 16 or len(notes) < 150:
        return None
    # Sounding time against time with anything sounding: texture, not a melody.
    total = sum(n[2] for n in notes)
    covered = sum(sum({n[1]: n[2] for n in m[2]}.values()) for m in measures)
    if total < covered * Fraction(9, 5):
        return None
    return score_xml([(length, fifths, [(o, d, m) for _, o, d, m in part_notes])
                      for length, fifths, part_notes, _ in measures])


def one_unlabelled(job):
    name, payload, out = job
    try:
        z = zipfile.ZipFile(io.BytesIO(payload))
        inner = max((i for i in z.infolist() if not i.filename.startswith("META")),
                    key=lambda i: i.file_size)
        result = build_unlabelled(z.read(inner))
    except Exception:
        return False
    if result is None:
        return False
    (out / f"{name}.musicxml").write_text(result)
    return True


def unlabelled_jobs(table, archive, out):
    """Classical-tagged scores, one in every few so the choice spreads over PDMX."""
    wanted = set()
    with open(table, newline="", encoding="utf-8") as handle:
        for row in csv.DictReader(handle):
            if (row["subset:no_license_conflict"] == "True"
                    and row["subset:deduplicated"] == "True"
                    and row["license"] in ("publicdomain", "cc-zero")
                    and "classical" in row["genres"].lower()
                    and 200 <= float(row["n_notes"] or 0) <= 6000):
                wanted.add(row["mxl"].lstrip("./"))
    with tarfile.open(archive, "r|gz") as tar:
        for member in tar:
            name = member.name.lstrip("./")
            if name in wanted:
                yield (f"u_{Path(name).stem}", tar.extractfile(member).read(), out)


def figurate(rng, notes, tonic, minor, length):
    """Classical figuration over plain notes: passing and neighbour tones,
    suspensions, rests, octave doublings and now and then a pedal."""
    scale = [(tonic + t) % 12 for t in ([0, 2, 3, 5, 7, 8, 11] if minor else
                                        [0, 2, 4, 5, 7, 9, 11])]

    def step(midi, up):
        for d in (1, 2, 3):
            other = midi + d if up else midi - d
            if other % 12 in scale:
                return other
        return midi + (1 if up else -1)

    out = []
    for at, duration, midi in notes:
        r = rng.random()
        half = duration / 2
        if r < 0.10 and duration >= Fraction(1, 2):      # passing or neighbour after
            out += [(at, half, midi), (at + half, half, step(midi, rng.random() < 0.5))]
        elif r < 0.17 and duration >= Fraction(1, 2):    # appoggiatura or suspension
            out += [(at, half, step(midi, rng.random() < 0.7)), (at + half, half, midi)]
        elif r < 0.20 and duration >= 1:                 # turn
            q = duration / 4
            out += [(at, q, midi), (at + q, q, step(midi, True)), (at + 2 * q, q, midi),
                    (at + 3 * q, q, step(midi, False))]
        elif r < 0.26:                                   # silence
            out.append((at + half, half, midi))
        else:
            out.append((at, duration, midi))
            if rng.random() < 0.08:
                out.append((at, duration, midi + rng.choice([-12, 12])))
    if rng.random() < 0.07:
        pedal = 36 + (rng.choice([tonic, (tonic + 7) % 12]) - 36) % 12
        out.append((Fraction(0), length, pedal))
    return out


def one(job):
    kind, seed, name, payload, out = job
    try:
        if kind == "pdmx":
            z = zipfile.ZipFile(io.BytesIO(payload))
            inner = max((i for i in z.infolist() if not i.filename.startswith("META")),
                        key=lambda i: i.file_size)
            result = build_pdmx(seed, z.read(inner))
        else:
            result = build_generated(seed, ornate=kind == "ornate")
    except Exception:
        return False
    if result is None:
        return False
    (out / f"{name}.musicxml").write_text(result[0])
    (out / f"{name}.json").write_text(json.dumps(result[1]))
    return True


def pdmx_jobs(table, archive, out):
    wanted = set()
    with open(table, newline="", encoding="utf-8") as handle:
        for row in csv.DictReader(handle):
            if (row["subset:no_license_conflict"] == "True"
                    and row["subset:deduplicated"] == "True"
                    and row["license"] in ("publicdomain", "cc-zero")):
                wanted.add(row["mxl"].lstrip("./"))
    with tarfile.open(archive, "r|gz") as tar:
        for member in tar:
            name = member.name.lstrip("./")
            if name not in wanted:
                continue
            data = tar.extractfile(member).read()
            yield ("pdmx", len(data), "p_" + Path(name).stem, data, out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("table", type=Path)
    parser.add_argument("archive", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--pdmx", type=int, default=4000)
    parser.add_argument("--generated", type=int, default=600)
    parser.add_argument("--unlabelled", type=int, metavar="N",
                        help="build N scores without chord symbols instead")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    if args.unlabelled:
        built, batch = 0, []
        with Pool(4) as pool:
            for job in unlabelled_jobs(args.table, args.archive, args.out):
                batch.append(job)
                if len(batch) == 256:
                    built += sum(pool.map(one_unlabelled, batch, chunksize=4))
                    batch = []
                    print(built, flush=True)
                    if built >= args.unlabelled:
                        break
            if built < args.unlabelled and batch:
                built += sum(pool.map(one_unlabelled, batch))
        print("unlabelled", built)
        return
    built = 0
    with Pool(4) as pool:
        def feed():
            # Only scores with chord symbols are worth a worker's time.
            for job in pdmx_jobs(args.table, args.archive, args.out):
                yield job
        jobs = feed()
        batch = []
        for job in jobs:
            batch.append(job)
            if len(batch) == 512:
                built += sum(pool.map(one, batch, chunksize=8))
                batch = []
                print(built, flush=True)
                if built >= args.pdmx:
                    break
        if built < args.pdmx and batch:
            built += sum(pool.map(one, batch))
        generated = sum(pool.map(one, [("gen", i, f"g_{i:05d}", None, args.out)
                                       for i in range(args.generated)]))
    print("pdmx", built, "generated", generated)


if __name__ == "__main__":
    main()
