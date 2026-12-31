#!/usr/bin/env python3
"""Build the documentation site from the Markdown files in this repository.

The Markdown stays the only source: each listed page becomes HTML (plus a Markdown copy),
with a sitemap, an llms.txt index and structured data. Needs `markdown-it-py`.
"""

from __future__ import annotations

import argparse
import html
import json
import posixpath
import re
import shutil
from pathlib import Path

from markdown_it import MarkdownIt

from check_doc_links import slug

ROOT = Path(__file__).resolve().parents[1]
SITE = "https://kent-tokyo.github.io/acorde/"
REPO = "https://github.com/kent-tokyo/acorde"

# (source file, output path without extension, page title, language)
PAGES = [
    ("README.md", "index", "acorde: read, convert, render and analyze sheet music", "en"),
    ("docs/guides/render-musicxml-to-svg.md", "guides/render-musicxml-to-svg", "Render MusicXML to SVG sheet music", "en"),
    ("docs/guides/convert-musescore-without-musescore.md", "guides/convert-musescore-without-musescore", "Convert MuseScore files without MuseScore", "en"),
    ("docs/guides/guitar-pro-to-musicxml.md", "guides/guitar-pro-to-musicxml", "Convert Guitar Pro to MusicXML or MIDI", "en"),
    ("docs/guides/abc-to-svg-javascript.md", "guides/abc-to-svg-javascript", "Render ABC notation to SVG in JavaScript", "en"),
    ("docs/guides/abc-to-midi-rust.md", "guides/abc-to-midi-rust", "Convert ABC notation to MIDI in Rust", "en"),
    ("docs/guides/analyze-chords-and-keys-python.md", "guides/analyze-chords-and-keys-python", "Analyze chords and keys in Python", "en"),
    ("docs/guides/sheet-music-mcp-server.md", "guides/sheet-music-mcp-server", "Sheet music MCP server for AI assistants", "en"),
    ("docs/comparison.md", "comparison", "acorde compared with other music notation libraries", "en"),
    ("docs/without-rust.md", "without-rust", "Use acorde without writing Rust", "en"),
    ("docs/python.md", "python", "Use acorde from Python", "en"),
    ("docs/notation-coverage.md", "notation-coverage", "Supported notation and format loss", "en"),
    ("docs/benchmarks/README.md", "benchmarks", "acorde benchmark summary", "en"),
    ("README_ja.md", "ja", "acorde: 楽譜の読み込み・変換・描画・分析ライブラリ", "ja"),
    ("README_zh.md", "zh", "acorde: 读取、转换、渲染和分析乐谱的开源库", "zh-CN"),
]

STYLE = """
:root{color-scheme:light dark}
body{font:16px/1.6 system-ui,sans-serif;max-width:52rem;margin:0 auto;padding:1rem}
nav{display:flex;flex-wrap:wrap;gap:1rem;border-bottom:1px solid #8886;padding-bottom:.5rem}
pre{overflow-x:auto;padding:.8rem;border:1px solid #8886;border-radius:6px}
table{display:block;overflow-x:auto;border-collapse:collapse}
th,td{border:1px solid #8886;padding:.3rem .6rem;text-align:left}
img{max-width:100%}
"""

NAV = [
    ("index", "acorde"),
    ("comparison", "Comparison"),
    ("without-rust", "Install"),
    ("notation-coverage", "Formats"),
    ("ja", "日本語"),
    ("zh", "简体中文"),
]

LINK = re.compile(r"(\]\()([^)\s]+)(\))")


def rewrite(target: str, source: str, output: str, pages: dict[str, str], suffix: str) -> str:
    """Point a repository-relative link at the site page, or at GitHub if there is none."""
    if re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*:", target) or target.startswith("#"):
        return target
    path, _, anchor = target.partition("#")
    resolved = posixpath.normpath(posixpath.join(posixpath.dirname(source), path))
    anchor = f"#{anchor}" if anchor else ""
    if resolved in pages:
        relative = posixpath.relpath(pages[resolved] + suffix, posixpath.dirname(output) or ".")
        return relative + anchor
    kind = "tree" if (ROOT / resolved).is_dir() else "blob"
    return f"{REPO}/{kind}/main/{resolved}{anchor}"


