---
title: Releases
description: astgrep releases and build-from-source instructions.
---

Package version: `0.4.14` (root `Cargo.toml`).

Build from source:

```bash
cargo build --release        # LTO + codegen-units=1 + panic=abort
cargo install --path .       # install the astgrep binary locally
```

Release artifacts are produced by tags `vX.Y.Z` on `main` via `.github/workflows/release.yml` — the workflow aborts if the tag is on a feature branch. See [GitHub Releases](https://github.com/c2j/astgrep/releases).
