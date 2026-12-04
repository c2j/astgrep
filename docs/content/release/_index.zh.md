---
title: 版本说明
description: astgrep 发布版本与源码构建方式。
---

包版本：`0.4.14`（根 `Cargo.toml`）。

从源码构建：

```bash
cargo build --release        # LTO + codegen-units=1 + panic=abort
cargo install --path .       # 本地安装 astgrep 二进制
```

发布产物由 `main` 上的 `vX.Y.Z` tag 经 `.github/workflows/release.yml` 生成——tag 不在 `main` 上时工作流会中止。详见 [GitHub Releases](https://github.com/c2j/astgrep/releases)。
