"""Synthetic staff strips with exact symbol labels, drawn from the repository's Leland outlines."""
import math, os, re, random, sys, glob
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

OUTLINES = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../render-svg/src/outlines.rs')
S = 32                 # drawing pixels per staff space
OUT_S = 8              # network input pixels per staff space
ROWS, COLS = 112, 256  # network input size
TOP = 5                # spaces above the top line
CLASSES = ['black','half','whole','sharp','flat','natural','rest4','rest8','rest16','rest32','restblock',
           'gclef','fclef','cclef','flag8','flag16','dot','d1','d2','d3','d4','d6','d8','d9','common','beam1','beam2','beam3']
K = {n: i for i, n in enumerate(CLASSES)}

def load():
    src = open(OUTLINES).read()
    out = {}
    for m in re.finditer(r"'\\u\{([0-9A-F]+)\}' => &Outline \{\s*advance: -?\d+, commands: \"([MLCZ]+)\",\s*points: &\[(.*?)\],\s*\}", src, re.S):
        cp = int(m[1], 16)
        pts = [(int(a), int(b)) for a, b in re.findall(r'\((-?\d+),\s*(-?\d+)\)', m[3])]
        polys, cur, i = [], [], 0
        for c in m[2]:
            if c == 'M':
                if cur: polys.append(cur)
                cur = [pts[i]]; i += 1
            elif c == 'L':
                cur.append(pts[i]); i += 1
            elif c == 'C':
                p0 = cur[-1]; p1, p2, p3 = pts[i], pts[i+1], pts[i+2]; i += 3
                for t in (0.2, 0.4, 0.6, 0.8, 1.0):
                    u = 1 - t
                    cur.append(tuple(u*u*u*p0[k] + 3*u*u*t*p1[k] + 3*u*t*t*p2[k] + t*t*t*p3[k] for k in (0, 1)))
            else:
                if cur: polys.append(cur)
                cur = []
        if cur: polys.append(cur)
        xs = [p[0] for q in polys for p in q]; ys = [p[1] for q in polys for p in q]
        out[cp] = ([[(x/250, y/250) for x, y in q] for q in polys],
                   (min(xs)/250, min(ys)/250, max(xs)/250, max(ys)/250))
    return out

G = load()
def _ok(f):
    try:
        ImageFont.truetype(f, 37); ImageFont.truetype(f, 61); return True
    except OSError:
        return False
FONTS = [f for f in sorted(glob.glob('/usr/share/fonts/**/*.ttf', recursive=True)) if _ok(f)]

