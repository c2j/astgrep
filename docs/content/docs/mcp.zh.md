---
title: MCP 服务器
description: astgrep mcp 通过 stdio 暴露 4 个工具，供 AI 助手调用。
weight: 50
---

`astgrep-mcp`（基于 `rmcp` 0.2 SDK，stdio 传输）将分析能力暴露给 AI 客户端。`mcp` 子命令在 `src/main.rs` 中先于 `astgrep_cli::run()` 被拦截——这是为了避免 `astgrep-cli` 与 `astgrep-mcp` 之间的循环依赖（MCP crate 复用 CLI 的 `analyze_collect` / `validate_collect`，而非重复实现）。

## 启动 {#start}

```bash
cargo run -- mcp
cargo run -- mcp --rules-dir tests/categories/rules/
```

## 工具 {#tools}

服务器暴露 4 个工具：

| 工具 | 说明 |
|------|------|
| `analyze_code` | 对源码/路径运行基于规则的分析并返回 findings。 |
| `validate_rules` | 校验 YAML 规则文件的语法与语义正确性。 |
| `list_rules` | 列出可用规则（可按语言/类别过滤）。 |
| `list_languages` | 列出支持的语言与文件扩展名。 |

## 客户端配置 {#client}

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

将 `command` 指向编译好的 `astgrep` 二进制（开发时用 `cargo run -- mcp`）；通过 `args` 传 `--rules-dir` 加载自定义规则集。
