# Let an AI assistant read and edit sheet music (MCP server)

acorde includes a local [Model Context Protocol](https://modelcontextprotocol.io) server. An
assistant such as Claude can then read notes measure by measure, check a file, estimate keys
and chords, draw an SVG preview, and propose edits to MusicXML, MuseScore, MIDI, ABC and other
score files. It runs on your computer over stdio and opens no network port.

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
| "Did my re-export change anything?" | `compatibility_report` |
| "Save it" (needs `--allow-write`) | `write_score` |

The server reads and writes only inside `--root`. Without `--allow-write` it never writes files.
Edits are previewed before they are applied to an in-memory session. Limits are listed in the
[CLI README](../../crates/cli/README.md).