class Strip:
    def __init__(self, rng):
        self.r = rng
        self.w = COLS * S // OUT_S
        self.h = ROWS * S // OUT_S
        self.mask = Image.new('1', (self.w, self.h), 0)
        self.d = ImageDraw.Draw(self.mask)
        self.labels = []
        self.lw = rng.uniform(0.07, 0.17) * S
        self.stem = rng.uniform(0.09, 0.15) * S

    def y(self, p):
        return (TOP + p / 2) * S

    def label(self, name, x, y):
        self.labels.append((K[name], x, y))

    def glyph(self, cp, x, y, scale=1.0):
        polys, box = G[cp]
        if len(polys) == 1:
            self.d.polygon([(x + a*S*scale, y + b*S*scale) for a, b in polys[0]], fill=1)
        else:
            x0, y0 = int(x + box[0]*S*scale) - 2, int(y + box[1]*S*scale) - 2
            size = (int((box[2]-box[0])*S*scale) + 5, int((box[3]-box[1])*S*scale) + 5)
            acc = np.zeros((size[1], size[0]), bool)
            for q in polys:
                m = Image.new('1', size, 0)
                ImageDraw.Draw(m).polygon([(x + a*S*scale - x0, y + b*S*scale - y0) for a, b in q], fill=1)
                acc ^= np.array(m)
            self.mask.paste(1, (x0, y0), Image.fromarray(acc))
        return box

    def centred(self, cp, name, cx, y, scale=1.0):
        box = G[cp][1]
        x = cx - (box[0] + box[2]) / 2 * S * scale
        self.glyph(cp, x, y, scale)
        if name:
            self.label(name, cx, y)
        return (box[2] - box[0]) * S * scale

    def line(self, x0, y0, x1, y1, w):
        self.d.line([(x0, y0), (x1, y1)], fill=1, width=max(1, int(round(w))))

    def ellipse(self, cx, cy, rx, ry, angle, fill=1):
        a = math.radians(angle); c, s = math.cos(a), math.sin(a)
        pts = [(cx + rx*math.cos(t)*c - ry*math.sin(t)*s, cy + rx*math.cos(t)*s + ry*math.sin(t)*c)
               for t in np.linspace(0, 2*math.pi, 32)]
        self.d.polygon(pts, fill=fill)

    def head(self, kind, cx, p):
        r = self.r
        cy = self.y(p)
        if kind == 'black':
            self.ellipse(cx, cy, r.uniform(.6, .68)*S, r.uniform(.43, .5)*S, r.uniform(-28, -15))
        elif kind == 'half':
            self.ellipse(cx, cy, r.uniform(.6, .68)*S, r.uniform(.43, .5)*S, -22)
            self.ellipse(cx, cy, .48*S, r.uniform(.2, .28)*S, r.uniform(-45, -30), fill=0)
        else:
            self.centred(0xE0A2, None, cx, cy)
        self.label(kind, cx, cy)
        if p <= -2:
            for q in range(-2, p - 1, -2):
                self.line(cx - S, self.y(q), cx + S, self.y(q), self.lw * 1.2)
        if p >= 10:
            for q in range(10, p + 1, 2):
                self.line(cx - S, self.y(q), cx + S, self.y(q), self.lw * 1.2)

    def dot(self, x, p):
        if p % 2 == 0:
            p -= 1
        y = self.y(p)
        rad = self.r.uniform(.17, .25) * S
        self.d.ellipse([x-rad, y-rad, x+rad, y+rad], fill=1)
        self.label('dot', x, y)

    def accidental(self, cx, p):
        n, cp = self.r.choice([('sharp', 0xE262), ('flat', 0xE260), ('natural', 0xE261)])
        self.centred(cp, n, cx, self.y(p))

