---
title: 规则与语言
description: YAML 规则结构、支持的语言与 SQL 方言处理。
weight: 30
---

## 语言 {#languages}

`astgrep info --extensions` 列出支持的语言与文件扩展名。`astgrep-core` 的 `Language` 枚举包含六个变体——`Java`、`JavaScript`、`Python`、`Sql`、`Bash`、`Xml`——`astgrep-parser` 还为 C/C#/Kotlin/Ruby/Swift/PHP 提供了 tree-sitter 适配器（覆盖程度不一，以 `info` 输出为准）。

解析基于 tree-sitter（`astgrep-parser` 适配器 → `astgrep-ast` 的 `UniversalNode`）。

## YAML 规则 {#yaml-rules}

规则以 YAML 编写，由 `astgrep-rules` 解析与校验。典型结构：

- `pattern` / 带**元变量**（`$VAR`）的 pattern，由 `astgrep-matcher` 匹配
- 对元变量的 `conditions`
- `dataflow` 声明：source、sink、sanitizer（由 `astgrep-dataflow` 处理）
- 元数据：severity、confidence、category、message

```bash
astgrep validate rules/my-rule.yml     # 语法 + 语义校验
astgrep analyze src/ --rules rules/    # 运行
astgrep list --rules rules/ --detailed # 查看
```

规则驱动测试使用自描述注解——`tests/categories/**/cases/` 下的 `@rule` / `@expect` / `@desc`（见 `tests/CONVENTIONS.md`）；semgrep-core 遗留测试使用 `// MATCH:` / `// ERROR:`。

## SQL 方言 {#sql}

`--dialect` 选择 SQL 前端（`astgrep analyze --dialect ...`）：

| 方言 | 解析器 |
|------|--------|
| `standard` | tree-sitter-sequel |
| `gaussdb` / `opengauss` | ogsql-parser（经方言适配器） |
| `polardb-mysql` | sqlparser-rs |

说明：

- `--sql-statement-boundary`（默认 `on`）把简单匹配约束在单条 `;` 分隔的语句内；YAML `options.sql_statement_boundary` 可覆盖。
- `--constant-propagation` 仅对 Standard SQL 有效——方言 SQL 无法使用 tree-sitter 常量传播。
- 方言专属 YAML 规则位于 `tests/categories/rules/sql_dialects/{gaussdb,polardb_mysql}/`。

## 输出格式 {#formats}

`analyze -f` 支持 `json`（默认）、`text`、`sarif`、`xml`、`csv`、`html`、`markdown`、`yaml`。SARIF 面向 CI/CD 集成。
