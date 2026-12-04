---
title: 文档
description: 构建 astgrep，运行 analyze/validate/list，编写 YAML 规则并接入 MCP 服务器。
type: docs
icon: fa-solid fa-book
sidebar_root_for: self
sidebar_root_link_self: true
cascade:
  type: docs
  footer_style: slim
---

仓库是 Cargo workspace；`astgrep` 二进制由根包提供并委托给 `astgrep-cli`，`mcp` 子命令在 `src/main.rs` 中被拦截以避免 crate 循环依赖。

- [快速开始](getting-started/)
- [CLI 参考](cli-reference/)
- [规则与语言](rules-and-languages/)
- [MCP 服务器](mcp/)
- [贡献指南](contributing/)
{.cards}

> [!NOTE]
> `astgrep-web` 与 `astgrep-gui` 被排除在 CI 测试/clippy 门禁之外——构建/测试命令需带 `--exclude astgrep-web --exclude astgrep-gui`（见[贡献指南](contributing/)）。
