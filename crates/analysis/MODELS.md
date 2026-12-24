# Learned models and their licence

The optional `learned-models` feature compiles two trained models into the crate:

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
