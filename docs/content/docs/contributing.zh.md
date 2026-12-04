---
title: 贡献指南
description: astgrep 的 workspace 门禁、测试约定与反模式清单。
weight: 60
---

强制规则见 [AGENTS.md](https://github.com/c2j/astgrep/blob/main/AGENTS.md) 与 [CLAUDE.md](https://github.com/c2j/astgrep/blob/main/CLAUDE.md)。

## 测试门禁 {#tests}

`astgrep-web` 与 `astgrep-gui` 被 CI 排除——本地也必须排除：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude astgrep-web --exclude astgrep-gui -- -D warnings
cargo test --workspace --exclude astgrep-web --exclude astgrep-gui
cargo deny check
cargo audit
python3 tests/scripts/validate_annotations.py   # 规则驱动测试注解校验
```

> [!WARNING]
> `main` 可能本身就是红的（`Build & Test` 编译失败、`Security Audit` 有漏洞）。先在未改动的 `main` 上建立基线；不要在你的改动里"修"无关的基线失败，也不要因为基线红就跳过门禁。

安装 `lefthook` 后，pre-commit 跑 fmt + clippy，pre-push 跑 test + audit，与上述门禁一致。

## 测试约定 {#test-conventions}

- 规则驱动测试用 `@rule` / `@expect` / `@desc` 注解自描述（`tests/CONVENTIONS.md`）；布局为 `tests/categories/<类别>/<关注点>/{rules,cases}/`。
- `tests/categories/patterns/` 下的 semgrep-core 遗留测试使用 `// MATCH:` / `// ERROR:`。
- 未引入 `insta`——使用固定 fixture + 显式断言。

## 关键约定 {#conventions}

- 依赖先加到根 `[workspace.dependencies]`，crate 内用 `workspace = true`——**例外**：非 crates.io 的 git 依赖（如 `ogsql-parser`）必须在消费它的 crate 中显式声明（issue #21）。
- 禁止使用 `tree-sitter-sql`——SQL 用 `tree-sitter-sequel`；GaussDB/OpenGauss SQL 走 ogsql-parser。
- 禁止新增 `astgrep-cli` → `astgrep-mcp` 的直接依赖（会成环）；MCP 路由在 `src/main.rs`。
- 修改 `Language` 枚举必须同步更新 parser registry、`Language::extensions()` 与 `Language::from_str()`。
- Release tag（`vX.Y.Z`）必须在 `main` 上；release 工作流否则会中止。

## Crate 分布 {#crates}

`astgrep-core`（类型/配置）· `astgrep-ast`（UniversalNode）· `astgrep-parser`（tree-sitter 适配器 + SQL 方言）· `astgrep-matcher` · `astgrep-dataflow`（污点/数据流/调用图）· `astgrep-rules`（YAML 规则）· `astgrep-cli`（命令 + 输出）· `astgrep-mcp`（4 个 MCP 工具）· `astgrep-web` / `astgrep-gui`（CI 排除）· `test-utils`。