def notes(s, x):
    """A single note, chord or beamed group starting near x; returns the new x."""
    r = s.r
    mode = r.random()
    base = r.randint(-5, 13)
    count = r.randint(2, 6) if mode < 0.4 else 1
    beams = r.choice([1, 1, 1, 2, 2, 3])
    kind = 'black' if count > 1 else r.choices(['black', 'half', 'whole'], [6, 3, 2])[0]
    up = base > 4
    if r.random() < 0.12:
        up = not up
    gap = r.uniform(1.6, 3.6) * S
    stems = []
    for i in range(count):
        p = max(-7, min(15, base + (r.randint(-3, 3) if i else 0)))
        if r.random() < 0.2:
            x += 1.3 * S
            s.accidental(x - 0.2*S, p)
            x += 1.2 * S
        chord = [p]
        if r.random() < 0.22:
            q = p
            for _ in range(r.randint(1, 3)):
                q += r.choice([1, 2, 2, 3, 4])
                if q <= 15:
                    chord.append(q)
        cx = x + 0.7*S
        previous = None
        flipped = False
        for q in sorted(chord, reverse=up):
            flipped = previous is not None and abs(q - previous) == 1 and not flipped
            previous = q
            s.head(kind, cx + ((1.18*S if up else -1.18*S) if flipped else 0), q)
        if r.random() < 0.15:
            for q in chord:
                s.dot(cx + r.uniform(1.0, 1.4)*S, q)
        if kind != 'whole':
            sx = cx + (0.58*S if up else -0.58*S)
            near = max(chord) if up else min(chord)
            far = min(chord) if up else max(chord)
            tip = s.y(far) + (-1 if up else 1) * r.uniform(2.6, 3.7)*S
            stems.append([sx, s.y(near), tip])
        x = cx + gap if count > 1 else cx + 0.8*S
    if count > 1 and stems:
        a, b = stems[0], stems[-1]
        slope = max(-0.25, min(0.25, (b[2]-a[2]) / max(1, b[0]-a[0])))
        ys = [st[2] - slope*(st[0]-a[0]) for st in stems]
        base_y = (min(ys) if up else max(ys))
        th = r.uniform(.45, .55)*S
        for st in stems:
            st[2] = base_y + slope*(st[0]-a[0])
        counts = [1]*len(stems)
        def quad(x0, y0, x1, y1, off):
            sign = 1 if up else -1
            s.d.polygon([(x0, y0+off), (x1, y1+off), (x1, y1+off+sign*th), (x0, y0+off+sign*th)], fill=1)
        quad(a[0], a[2], b[0], b[2], 0)
        step = r.uniform(.68, .82)*S * (1 if up else -1)
        for level in range(1, beams):
            partial = r.random() < 0.3 and len(stems) > 2
            for i in range(len(stems)-1):
                p, q = stems[i], stems[i+1]
                if partial and r.random() < 0.5:
                    continue
                quad(p[0], p[2], q[0], q[2], level*step)
                counts[i] = max(counts[i], level+1)
                counts[i+1] = max(counts[i+1], level+1)
        for st, n in zip(stems, counts):
            s.label('beam%d' % n, st[0], st[2])
    for sx, y0, tip in stems:
        s.line(sx, y0, sx, tip, s.stem)
    if count == 1 and stems and kind == 'black' and r.random() < 0.45:
        sx, _, tip = stems[0]
        n = r.choice([8, 8, 16])
        cp = {(8, True): 0xE240, (8, False): 0xE241, (16, True): 0xE242, (16, False): 0xE243}[(n, up)]
        box = s.glyph(cp, sx - s.stem/2, tip)
        s.label('flag8' if n == 8 else 'flag16', sx + (box[2]-box[0])/2*S, tip + (box[1]+box[3])/2*S)
        x += S
    return x + r.uniform(0.3, 2.0)*S

def rest(s, x):
    r = s.r
    kind = r.choice(['rest4', 'rest4', 'rest8', 'rest8', 'rest16', 'rest32', 'restblock'])
    cx = x + 0.9*S
    shift = r.choice([0]*6 + [-2, 2, -4, 4])
    if kind == 'restblock':
        half = r.random() < 0.5
        line = s.y((4 if half else 2) + (shift if abs(shift) == 2 else 0))
        top, bottom = (line - .5*S, line) if half else (line, line + .5*S)
        s.d.rectangle([cx - .6*S, top, cx + .6*S, bottom], fill=1)
        s.label(kind, cx, (top+bottom)/2)
    else:
        cp = {'rest4': 0xE4E5, 'rest8': 0xE4E6, 'rest16': 0xE4E7, 'rest32': 0xE4E8}[kind]
        s.centred(cp, kind, cx, s.y(4 + shift))
        if r.random() < 0.15:
            s.dot(cx + 1.0*S, 4 + shift)
    return x + r.uniform(2.0, 4.0)*S

def clef(s, x):
    r = s.r
    name, cp, p = r.choice([('gclef', 0xE050, 6), ('gclef', 0xE050, 6), ('fclef', 0xE062, 2), ('fclef', 0xE062, 2), ('cclef', 0xE05C, 4), ('cclef', 0xE05C, 2)])
    scale = r.choice([1.0, 1.0, 1.0, 0.75])
    w = G[cp][1][2] - G[cp][1][0]
    cx = x + (w/2*scale + 0.3)*S
    s.centred(cp, name, cx, s.y(p), scale)
    x = cx + (w/2*scale + 0.4)*S
    if r.random() < 0.6:
        sharp = r.random() < 0.5
        places = [0, 3, -1, 2, 5, 1, 4] if sharp else [4, 1, 5, 2, 6, 3, 7]
        shift = {'gclef': 0, 'fclef': 2, 'cclef': 1}[name]
        for q in places[:r.randint(1, 6)]:
            s.centred(0xE262 if sharp else 0xE260, 'sharp' if sharp else 'flat', x + .5*S, s.y(q + shift))
            x += r.uniform(.95, 1.15)*S
    if r.random() < 0.5:
        x = timesig(s, x + .3*S)
    return x + S

