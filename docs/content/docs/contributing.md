---
title: Contributing
description: Workspace gates, test conventions, and anti-patterns for astgrep.
weight: 60
---

See [AGENTS.md](https://github.com/c2j/astgrep/blob/main/AGENTS.md) and [CLAUDE.md](https://github.com/c2j/astgrep/blob/main/CLAUDE.md) for the mandatory rules.

## Test gates {#tests}

`astgrep-web` and `astgrep-gui` are excluded from CI — always exclude them locally too:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude astgrep-web --exclude astgrep-gui -- -D warnings
cargo test --workspace --exclude astgrep-web --exclude astgrep-gui
cargo deny check
cargo audit
python3 tests/scripts/validate_annotations.py   # rule-driven test annotations
```

> [!WARNING]
> `main` may be red on its own (compile failure in `Build & Test`, `Security Audit` findings). Establish a baseline on unmodified `main` first; don't "fix" unrelated baseline failures inside your change, and don't skip gates because the baseline is red.

`lefthook install` wires the same gates to pre-commit/pre-push.

## Test conventions {#test-conventions}

- Rule-driven tests self-describe with `@rule` / `@expect` / `@desc` annotations (`tests/CONVENTIONS.md`); layout is `rules/` + `cases/` under `tests/categories/<category>/<concern>/`.
- Legacy semgrep-core tests under `tests/categories/patterns/` use `// MATCH:` / `// ERROR:`.
- No `insta` — use fixed fixtures with explicit assertions.

## Key conventions {#conventions}

- Deps go in root `[workspace.dependencies]` first, then `workspace = true` in crates — **except** non-crates.io git deps (e.g., `ogsql-parser`), which must be declared explicitly in the consuming crate (issue #21).
- Do **not** use `tree-sitter-sql` — SQL uses `tree-sitter-sequel`; GaussDB/OpenGauss SQL goes through ogsql-parser.
- Do **not** add a direct `astgrep-cli` → `astgrep-mcp` dependency (cycle); MCP routing lives in `src/main.rs`.
- Modifying the `Language` enum requires updating the parser registry, `Language::extensions()`, and `Language::from_str()`.
- Release tags (`vX.Y.Z`) must be on `main`; the release workflow aborts otherwise.

## Crate map {#crates}

`astgrep-core` (types/config) · `astgrep-ast` (UniversalNode) · `astgrep-parser` (tree-sitter adapters + SQL dialects) · `astgrep-matcher` · `astgrep-dataflow` (taint/flow/call-graph) · `astgrep-rules` (YAML rules) · `astgrep-cli` (commands + output) · `astgrep-mcp` (4 MCP tools) · `astgrep-web` / `astgrep-gui` (excluded from CI) · `test-utils`.
