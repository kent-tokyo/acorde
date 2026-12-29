import numpy as np, sys
z = np.load('model.npz', allow_pickle=True)
with open(sys.argv[1], 'wb') as f:
    for w, b in z['ps']:
        f.write(np.asarray(w, '<f4').tobytes()); f.write(np.asarray(b, '<f4').tobytes())
