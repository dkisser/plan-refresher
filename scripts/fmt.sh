#!/bin/bash
# Pre-commit: check formatting on STAGED Rust files only (per-file rustfmt),
# then auto-fix and re-stage if needed. Clippy is crate-wide and runs in
# parallel via lefthook.yml.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

STAGED=$(git diff --cached --name-only --diff-filter=ACMR -- '*.rs')
[ -z "$STAGED" ] && exit 0

if echo "$STAGED" | xargs rustfmt --check > /dev/null 2>&1; then
  exit 0
fi

echo "==> rustfmt: reformatting staged Rust files"
echo "$STAGED" | xargs rustfmt
git add -u -- '*.rs'
echo "==> reformatted and re-staged"
