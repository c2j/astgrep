---
title: MCP server
description: astgrep mcp exposes 4 tools over stdio for AI assistants.
weight: 50
---

`astgrep-mcp` (built on `rmcp` 0.2 SDK, stdio transport) exposes the analyzer to AI clients. The `mcp` subcommand is intercepted in `src/main.rs` before `astgrep_cli::run()` — this avoids a circular dependency between `astgrep-cli` and `astgrep-mcp` (the MCP crate reuses `analyze_collect` / `validate_collect` from the CLI rather than duplicating logic).

## Start {#start}

```bash
cargo run -- mcp
cargo run -- mcp --rules-dir tests/categories/rules/
```

## Tools {#tools}

The server exposes 4 tools:

| Tool | Description |
|------|-------------|
| `analyze_code` | Run rule-based analysis over source code / paths and return findings. |
| `validate_rules` | Validate YAML rule files for syntax and semantic correctness. |
| `list_rules` | List available rules (filterable by language/category). |
| `list_languages` | List supported languages and file extensions. |

## Client config {#client}

```json
{
  "mcpServers": {
    "astgrep": {
      "command": "/absolute/path/to/astgrep",
      "args": ["mcp"]
    }
  }
}
```

Point `command` at the built `astgrep` binary (or `cargo run -- mcp` during development); pass `--rules-dir` via `args` to load a custom rule set.
