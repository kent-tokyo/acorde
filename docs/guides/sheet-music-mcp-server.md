# Let an AI assistant read and edit sheet music (MCP server)

With acorde's [Model Context Protocol](https://modelcontextprotocol.io) server, you can ask an
assistant such as Claude about your own score files: what is in bar 12, which key a passage is
in, or to change a note. It works with MusicXML, MuseScore, MIDI, ABC and more, and runs
entirely on your computer without opening a network port.

## Install

**Claude Desktop and other clients that support MCP bundles:** download
`acorde-<version>.mcpb` from [GitHub Releases](https://github.com/kent-tokyo/acorde/releases),
open it, and choose the folder with your scores. The bundle is read-only.

**Any MCP client:** install the `acorde` executable and add:

```json
{
  "mcpServers": {
    "acorde": {
      "command": "acorde",
      "args": ["mcp", "--root", "/path/to/scores"]
    }
  }
}
```

The server is listed in the [MCP Registry](https://registry.modelcontextprotocol.io) as
`io.github.kent-tokyo/acorde`.

## What the assistant can do

| Ask | Tools used |
|---|---|
| "What is in this file?" | `score_info`, `read_measures` |
| "Is this score broken? What is lost on import?" | `validate_score`, `import_report` |
| "Which key and chords are in bars 1–16?" | `analyze_score` |
| "Show me the page" | `render_svg_preview` |
| "Change the B in bar 3 to B-flat" | `open_session`, `preview_edit`, `apply_edit`, `undo_edit` |
| "Did my re-export change anything?" | `compatibility_report`, `compare_scores` |
| "Why is this bar a dominant? Where is it hard?" | `explain_passage`, `render_svg_preview` with `highlights` |
| "Save it" (needs `--allow-write`) | `write_score` |

The server reads and writes only inside `--root`. Without `--allow-write` it never writes files.
Edits are previewed before they are applied to an in-memory session. Limits are listed in the
[CLI README](../../crates/cli/README.md).
