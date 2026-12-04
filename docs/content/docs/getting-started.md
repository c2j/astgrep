---
title: Get started
description: Build astgrep, run a first analysis, validate rules, and start the MCP server.
weight: 10
---

## Prerequisites {#prerequisites}

- Rust toolchain — the repo pins one via `rust-toolchain.toml`.
- `cargo install --path .` works for a local binary; `cargo build --release` for an optimized build (LTO + `codegen-units=1` + `panic=abort`).

## Build {#build}

```bash
git clone https://github.com/c2j/astgrep.git
cd astgrep
cargo build --release
```

## Analyze {#analyze}

```bash
cargo run -- analyze                          # analyze current directory
cargo run -- analyze src/ --rules rules/      # explicit targets + rules
cargo run -- analyze --format sarif -o results.sarif   # SARIF for CI
cargo run -- info --extensions                # supported languages + extensions
```

`analyze` scans target paths with YAML rules and reports findings with severity (`-S/--severity`), confidence (`-C/--confidence`), data-flow (`--dataflow`), baseline comparison (`--baseline`), metrics (`--metrics`), and parallelism controls (`--no-parallel`, `--max-threads`). Full flag list: [CLI reference](cli-reference/).

## Validate rules {#validate}

```bash
cargo run -- validate rules/*.yml
cargo run -- validate rules/ --performance    # dry-run performance check
```

## MCP server {#mcp}

```bash
cargo run -- mcp
cargo run -- mcp --rules-dir tests/categories/rules/
```

See [MCP server](mcp/) for the 4 tools.

## Next steps {#next}

- [CLI reference](cli-reference/) — all commands and formats.
- [Rules and languages](rules-and-languages/) — YAML rule anatomy and SQL dialects.
- [Contributing](contributing/) — test gates and conventions.
