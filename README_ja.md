# acorde

[![CI](https://github.com/kent-tokyo/acorde/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kent-tokyo/acorde/actions/workflows/ci.yml)
[![Codecov](https://codecov.io/gh/kent-tokyo/acorde/graph/badge.svg?branch=main)](https://app.codecov.io/gh/kent-tokyo/acorde)
[![docs.rs](https://docs.rs/acorde/badge.svg)](https://docs.rs/acorde)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](README.md#license)
[![crates.io](https://img.shields.io/crates/v/acorde.svg)](https://crates.io/crates/acorde)
[![Ask DeepWiki](https://img.shields.io/badge/Ask-DeepWiki-blue.svg)](https://deepwiki.com/kent-tokyo/acorde)

[English](README.md) · [日本語](README_ja.md) · [简体中文](README_zh.md)

acorde は楽譜ファイル（MusicXML、MuseScore、MIDI、ABC、MEI、Guitar Pro）を読み込んで、変換したり、
SVG で描いたり、分析したりできるライブラリです。Rust のほか、Python、JavaScript、
コマンドライン、AI アシスタントからも使えます。MuseScore が入っていなくても動きます。

**acorde は pure Rust です。** Linux・macOS・Windows では、C/C++ のコードを一切コンパイルせずに
ライブラリをビルドできます。acorde 自身のクレートは `unsafe` を禁止し、C/C++ を持ち込む依存は CI で
拒否します。各言語向けのバインディングは薄い接続層です。例外は
[Pure Rust の方針](CONTRIBUTING.md#pure-rust)（英語）にまとめています。

```sh
pip install acorde-py                  # Python
npm install acorde-wasm                # JavaScript（ブラウザ、Node.js）
cargo add acorde acorde-render-svg     # Rust
```

コマンドラインで使うなら、[GitHub Releases](https://github.com/kent-tokyo/acorde/releases) から
macOS・Linux・Windows 向けの実行ファイルをダウンロードしてください。AI アシスタントから使う方法は
[MCP サーバーの設定](docs/guides/sheet-music-mcp-server.md)にあります。

やりたいことが決まっていれば、次のページから始めると早いです（英語）。

- [MusicXML を SVG にする](docs/guides/render-musicxml-to-svg.md)
- [MuseScore を使わずに .mscz を変換する](docs/guides/convert-musescore-without-musescore.md)
- [Guitar Pro のファイルを MusicXML にする](docs/guides/guitar-pro-to-musicxml.md)
- [ABC の曲を Web ページに表示する](docs/guides/abc-to-svg-javascript.md)
- [Rust で ABC の曲を MIDI にする](docs/guides/abc-to-midi-rust.md)
- [Python で和音と調を調べる](docs/guides/analyze-chords-and-keys-python.md)

ほかのライブラリと迷っている場合は[比較ページ](docs/comparison.md)を見てください。Verovio や alphaTab、
music21 の方が向いている場面も書いています。Rust を書かない方は
[Rust を書かずに使う](docs/without-rust.md)もどうぞ。

更新時は、Rust のソース互換性と保存済み編曲設定の変更を[移行メモ](docs/migrations.md)で確認してください。
過去の `SvgRenderOptions` の互換性についても同じページに記録しています。

シリアライズ可能なスコアモデル、Undo/Redo が可能な編集、範囲を明示した記譜入出力、論理レイアウト、
決定的な SVG、再生イベント、分析、WASM バインディングを提供します。
ライブラリ本体は同期・UI非依存で、ファイルを読み書きしません。

ワークスペースの最小サポート Rust バージョン（MSRV）は **Rust 1.89** です。

```text
入力バイト列/文字列 → acorde-io → Score → acorde-layout → LayoutResult
                                      └──────────────→ acorde-render-svg → SVG
                                                               └────────→ acorde-pdf → PDF
```

## クレート

| クレート | 役割 |
|---|---|
| `acorde-core` | スコアモデル、コマンド、検証、再生、理論ヘルパー |
| `acorde-io` | MusicXML/MXL、MIDI、任意機能のABC・MEI・MSCZ/MSCX・Humdrum kern・PAE・Guitar Pro 3〜8入力 |
| `acorde-layout` | ピクセル非依存の論理配置と印刷ページメタデータ |
| `acorde-render-svg` | 決定的なRust/WASM SVGレンダラー |
| `acorde-pdf` | Harumiによる任意のベクターPDF出力（Rust 1.89以上） |
| `acorde-omr` | 任意の、レビュー必須のPNG認識提案アダプター |
| `acorde-analysis` | 決定的で説明可能な和声・SATB分析 |
| `acorde-soundfont` | 任意機能のSF2/SF3/プロバイダ連携とSF2 WAV生成 |
| `acorde-wasm` | JavaScriptバインディング |
| `acorde-python` | Pythonバインディング（PyPI では `acorde-py`） |
| `acorde-cli` | ファイル変換・検査CLIとローカルMCPサーバー |
| `acorde` | core、I/O、layoutのアンブレラクレート |

SVG が必要な場合は `acorde-render-svg` を直接依存に追加します。アンブレラクレートは再エクスポートしません。

## 利用開始

```toml
[dependencies]
acorde = "=3.8.0"
acorde-render-svg = "=3.8.0"
```

標準では MusicXML と MIDI が有効です。ABC、MEI、MSCZ/MSCX、Guitar Pro 3〜8入力は明示的に有効化します。

```toml
acorde = { version = "=3.8.0", features = ["abc", "mei", "mscz", "gp"] }
```

```rust
use acorde::core::{Command, ScoreEngine, SetTempoCmd};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut engine = ScoreEngine::new();
    engine.apply(Command::SetTempo(SetTempoCmd { bpm: 144 }))?;
    engine.undo()?;
    println!("{} BPM", engine.score.settings.tempo_bpm);
    Ok(())
}
```

## 対応範囲と責務

MusicXML/MXLが最も広い交換経路です。MIDI、ABC、MEI、MSCZ/MSCX、Guitar Pro 3〜8（`.gp3`/`.gp4`/`.gp5`/`.gpx`/`.gp`、入力のみ）は文書化した部分集合であり、
完全なロスレス互換は保証していません。変換時の省略・正規化・意味差分は `ImportReport`、`ExportReport`、
`compatibility-report` で確認できます。

acordeはスコア意味論、論理ジオメトリ、決定的SVG、ブラウザ/WASM契約を担当します。`acorde-pdf` は
Harumiを使う任意のメモリ内アダプターであり、フォント、UI、印刷、ブラウザE2Eはホスト側の責務です。
任意のSF2 WAV生成機能はホストから渡された音源を使います。音源ライセンスとデバイス再生は
ホストが管理します。

対応範囲は[記譜対応マトリクス](docs/notation-coverage.md)、現行機能は
[scorecard](docs/scorecard.md)、外部ツールの限定観測は
[相互運用証跡](docs/external-interoperability-evidence.md)を参照してください。
楽曲分析とmusic21の比較条件・未達項目は
[分析評価の契約](docs/analysis-evaluation.md)と[ロードマップ](ROADMAP.md)に記録しています。

## CLI

```bash
acorde convert input.mid output.musicxml
acorde render input.musicxml output.svg
acorde render-report input.musicxml output.svg --fail-on-issues
acorde print-report input.musicxml --preset a4-score --fail-on-issues
acorde validate input.musicxml --strict
acorde mcp --root ./scores
acorde compatibility-report source.musicxml candidate.musicxml --fail-on-differences
acorde playback-report input.musicxml --bpm 120
acorde audio-render input.musicxml licensed.sf2 output.wav --full-sf2
acorde omr printed-score.png draft.mscz --report draft.omr.json
acorde omr-evaluate printed-score.png reference.mscz --report evaluation.json
acorde omr-apply-report provider-result.json draft.mscz --report application.json
```

このほか検査、分析、変換レポート、タブ譜、再生関連のコマンドを提供します。完全な一覧は
`acorde --help` を参照してください。ファイルを扱うのはCLIです。`omr` は高コントラストPNGを対象にした
レビュー必須の限定機能で、診断付き結果からはMSCZを書き出しません。範囲と評価方法は
[OMR提案契約](docs/omr-proposal-contract.md)と[検証境界](docs/omr-validation.md)を参照してください。

## 文書

[文書案内](docs/README.md)から用途別に参照してください。今後の計画は[ロードマップ](ROADMAP.md)にあります。主な入口は、[記譜対応と既知の情報欠落](docs/notation-coverage.md)、
[移行メモ](docs/migrations.md)、[ブラウザ契約](docs/browser-rendering.md)、[PDF出力契約](docs/pdf-export.md)です。
楽曲分析を比較するときは、music21 との優劣を判断する前に[位置付き評価の契約](docs/analysis-evaluation.md)と
タスク別の証拠を確認してください。
Verovio、alphaTab、music21 と比べた最新の結果は[ベンチマークのまとめ](docs/benchmarks/README.md)にあります。

[English README](README.md)、[简体中文 README](README_zh.md)、[セキュリティ契約](docs/security/threat-model.md)、
[貢献ガイド](CONTRIBUTING.md)は独立した入口として維持します。

## 開発

```bash
cargo fmt --all -- --check
cargo test --workspace --all-features --locked
cargo clippy --workspace --all-features --locked --all-targets -- -D warnings
```

変更箇所に応じて、パッケージ、fuzz、WASM、ブラウザ、外部ツールの検査も実行してください。
フィクスチャの出所と機能境界もレビュー対象です。
[`scripts/README.md`](scripts/README.md) に、CI・ビルド・検証用スクリプトを用途別にまとめています。

### 容量優先のWASMビルド

CIの容量上限とブラウザのスモークテストは、次のリリースビルド設定を使います。full、viewer、
playback-only、任意の `measured-print` パッケージを `wasm-pack build` で作るときに指定してください。
この設定はWASMのビルドコマンドにだけ効き、ネイティブのリリースプロファイルは変えません。

```sh
CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=thin \
  wasm-pack build crates/wasm --target web --release
```

measured print では `--features measured-print` を追加します。環境変数を付けない `wasm-pack build` は
Cargo の既定のリリース設定を使うため、成果物が大きくなることがあります。性能は譜面と実行環境に
よって変わり、容量優先のビルドは一部の処理で遅くなる場合があります。

## ライセンス

MIT または Apache-2.0（選択可）。

内蔵の音楽記号はLelandフォント（© MuseScore BVBA）の輪郭で、[SIL Open Font License 1.1](crates/render-svg/fonts/leland-outlines/LICENSE.txt)に従います。
描画した楽譜には影響しません。
