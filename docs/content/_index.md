---
title: astgrep
description: Multi-language static code analysis for security vulnerabilities and code quality — YAML rules, metavariables, and taint tracking over tree-sitter ASTs.
---

astgrep ("CR") is a Rust static-analysis workspace: pattern matching with metavariables and conditions, data-flow/taint analysis, and YAML-defined rules across Java, JavaScript, Python, SQL, Bash, XML, and more.

- **Pattern matching** — `astgrep-matcher` with metavariables, conditions, and precise-expression matching.
- **Taint / data-flow** — `astgrep-dataflow` source→sink tracking with sanitizers and call graphs.
- **Rules** — YAML rules parsed and validated by `astgrep-rules`.
- **SQL dialects** — standard SQL via tree-sitter-sequel; GaussDB/OpenGauss via ogsql-parser; PolarDB-MySQL via sqlparser-rs.
- **Frontends** — `astgrep` CLI, `astgrep mcp` MCP server, `astgrep-web` REST API, `astgrep-gui` egui playground.

## Workspace crates

| Crate | Role |
|-------|------|
| `astgrep-core` | Language enum, `AstNode` trait, error types, config. |
| `astgrep-ast` | Universal AST (`UniversalNode`), visitor, builder. |
| `astgrep-parser` | Tree-sitter adapters per language + dialect dispatch. |
| `astgrep-matcher` | Pattern matching, metavariables, conditions. |
| `astgrep-dataflow` | Taint/flow/call-graph/constant analysis. |
| `astgrep-rules` | YAML rule parsing, validation, execution. |
| `astgrep-cli` | CLI commands + 9 output formats. |
| `astgrep-web` | Axum REST API server. |
| `astgrep-gui` | egui desktop playground. |
| `astgrep-mcp` | MCP server, 4 tools. |
| `test-utils` | Mock AST/parser/rules for tests. |

## Where to go next

- [Documentation]({{< relref "/docs" >}})
- [Get started](docs/getting-started/)
- [CLI reference](docs/cli-reference/)
- [Rules and languages](docs/rules-and-languages/)
- [MCP server](docs/mcp/)
- [Contributing](docs/contributing/)
- [Releases](release/)
