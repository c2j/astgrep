---
title: Docs
description: Build astgrep, run analyze/validate/list, write YAML rules, and connect the MCP server.
type: docs
icon: fa-solid fa-book
sidebar_root_for: self
sidebar_root_link_self: true
cascade:
  type: docs
  footer_style: slim
---

The repo is a Cargo workspace; the `astgrep` binary comes from the root package and delegates to `astgrep-cli`, with the `mcp` subcommand intercepted in `src/main.rs` to avoid a crate cycle.

- [Get started](getting-started/)
- [CLI reference](cli-reference/)
- [Rules and languages](rules-and-languages/)
- [MCP server](mcp/)
- [Contributing](contributing/)
{.cards}

> [!NOTE]
> `astgrep-web` and `astgrep-gui` are excluded from CI test/clippy gates — build/test commands must use `--exclude astgrep-web --exclude astgrep-gui` (see [Contributing](contributing/)).
