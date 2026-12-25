# Learned models and their licence

The optional `learned-models` feature compiles two models trained on non-commercial data into
the crate:

| File | Used by | In the crate since |
|---|---|---|
| `src/cadence_model_v1.bin` | `analyze_learned_cadences` | 3.3.0 |
| `src/harmony_model_v1.bin` | `analyze_harmony` | 3.5.0 |

The rest of acorde is licensed MIT OR Apache-2.0. **These two files are not covered by that
grant.** Both were trained on the annotated scores of the
[DCML corpora](https://github.com/DCMLab/distant_listening_corpus) (the cadence model on the
development split of `docs/archive/analysis-dcml-cadence-protocol-v3.json`, the harmony model
on that of `docs/archive/analysis-dcml-harmony-protocol-v1.json`), which are published under
[CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/): attribution, no
commercial use, share alike. Whether a model's weights are adapted material of its training
data is legally unsettled. Treat the two files as subject to CC BY-NC-SA 4.0, and do not use
them commercially without your own legal assessment or the data owners' permission.

The files ship inside the published `acorde-analysis` source package. Without the feature
they are not compiled into any build.

## The default harmony model

`src/harmony_model_free_v1.bin` is compiled in without any feature. No DCML data fitted its
weights: it was trained on scores of [PDMX](https://zenodo.org/records/15571083) marked public
domain or CC0 without a licence conflict (the dataset is CC BY 4.0: Long et al., "PDMX: A
Large-Scale Public Domain MusicXML Dataset for Symbolic Music Processing"), on the CC0
[OpenScore Lieder](https://zenodo.org/records/15450144) corpus and on generated progressions.
The licence marks on PDMX scores are their uploaders' statements. DCML scores were used to
choose among settings and to measure the result. `scripts/build_free_harmony_corpus.py` and
`scripts/train_free_harmony_model.py` rebuild it.
