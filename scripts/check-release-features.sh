#!/usr/bin/env bash
# Diagnostic code sits behind a cargo feature whose name starts with `debug-`, and a build with no
# feature holds none of it. The MCP binding carries a marker text; this script builds both ways
# and searches every binary for it.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

marker="LAB_DEBUG_MCP_ENABLED"
bin_dir="${CARGO_TARGET_DIR:-target}/debug"

binaries() {
  local source
  for source in src/bin/*.rs; do
    basename "$source" .rs
  done
}

if grep -Eq '^default *= *\[.*debug-' Cargo.toml; then
  echo "error: a debug- feature is a default feature in Cargo.toml" >&2
  exit 1
fi

cargo build --quiet
for binary in $(binaries); do
  if grep -aq "$marker" "$bin_dir/$binary"; then
    echo "error: $binary holds the MCP binding in a build with no feature" >&2
    exit 1
  fi
done

cargo build --quiet --features debug-mcp
if ! grep -aq "$marker" "$bin_dir/example-counter"; then
  echo "error: example-counter lacks the MCP binding in a build with debug-mcp" >&2
  exit 1
fi

echo "no binary holds the MCP binding without the feature debug-mcp"
