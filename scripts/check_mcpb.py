#!/usr/bin/env python3
"""Start an MCP bundle as a client would and check that it lists tools and reads a score."""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ABC = "X:1\nT:Smoke\nM:4/4\nL:1/4\nK:C\nC D E F | G A B c |]\n"


def main() -> None:
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        # extractall drops the executable bits, which the launcher has to cope with.
        with zipfile.ZipFile(sys.argv[1]) as bundle:
            bundle.extractall(root / "bundle")
        scores = root / "scores"
        scores.mkdir()
        (scores / "smoke.abc").write_text(ABC, encoding="utf-8")

        manifest = json.loads((root / "bundle/manifest.json").read_text(encoding="utf-8"))
        config = manifest["server"]["mcp_config"]
        command = [
            part.replace("${__dirname}", str(root / "bundle")).replace(
                "${user_config.scores_directory}", str(scores)
            )
            for part in [config["command"], *config["args"]]
        ]
        client = {"name": "check_mcpb", "version": "1"}
        with subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
        ) as server:

            def send(message: dict) -> None:
                server.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
                server.stdin.flush()

            def request(number: int, method: str, params: dict) -> dict:
                send({"id": number, "method": method, "params": params})
                reply = json.loads(server.stdout.readline())
                if "result" not in reply:
                    raise SystemExit(f"{method} failed: {reply}")
                return reply["result"]

            started = request(
                1,
                "initialize",
                {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client},
            )
            if started["serverInfo"]["version"] != manifest["version"]:
                raise SystemExit(f"bundle is {manifest['version']}, server is {started}")
            send({"method": "notifications/initialized"})
            tools = request(2, "tools/list", {})["tools"]
            score = request(
                3, "tools/call", {"name": "read_measures", "arguments": {"path": "smoke.abc"}}
            )
            if score.get("isError") or "C4/4" not in json.dumps(score):
                raise SystemExit(f"read_measures failed: {score}")
            server.stdin.close()
        print(f"acorde {manifest['version']}: {len(tools)} tools, read_measures works")


if __name__ == "__main__":
    main()
