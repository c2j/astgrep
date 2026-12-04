---
title: Rules and languages
description: YAML rule anatomy, supported languages, and SQL dialect handling.
weight: 30
---

## Languages {#languages}

`astgrep info --extensions` lists supported languages and file extensions. The `Language` enum in `astgrep-core` has six variants — `Java`, `JavaScript`, `Python`, `Sql`, `Bash`, `Xml` — while `astgrep-parser` also ships tree-sitter adapters for C/C#/Kotlin/Ruby/Swift/PHP (coverage varies; check `info` for what is fully wired).

Parsing is tree-sitter based (`astgrep-parser` adapters → `UniversalNode` in `astgrep-ast`).

## YAML rules {#yaml-rules}

Rules live in YAML and are parsed/validated by `astgrep-rules`. Typical anatomy:

- `pattern` / patterns with **metavariables** (`$VAR`) matched by `astgrep-matcher`
- `conditions` on metavariables
- `dataflow` specs: sources, sinks, sanitizers (handled by `astgrep-dataflow`)
- metadata: severity, confidence, category, message

```bash
astgrep validate rules/my-rule.yml     # syntax + semantic check
astgrep analyze src/ --rules rules/    # run
astgrep list --rules rules/ --detailed # inspect
```

Rule-driven tests use self-describing annotations — `@rule` / `@expect` / `@desc` in `tests/categories/**/cases/` (see `tests/CONVENTIONS.md`); legacy semgrep-core tests use `// MATCH:` / `// ERROR:`.

## SQL dialects {#sql}

`--dialect` selects the SQL front-end (`astgrep analyze --dialect ...`):

| Dialect | Parser |
|---------|--------|
| `standard` | tree-sitter-sequel |
| `gaussdb` / `opengauss` | ogsql-parser (via dialect adapters) |
| `polardb-mysql` | sqlparser-rs |

Notes:

- `--sql-statement-boundary` (default `on`) constrains simple matching to single `;`-delimited statements; YAML `options.sql_statement_boundary` overrides it.
- `--constant-propagation` only benefits Standard SQL — dialect SQL can't use tree-sitter-based propagation.
- Dialect-specific YAML rules live under `tests/categories/rules/sql_dialects/{gaussdb,polardb_mysql}/`.

## Output formats {#formats}

`analyze -f` supports `json` (default), `text`, `sarif`, `xml`, `csv`, `html`, `markdown`, `yaml`. SARIF targets CI/CD integration.