def describe(markdown: str) -> str:
    """The first paragraph of prose, as plain text."""
    for block in re.split(r"\n\s*\n", markdown):
        block = block.strip()
        if not block or block[0] in "#|<![-" or block.startswith(("```", "[English]")):
            continue
        text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", block)
        text = " ".join(re.sub(r"[*`]", "", text).split())
        return text if len(text) <= 200 else text[:197].rsplit(" ", 1)[0] + "..."
    raise ValueError("page has no prose paragraph")


def render(markdown: str) -> str:
    parser = MarkdownIt("commonmark").enable("table")
    tokens = parser.parse(markdown)
    seen: dict[str, int] = {}
    for index, token in enumerate(tokens):
        if token.type == "heading_open":
            base = slug(tokens[index + 1].content)
            count = seen.get(base, 0)
            seen[base] = count + 1
            token.attrSet("id", base if count == 0 else f"{base}-{count}")
    return parser.renderer.render(tokens, parser.options, {})


def version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    return re.search(r'^version = "([^"]+)"', text, re.MULTILINE).group(1)


def page_url(output: str) -> str:
    return SITE if output == "index" else f"{SITE}{output}.html"


def document(body: str, title: str, lang: str, description: str, output: str) -> str:
    up = "../" * output.count("/")
    nav = " ".join(f'<a href="{up}{name}.html">{label}</a>' for name, label in NAV)
    structured = ""
    if output == "index":
        data = {
            "@context": "https://schema.org",
            "@type": "SoftwareSourceCode",
            "name": "acorde",
            "description": description,
            "url": SITE,
            "codeRepository": REPO,
            "programmingLanguage": ["Rust", "Python", "JavaScript"],
            "license": ["https://spdx.org/licenses/MIT", "https://spdx.org/licenses/Apache-2.0"],
            "version": version(),
        }
        payload = json.dumps(data, ensure_ascii=False).replace("<", "\\u003c")
        structured = f'<script type="application/ld+json">{payload}</script>\n'
    return f"""<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(title)}</title>
<meta name="description" content="{html.escape(description)}">
<link rel="canonical" href="{page_url(output)}">
<link rel="alternate" type="text/markdown" href="{posixpath.basename(output)}.md">
<meta property="og:title" content="{html.escape(title)}">
<meta property="og:description" content="{html.escape(description)}">
<meta property="og:url" content="{page_url(output)}">
{structured}<style>{STYLE}</style>
</head>
<body>
<nav>{nav} <a href="{REPO}">GitHub</a></nav>
<main>
{body}</main>
</body>
</html>
"""


def build(out: Path) -> None:
    pages = {source: output for source, output, _, _ in PAGES}
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    index_lines = []
    for source, output, title, lang in PAGES:
        markdown = (ROOT / source).read_text(encoding="utf-8")
        description = describe(markdown)
        target = out / f"{output}.html"
        target.parent.mkdir(parents=True, exist_ok=True)
        for_html = LINK.sub(lambda m: m[1] + rewrite(m[2], source, output, pages, ".html") + m[3], markdown)
        target.write_text(document(render(for_html), title, lang, description, output), encoding="utf-8")
        for_md = LINK.sub(lambda m: m[1] + rewrite(m[2], source, output, pages, ".md") + m[3], markdown)
        (out / f"{output}.md").write_text(for_md, encoding="utf-8")
        if lang == "en":
            index_lines.append(f"- [{title}]({SITE}{output}.md): {description}")
    urls = "".join(f"<url><loc>{page_url(output)}</loc></url>" for _, output, _, _ in PAGES)
    (out / "sitemap.xml").write_text(
        f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{urls}</urlset>\n',
        encoding="utf-8",
    )
    summary = describe((ROOT / "README.md").read_text(encoding="utf-8"))
    (out / "llms.txt").write_text(
        f"# acorde\n\n> {summary}\n\n## Documentation\n\n" + "\n".join(index_lines) + "\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--out", type=Path, default=ROOT / "target" / "site")
    build(args.parse_args().out)
