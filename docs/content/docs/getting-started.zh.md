---
title: 快速开始
description: 构建 astgrep、运行首次分析、校验规则并启动 MCP 服务器。
weight: 10
---

## 前置条件 {#prerequisites}

- Rust 工具链——仓库通过 `rust-toolchain.toml` 固定版本。
- `cargo install --path .` 可安装本地二进制；`cargo build --release` 产出优化构建（LTO + `codegen-units=1` + `panic=abort`）。

## 构建 {#build}

```bash
git clone https://github.com/c2j/astgrep.git
cd astgrep
cargo build --release
```

## 分析代码 {#analyze}

```bash
cargo run -- analyze                          # 分析当前目录
cargo run -- analyze src/ --rules rules/      # 显式目标 + 规则
cargo run -- analyze --format sarif -o results.sarif   # CI 用 SARIF 输出
cargo run -- info --extensions                # 支持的语言与扩展名
```

`analyze` 使用 YAML 规则扫描目标路径，支持严重级别（`-S/--severity`）、置信度（`-C/--confidence`）、数据流（`--dataflow`）、基线对比（`--baseline`）、性能指标（`--metrics`）与并行控制（`--no-parallel`、`--max-threads`）；完整参数见 [CLI 参考](cli-reference/)。

## 校验规则 {#validate}

```bash
cargo run -- validate rules/*.yml
cargo run -- validate rules/ --performance    # 性能干跑检查
```

## MCP 服务器 {#mcp}

```bash
cargo run -- mcp
cargo run -- mcp --rules-dir tests/categories/rules/
```

4 个工具详见 [MCP 服务器](mcp/)。

## 下一步 {#next}

- [CLI 参考](cli-reference/) — 全部命令与输出格式。
- [规则与语言](rules-and-languages/) — YAML 规则结构与 SQL 方言。
- [贡献指南](contributing/) — 测试门禁与约定。
