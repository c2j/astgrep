---
title: CLI 参考
description: astgrep 命令——analyze、validate、list、init、info、update、migrate、mcp——及输出格式。
weight: 20
---

二进制：`astgrep`（根包委托给 `astgrep-cli`）。权威参数列表请运行 `astgrep <命令> --help`。

## analyze {#analyze}

使用 YAML 规则扫描目标路径。

```bash
astgrep analyze [targets...] [options]
```

| 参数 | 默认值 | 说明 |
|------|--------|------|
| `targets` | 当前目录 | 待分析路径。 |
| `-r, --rules` | — | 规则文件或目录。 |
| `-l, --language` | — | 语言：`java`、`javascript`、`python`、`sql`、`bash` 等（完整列表见 `info`）。 |
| `-e, --exclude` | — | glob 排除模式。 |
| `--include` | — | 仅包含匹配模式的文件。 |
| `-f, --format` | `json` | 输出格式（见下）。 |
| `-o, --output` | stdout | 输出文件。 |
| `-S, --severity` | `info` | 最低严重级别过滤。 |
| `-C, --confidence` | `low` | 最低置信度过滤。 |
| `--metrics` | 关 | 输出性能指标。 |
| `--max-findings` | `0` | findings 上限（`0` = 不限）。 |
| `--dataflow` | 关 | 启用数据流分析。 |
| `--baseline FILE` | — | 只显示相对基线的新增问题。 |
| `--fail-on-findings` | 关 | 发现问题时以非零码退出。 |
| `--no-parallel` | 关 | 禁用并行处理。 |
| `--max-threads` | — | 线程数上限。 |
| `--compatible` | 关 | 与外部工具（如 semgrep）兼容模式。 |
| `--sql-statement-boundary` | `on` | 将简单匹配约束在单条 SQL 语句内；YAML `options.sql_statement_boundary` 可覆盖。 |
| `--dialect` | — | SQL 方言：`standard`、`gaussdb`、`opengauss`、`polardb-mysql`。 |
| `--constant-propagation` | 关 | 常量传播分析（仅 Standard SQL 有效）。 |

## validate {#validate}

```bash
astgrep validate <rules...> [-f FORMAT] [-l LANG] [--performance]
```

校验规则文件的语法与语义正确性；`--performance` 执行性能干跑。`-f/--format` 默认 `text`。

## list {#list}

```bash
astgrep list [--rules PATH] [-l LANG] [--category CAT] [--detailed] [-f FORMAT]
```

列出可用规则；`-f/--format` 默认 `table`。

## init {#init}

```bash
astgrep init [-o astgrep.toml] [-t TEMPLATE] [--force]
```

生成配置文件（默认 `astgrep.toml`）。

## info {#info}

```bash
astgrep info [-l LANG] [--extensions] [--categories]
```

查看支持的语言、扩展名与规则类别。

## update {#update}

```bash
astgrep update [-r REPO_URL] [-d rules] [--force]
```

从远程仓库拉取规则到本地规则目录（默认 `rules`）。

## migrate {#migrate}

```bash
astgrep migrate <子命令> [--dry-run] [-c CONFIG] [--progress] [--backup] [-j THREADS]
```

重组测试目录结构；`-j/--threads` 默认 `4`。

## mcp {#mcp}

```bash
astgrep mcp [--rules-dir DIR]
```

通过 stdio 启动 MCP 服务器（在 `src/main.rs` 中拦截）。详见 [MCP 服务器](mcp/)。

## 输出格式 {#formats}

`analyze -f` 支持：`json`（默认）、`text`、`sarif`、`xml`、`csv`、`html`、`markdown`、`yaml`。严重级别过滤：`all`、`info`、`warning`、`error`；置信度：`all`、`low`、`medium`、`high`。