def timesig(s, x):
    r = s.r
    if r.random() < 0.12:
        s.centred(0xE08A, 'common', x + .9*S, s.y(4))
        return x + 2.4*S
    top = r.choice(['2', '3', '4', '6', '9', '12'])
    bottom = r.choice(['2', '4', '4', '8', '8'])
    width = max(len(top), len(bottom))
    cx = x + width*0.9*S
    for text, p in ((top, 2), (bottom, 6)):
        start = cx - (len(text)-1)*0.75*S
        for i, ch in enumerate(text):
            s.centred(0xE080 + int(ch), 'd' + ch, start + i*1.5*S, s.y(p))
    return cx + width*0.9*S + .5*S

def text(s, x):
    r = s.r
    if not FONTS:
        return x
    size = int(r.uniform(.9, 2.2)*S)
    font = ImageFont.truetype(r.choice(FONTS), size)
    word = r.choice(['1', '2', '3', '4', '5', '5 2 1', 'Ped.', 'rit.', 'cresc.', 'Allegro', 'Fur Elise', 'a tempo', 'dolce', '12', 'mp', 'Vc.', 'Piano', 'D.C.', 'simile', 'E D#'])
    y = r.choice([r.uniform(0.2, TOP-2.2), r.uniform(TOP+4.6, TOP+7.5)])*S
    s.d.text((x, y), word, font=font, fill=1)
    return x

def marks(s, x):
    r = s.r
    for _ in range(r.randint(1, 3)):
        kind = r.randrange(4)
        px = r.uniform(0, s.w)
        py = r.choice([r.uniform(0.5, TOP-.8), r.uniform(TOP+4.8, TOP+8.5)])*S
        if kind == 0:  # slur or tie
            w = r.uniform(3, 14)*S; h = r.uniform(.6, 2.2)*S
            a, b = r.choice([(180, 360), (0, 180)])
            s.d.arc([px, py, px+w, py+h], a, b, fill=1, width=int(r.uniform(.1, .25)*S))
        elif kind == 1:  # hairpin
            w = r.uniform(4, 14)*S
            s.line(px, py, px+w, py-.6*S, s.lw); s.line(px, py, px+w, py+.6*S, s.lw)
        elif kind == 2:
            s.glyph(r.choice([0xE520, 0xE521, 0xE522, 0xE52D if 0xE52D in G else 0xE522, 0xE4A0, 0xE4A4, 0xE4C0, 0xE567, 0xE566]), px, py)
        else:
            rad = .15*S
            s.d.ellipse([px-rad, py-rad, px+rad, py+rad], fill=1)

def sample(seed):
    r = random.Random(seed)
    s = Strip(r)
    for line in range(5):
        s.line(0, s.y(line*2), s.w, s.y(line*2), s.lw)
    x = r.uniform(-3, 2)*S
    while x < s.w:
        c = r.random()
        if c < 0.55: x = notes(s, x)
        elif c < 0.70: x = rest(s, x)
        elif c < 0.77: x = clef(s, x)
        elif c < 0.81: x = timesig(s, x) + S
        elif c < 0.90:
            bx = x + .5*S
            w = r.choice([1, 1, 1, 2.5])
            s.line(bx, s.y(0), bx, s.y(8), s.stem*w)
            if r.random() < .2:
                s.line(bx+.6*S, s.y(0), bx+.6*S, s.y(8), s.stem*3)
                for p in (3, 5):
                    s.d.ellipse([bx-.9*S, s.y(p)-.2*S, bx-.5*S, s.y(p)+.2*S], fill=1)
            x = bx + r.uniform(.8, 1.8)*S
        else:
            x += r.uniform(.5, 4)*S
    text(s, r.uniform(0, s.w)) if r.random() < 0.5 else None
    if r.random() < 0.6:
        marks(s, 0)
    return degrade(s, r)

