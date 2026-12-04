---
title: CLI reference
description: astgrep commands — analyze, validate, list, init, info, update, migrate, mcp — and output formats.
weight: 20
---

Binary: `astgrep` (root package delegates to `astgrep-cli`). Run `astgrep <command> --help` for the authoritative list.

## analyze {#analyze}

Scan target paths with YAML rules.

```bash
astgrep analyze [targets...] [options]
```

| Option | Default | Description |
|--------|---------|-------------|
| `targets` | cwd | Paths to analyze. |
| `-r, --rules` | — | Rule files or directories. |
| `-l, --language` | — | Languages: `java`, `javascript`, `python`, `sql`, `bash` (and others per `info`). |
| `-e, --exclude` | — | Glob exclude patterns. |
| `--include` | — | Include only matching patterns. |
| `-f, --format` | `json` | Output format (see below). |
| `-o, --output` | stdout | Output file. |
| `-S, --severity` | `info` | Minimum severity filter. |
| `-C, --confidence` | `low` | Minimum confidence filter. |
| `--metrics` | off | Include performance metrics. |
| `--max-findings` | `0` | Cap findings (`0` = unlimited). |
| `--dataflow` | off | Enable data-flow analysis. |
| `--baseline FILE` | — | Show only new issues vs baseline. |
| `--fail-on-findings` | off | Non-zero exit when issues found. |
| `--no-parallel` | off | Disable parallel processing. |
| `--max-threads` | — | Thread count cap. |
| `--compatible` | off | Compatibility mode for external tools (e.g., semgrep). |
| `--sql-statement-boundary` | `on` | Constrain simple matching to single SQL statements; YAML `options.sql_statement_boundary` overrides. |
| `--dialect` | — | SQL dialect: `standard`, `gaussdb`, `opengauss`, `polardb-mysql`. |
| `--constant-propagation` | off | Constant propagation (Standard SQL only). |

## validate {#validate}

```bash
astgrep validate <rules...> [-f FORMAT] [-l LANG] [--performance]
```

Checks rule files for syntax and semantic correctness; `--performance` runs a dry-run perf check. `-f/--format` defaults to `text`.

## list {#list}

```bash
astgrep list [--rules PATH] [-l LANG] [--category CAT] [--detailed] [-f FORMAT]
```

Lists available rules; `-f/--format` defaults to `table`.

## init {#init}

```bash
astgrep init [-o astgrep.toml] [-t TEMPLATE] [--force]
```

Writes a configuration file (default `astgrep.toml`).

## info {#info}

```bash
astgrep info [-l LANG] [--extensions] [--categories]
```

Shows supported languages, extensions, and rule categories.

## update {#update}

```bash
astgrep update [-r REPO_URL] [-d rules] [--force]
```

Fetches rules from a remote repository into a local rules directory (default `rules`).

## migrate {#migrate}

```bash
astgrep migrate <subcommand> [--dry-run] [-c CONFIG] [--progress] [--backup] [-j THREADS]
```

Reorganizes test directory structure; `-j/--threads` defaults to `4`.

## mcp {#mcp}

```bash
astgrep mcp [--rules-dir DIR]
```

Starts the MCP server over stdio (intercepted in `src/main.rs`). See [MCP server](mcp/).

## Output formats {#formats}

`analyze -f` supports: `json` (default), `text`, `sarif`, `xml`, `csv`, `html`, `markdown`, `yaml`. Severity filter levels: `all`, `info`, `warning`, `error`; confidence: `all`, `low`, `medium`, `high`.
