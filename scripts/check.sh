#!/bin/bash
# scripts/check.sh — format + lint Rust files.
#
# Usage:
#   scripts/check.sh                 # whole-crate: cargo fmt --check + cargo clippy
#   scripts/check.sh src/main.rs …   # rustfmt only the given files + cargo clippy
#
# Per-file clippy is impossible: clippy compiles the whole crate for type info,
# so there is no equivalent of `ruff check file.py`. Use rust-analyzer in your
# editor for real-time per-file feedback (see README "Incremental feedback").

set -euo pipefail
cd "$(dirname "$0")/.."

if [ "$#" -eq 0 ]; then
  echo "==> cargo fmt --all -- --check"
  cargo fmt --all -- --check
  echo "==> cargo clippy --all-targets -- -D warnings"
  cargo clippy --all-targets -- -D warnings
else
  echo "==> rustfmt: $*"
  rustfmt "$@"
  echo "==> cargo clippy --all-targets -- -D warnings (crate-wide; no per-file mode)"
  cargo clippy --all-targets -- -D warnings
fi