def degrade(s, r):
    paper = r.uniform(200, 252); ink = r.uniform(0, 90)
    a = np.array(s.mask, dtype=np.float32)
    img = Image.fromarray((paper + (ink - paper)*a).astype(np.uint8))
    angle = r.uniform(-0.6, 0.6)
    scale = r.uniform(0.94, 1.07)
    dy = r.uniform(-0.18, 0.18)*S
    cx, cy = s.w/2, (TOP+2)*S
    c, sn = math.cos(math.radians(angle))/scale, math.sin(math.radians(angle))/scale
    # output -> source
    m = (c, -sn, cx - c*cx + sn*cy, sn, c, cy - sn*cx - c*cy - dy)
    img = img.transform((s.w, s.h), Image.AFFINE, m, resample=Image.BILINEAR, fillcolor=int(paper))
    inv = np.linalg.inv(np.array([[m[0], m[1], m[2]], [m[3], m[4], m[5]], [0, 0, 1]]))
    labels = [(k, *(inv @ (x, y, 1))[:2]) for k, x, y in s.labels]
    if r.random() < 0.8:
        img = img.filter(ImageFilter.GaussianBlur(r.uniform(0.5, 4.5)))
    img = img.resize((COLS, ROWS), Image.BOX)
    a = np.array(img, dtype=np.float32)
    nr = np.random.default_rng(r.randrange(1 << 30))
    low = np.array(Image.fromarray(nr.normal(0, 1, (6, 12)).astype(np.float32), mode='F').resize((COLS, ROWS), Image.BICUBIC))
    a = a * (1 + low * r.uniform(0, 0.08)) + nr.normal(0, r.uniform(0, 7), a.shape)
    if r.random() < 0.15:
        yy, xx = np.mgrid[0:ROWS, 0:COLS]
        for _ in range(r.randint(1, 3)):
            ex, ey, er = r.uniform(0, COLS), r.uniform(0, ROWS), r.uniform(2, 12)
            a = np.where((xx-ex)**2 + (yy-ey)**2 < er*er, a * r.uniform(.4, .8), a)
    a = np.clip(a, 0, 255).astype(np.uint8)
    f = OUT_S / S
    return a, [(k, x*f, y*f) for k, x, y in labels]

def normalise(a):
    """Darkness relative to the local paper brightness (mirrors the Rust code)."""
    H, W = a.shape
    B = 16
    gh, gw = -(-H//B), -(-W//B)
    paper = np.empty((gh, gw), np.float32)
    for j in range(gh):
        for i in range(gw):
            block = a[j*B:(j+1)*B, i*B:(i+1)*B].ravel()
            paper[j, i] = np.sort(block)[min(len(block)-1, len(block)*85//100)]
    def coords(n, g):
        f = np.clip((np.arange(n) - B/2)/B, 0, g-1)
        i0 = f.astype(int); i1 = np.minimum(i0+1, g-1)
        return i0, i1, (f - i0).astype(np.float32)
    y0, y1, ty = coords(H, gh); x0, x1, tx = coords(W, gw)
    top = paper[y0][:, x0]*(1-tx) + paper[y0][:, x1]*tx
    bot = paper[y1][:, x0]*(1-tx) + paper[y1][:, x1]*tx
    level = np.maximum(top*(1-ty[:, None]) + bot*ty[:, None], 60)
    return np.clip((level - a)/level, 0, 1)

def make(seed):
    a, labels = sample(seed)
    x = (normalise(a)*255).astype(np.uint8)
    lab = np.full((96, 3), -1, np.float32)
    keep = [(k, px/2, py/2) for k, px, py in labels if 0 <= px < COLS-1 and 0 <= py < ROWS-1][:96]
    if keep:
        lab[:len(keep)] = keep
    return x, lab

if __name__ == '__main__':
    from multiprocessing import Pool
    n = int(sys.argv[1])
    with Pool(4) as pool:
        res = pool.map(make, range(n), chunksize=50)
    np.save('x.npy', np.stack([r[0] for r in res]))
    np.save('lab.npy', np.stack([r[1] for r in res]))
