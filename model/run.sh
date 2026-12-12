#!/usr/bin/env bash
# Checks every model with TLC. A model is a directory model/<Module>/ that holds <Module>.tla and
# its configurations:
#
#   Correct-*.cfg   state the design and must pass
#   Fault-*.cfg     each remove one rule and must violate a property
#   Witness-*.cfg   each claim that something useful never happens, and must be violated
#
# usage: model/run.sh [Module ...]     default: every model
#
# TLA2TOOLS_JAR names the TLC jar. Without it the script downloads the jar to model/.tools/.
set -euo pipefail

# A relative TLA2TOOLS_JAR is relative to the directory of the caller, which the script leaves.
case "${TLA2TOOLS_JAR:-}" in
  "" | /*) ;;
  *) TLA2TOOLS_JAR="$PWD/$TLA2TOOLS_JAR" ;;
esac

cd "$(dirname "${BASH_SOURCE[0]}")"

VERSION="1.7.4"
URL="https://github.com/tlaplus/tlaplus/releases/download/v$VERSION/tla2tools.jar"
SHA256="936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88"

JAR="${TLA2TOOLS_JAR:-$PWD/.tools/tla2tools.jar}"
if [[ ! -f "$JAR" ]]; then
  mkdir -p "$(dirname "$JAR")"
  echo "downloading TLC $VERSION ..."
  curl -fsSL -o "$JAR.tmp" "$URL"
  if command -v sha256sum >/dev/null 2>&1; then
    echo "$SHA256  $JAR.tmp" | sha256sum -c - >/dev/null
  else
    echo "$SHA256  $JAR.tmp" | shasum -a 256 -c - >/dev/null
  fi
  mv "$JAR.tmp" "$JAR"
fi

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
failures=0

# TLC exits with 0 when it finds no error, with 12 for a violated safety property and with 13 for
# a violated liveness property. Any other status is not a verdict on the design: a deadlock (11),
# a failed assumption, a module that does not parse.
run_config() {
  local module=$1 cfg=$2 expected=$3 status=0
  local output="$scratch/$module-${cfg%.cfg}.out"

  (cd "$module" && java -XX:+UseParallelGC -cp "$JAR" tlc2.TLC -workers auto \
    -metadir "$scratch/states-$module-${cfg%.cfg}" -config "$cfg" "$module.tla") \
    >"$output" 2>&1 || status=$?

  local verdict
  case "$status" in
    0) verdict=pass ;;
    12 | 13) verdict=violated ;;
    *) verdict="no verdict (TLC status $status)" ;;
  esac

  if [[ "$verdict" == "$expected" ]]; then
    echo "$module/$cfg: $verdict, as it must"
  else
    echo "$module/$cfg: $verdict, expected $expected" >&2
    sed 's/^/    /' "$output" >&2
    failures=$((failures + 1))
  fi
}

run_model() {
  local module=$1
  if [[ ! -f "$module/$module.tla" ]]; then
    echo "$module: no file model/$module/$module.tla" >&2
    failures=$((failures + 1))
    return
  fi

  local kind cfg found
  for kind in Correct Fault Witness; do
    found=0
    for cfg in "$module/$kind"-*.cfg; do
      [[ -f "$cfg" ]] || continue
      found=1
      if [[ "$kind" == Correct ]]; then
        run_config "$module" "${cfg##*/}" pass
      else
        run_config "$module" "${cfg##*/}" violated
      fi
    done
    if (( found == 0 )); then
      echo "$module: no $kind-*.cfg; a model needs one configuration of each kind" >&2
      failures=$((failures + 1))
    fi
  done
}

if (( $# > 0 )); then
  modules=("$@")
else
  modules=()
  for dir in */; do
    [[ -f "$dir${dir%/}.tla" ]] && modules+=("${dir%/}")
  done
fi

if (( ${#modules[@]} == 0 )); then
  echo "model: no model found" >&2
  exit 1
fi

for module in "${modules[@]}"; do run_model "$module"; done

if (( failures > 0 )); then
  echo "model: $failures failed" >&2
  exit 1
fi
