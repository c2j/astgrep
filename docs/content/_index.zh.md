---
title: astgrep
description: 多语言静态代码分析工具——基于 tree-sitter AST 的 YAML 规则、元变量与污点追踪，检测安全漏洞与代码质量问题。
---

astgrep（又称 "CR"）是一个 Rust 静态分析 workspace：支持元变量与条件的模式匹配、数据流/污点分析，以及跨 Java、JavaScript、Python、SQL、Bash、XML 等语言的 YAML 规则。

- **模式匹配** — `astgrep-matcher`，支持元变量、条件与精确表达式匹配。
- **污点/数据流** — `astgrep-dataflow`，source→sink 追踪，含 sanitizer 与调用图。
- **规则** — `astgrep-rules` 负责 YAML 规则的解析、校验与执行。
- **SQL 方言** — 标准 SQL 走 tree-sitter-sequel；GaussDB/OpenGauss 走 ogsql-parser；PolarDB-MySQL 走 sqlparser-rs。
- **前端** — `astgrep` CLI、`astgrep mcp` MCP 服务器、`astgrep-web` REST API、`astgrep-gui` egui playground。

## Workspace crates

| Crate | 作用 |
|-------|------|
| `astgrep-core` | Language 枚举、`AstNode` trait、错误类型、配置。 |
| `astgrep-ast` | 通用 AST（`UniversalNode`）、visitor、builder。 |
| `astgrep-parser` | 各语言 tree-sitter 适配器 + 方言分发。 |
| `astgrep-matcher` | 模式匹配、元变量、条件。 |
| `astgrep-dataflow` | 污点/数据流/调用图/常量分析。 |
| `astgrep-rules` | YAML 规则解析、校验、执行。 |
| `astgrep-cli` | CLI 命令 + 9 种输出格式。 |
| `astgrep-web` | Axum REST API 服务器。 |
| `astgrep-gui` | egui 桌面 playground。 |
| `astgrep-mcp` | MCP 服务器，4 个工具。 |
| `test-utils` | 测试用 mock AST/parser/rules。 |

## 从这里开始

- [文档]({{< relref "/docs" >}})
- [快速开始](docs/getting-started/)
- [CLI 参考](docs/cli-reference/)
- [规则与语言](docs/rules-and-languages/)
- [MCP 服务器](docs/mcp/)
- [贡献指南](docs/contributing/)
- [版本说明](release/)
