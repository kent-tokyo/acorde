import sys, time, numpy as np, jax, jax.numpy as jnp
from functools import partial
from gen import CLASSES
C = 16
SHAPES = [(1,12,1,1),(12,C,2,1),(C,C,1,1),(C,C,1,2),(C,C,1,4),(C,24,1,1)]  # in, out, stride, dilation
N = len(CLASSES)

def init(key):
    ps = []
    for i, o, _, _ in SHAPES:
        key, k = jax.random.split(key)
        ps.append((jax.random.normal(k, (o, i, 3, 3)) * np.sqrt(2/(9*i)), jnp.zeros(o)))
    key, k = jax.random.split(key)
    ps.append((jax.random.normal(k, (N, 24, 1, 1)) * 0.05, jnp.full(N, -4.6)))
    return ps

def forward(ps, x):
    for (w, b), (_, _, s, d) in zip(ps[:-1], SHAPES):
        x = jax.lax.conv_general_dilated(x, w, (s, s), [(d, d), (d, d)], rhs_dilation=(d, d))
        x = jax.nn.relu(x + b[None, :, None, None])
    w, b = ps[-1]
    return jax.lax.conv_general_dilated(x, w, (1, 1), 'VALID') + b[None, :, None, None]

H, W = 56, 128
yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)

def targets(lab):
    B = len(lab)
    t = np.zeros((B, N, H, W), np.float32)
    for b in range(B):
        for k, x, y in lab[b]:
            if k < 0: break
            x0, y0 = int(x), int(y)
            ys, xs = slice(max(0, y0-3), y0+4), slice(max(0, x0-3), x0+4)
            g = np.exp(-((xx[ys, xs]-x+0.5)**2 + (yy[ys, xs]-y+0.5)**2) / (2*0.8**2))
            k = int(k)
            t[b, k, ys, xs] = np.maximum(t[b, k, ys, xs], g / max(g.max(), 1e-6))
    return t

def loss(ps, x, t):
    z = forward(ps, x)
    p = jax.nn.sigmoid(z)
    pos = t >= 0.999
    lp, ln = jax.nn.log_sigmoid(z), jax.nn.log_sigmoid(-z)
    l = jnp.where(pos, (1-p)**2 * lp, (1-t)**4 * p**2 * ln)
    return -l.sum() / jnp.maximum(pos.sum(), 1)

@jax.jit
def step(ps, m, v, i, x, t, lr):
    l, g = jax.value_and_grad(loss)(ps, x, t)
    m = jax.tree.map(lambda a, b: 0.9*a + 0.1*b, m, g)
    v = jax.tree.map(lambda a, b: 0.99*a + 0.01*b*b, v, g)
    ps = jax.tree.map(lambda p, a, b: p - lr * (a/(1-0.9**i)) / (jnp.sqrt(b/(1-0.99**i)) + 1e-8), ps, m, v)
    return ps, m, v, l

X = np.load('x.npy', mmap_mode='r'); L = np.load('lab.npy')
steps = int(sys.argv[1]); BS = 24
BUDGET = 560
import os, pickle
if os.path.exists('state.pkl'):
    ps, m, v, start = jax.tree.map(jnp.asarray, pickle.load(open('state.pkl', 'rb')))
    start = int(start)
else:
    ps = init(jax.random.PRNGKey(0))
    m = jax.tree.map(jnp.zeros_like, ps); v = jax.tree.map(jnp.zeros_like, ps); start = 0
def save(i):
    np.savez('model.npz', ps=np.array([(np.array(w), np.array(b)) for w, b in ps], dtype=object), allow_pickle=True)
    pickle.dump(jax.tree.map(np.asarray, (ps, m, v, i)), open('state.pkl', 'wb'))
rng = np.random.default_rng(start + 1); t0 = time.time(); run = []
i = start
while i < steps and time.time() - t0 < BUDGET:
    i += 1
    idx = np.sort(rng.choice(len(X)-200, BS, replace=False))
    x = X[idx][:, None].astype(np.float32)/255
    lr = 5e-3 * min(1, i/200) * (0.5*(1+np.cos(np.pi*i/steps))*0.95 + 0.05)
    ps, m, v, l = step(ps, m, v, i, x, targets(L[idx]), lr)
    run.append(l)
    if i % 200 == 0:
        print(i, float(np.mean(np.array(run))), flush=True); run = []
save(i)
print('done', i, flush=True)
if i < steps: sys.exit(0)
# validation: precision/recall of peaks on held-back samples
pred = []
for s in range(len(X)-200, len(X), 20):
    pred.append(np.array(jax.nn.sigmoid(forward(ps, X[s:s+20][:, None].astype(np.float32)/255))))
pred = np.concatenate(pred)
peak = pred * (pred == np.array(jax.lax.reduce_window(jnp.array(pred), -jnp.inf, jax.lax.max, (1,1,3,3), (1,1,1,1), 'SAME')))
tp = np.zeros(N); fp = np.zeros(N); fn = np.zeros(N)
for b in range(200):
    truth = [(int(k), x, y) for k, x, y in L[len(X)-200+b] if k >= 0]
    found = [(k, x+0.5, y+0.5) for k, y, x in zip(*np.nonzero(peak[b] > 0.35))]
    used = set()
    for k, x, y in found:
        for j, (tk, tx, ty) in enumerate(truth):
            if j not in used and tk == k and abs(tx-x) <= 2 and abs(ty-y) <= 1.5:
                used.add(j); tp[k] += 1; break
        else:
            fp[k] += 1
    for j, (tk, _, _) in enumerate(truth):
        if j not in used: fn[tk] += 1
for k, n in enumerate(CLASSES):
    print(f'{n:9s} P {tp[k]/max(1,tp[k]+fp[k]):.2f} R {tp[k]/max(1,tp[k]+fn[k]):.2f} n {int(tp[k]+fn[k])}')
