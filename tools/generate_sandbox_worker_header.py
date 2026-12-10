#!/usr/bin/env python3
"""Generate the fixed C helper table from the canonical sandbox worker TSV."""
from __future__ import annotations

import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit("usage: generate_sandbox_worker_header.py OUTPUT_HEADER")
    rows = []
    seen: set[str] = set()
    for line_number, line in enumerate((ROOT / "native/sandbox/workers.tsv").read_text().splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        fields = line.split("|")
        if len(fields) != 4:
            raise SystemExit(f"invalid worker registry line {line_number}")
        plugin_id, folder, script, argument = fields
        if plugin_id in seen or any(not value or "/" in value or ".." in value for value in (plugin_id, folder, script)):
            raise SystemExit(f"unsafe or duplicate worker registry line {line_number}")
        seen.add(plugin_id)
        rows.append("    {" + ", ".join(json.dumps(value) for value in fields) + "}")
    if rows:
        output_lines = ["#define AETHERFLOW_SANDBOX_WORKERS { \\"]
        output_lines.extend(row + ", \\" for row in rows[:-1])
        output_lines.append(rows[-1] + " }")
    else:
        output_lines = [
            "#define AETHERFLOW_SANDBOX_WORKERS { { NULL, NULL, NULL, NULL } }"
        ]
    output_lines.append(f"#define AETHERFLOW_SANDBOX_WORKER_COUNT {len(rows)}")
    output = "\n".join(output_lines) + "\n"
    Path(sys.argv[1]).write_text(output)


if __name__ == "__main__":
    main()
