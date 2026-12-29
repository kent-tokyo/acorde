# OMR dependency and provider matrix

This document records the image-recognition dependency boundary. It is not a claim of recognition
quality or of compatibility with every scanned score.

| Component | Version / source | License evidence | Distribution role |
|---|---|---|---|
| `acorde-omr` | workspace crate | repository dual license | optional local PNG analysis |
| `png` | 0.18.1 from crates.io | package manifest: `MIT OR Apache-2.0` | in-memory PNG decoding/encoding in tests |
| `zune-jpeg` / `zune-core` | 0.5.19 / 0.5.6 from crates.io | package manifests: `MIT OR Apache-2.0 OR Zlib` | in-memory JPEG decoding |
| `bitflags` | 2.13.2, transitive from `png` | package manifest: `MIT/Apache-2.0` | PNG decoder dependency |
| `fdeflate` | 0.3.7, transitive from `png` | package manifest: `MIT OR Apache-2.0` | PNG decoder dependency |
| symbol detector weights (`src/page/model.bin`, 52 KB) | trained in this repository | repository dual license | reading symbols in `page::read_pages` |
| external OMR / AI provider | none | not applicable | not bundled or contacted |

`acorde-omr` receives bytes only. It has no filesystem, network, credential, or telemetry
dependency. The embedded weights were trained only on synthetic staff strips drawn from the
Leland outlines (SIL OFL 1.1) in this repository with `crates/omr/training/`; no third-party score
images or non-commercial data were used. Benchmark scores are used for measurement only and are
not in the repository. A host may add an external provider only as a separate adapter with an
explicit provider license review, user consent, source-data retention policy, and a conversion to
the reviewed `OmrProposal` contract.

Before a release that changes this dependency graph, re-run the dependency and license inspection
against the exact lockfile. The matrix does not substitute for a complete release NOTICE/SBOM.
