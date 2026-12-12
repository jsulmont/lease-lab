#!/usr/bin/env bash
# The checks that need no running lab. scripts/lab.sh check runs this in the tools container;
# with a toolchain on the host it runs there as well.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

step() { printf '\n== %s\n' "$*"; }

step "cargo fmt"
cargo fmt --check

step "cargo clippy, without a feature and with debug-mcp"
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features debug-mcp -- -D warnings

step "cargo test, without a feature and with debug-mcp"
cargo test
cargo test --features debug-mcp

step "diagnostic code stays behind its feature"
scripts/check-release-features.sh

step "shell syntax"
for script in scripts/*.sh model/run.sh; do
  bash -n "$script"
done

step "python syntax"
for script in scripts/*.py; do
  python3 -c 'import sys; compile(open(sys.argv[1]).read(), sys.argv[1], "exec")' "$script"
done

step "dashboards match their generator"
python3 scripts/generate-dashboard.py --check

printf '\nall checks passed\n'
