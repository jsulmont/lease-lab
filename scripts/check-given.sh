#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

base="${1:-}"
if [[ -z "$base" ]]; then
  echo "usage: scripts/check-given.sh <merge-base>" >&2
  exit 2
fi

files=()
while IFS= read -r file; do
  [[ -z "$file" || "$file" == \#* ]] && continue
  files+=("$file")
done < given-files.txt

changed="$(git diff --name-only "$base"...HEAD -- "${files[@]}")"
if [[ -n "$changed" ]]; then
  echo "given files changed since $base:" >&2
  echo "$changed" >&2
  exit 1
fi

# The given part of the runbook is delimited by markers.
given_section() {
  awk '/<!-- given:start -->/{inside=1} inside{print} /<!-- given:end -->/{inside=0}' "$1"
}

if git cat-file -e "$base:docs/runbooks/lab-inspection.md" 2>/dev/null; then
  if ! diff -u \
    <(git show "$base:docs/runbooks/lab-inspection.md" |
      awk '/<!-- given:start -->/{inside=1} inside{print} /<!-- given:end -->/{inside=0}') \
    <(given_section docs/runbooks/lab-inspection.md) >/dev/null; then
    echo "the given section of docs/runbooks/lab-inspection.md changed" >&2
    exit 1
  fi
fi

echo "given files unchanged"
