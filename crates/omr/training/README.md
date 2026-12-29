# Symbol detector training

`../src/page/model.bin` holds the weights of the small symbol detector. It was
trained only on synthetic staff strips that `gen.py` draws from the Leland
outlines (SIL OFL) in this repository. No third-party score images are used.

Needs Python with `numpy`, `pillow` and `jax[cpu]`. Run in a scratch directory:

```sh
python <repo>/crates/omr/training/gen.py 40000      # writes x.npy, lab.npy
python <repo>/crates/omr/training/train.py 5000     # repeat until it prints the validation table
python <repo>/crates/omr/training/export.py <repo>/crates/omr/src/page/model.bin
```

`train.py` stops after about nine minutes and resumes from `state.pkl`.
