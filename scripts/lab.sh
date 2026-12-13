#!/usr/bin/env bash
# The one script of the lab. It needs Docker, git, curl and python3 on the host, and nothing else:
# the toolchain, the model checker and the tests run in a container.
#
# It runs with the bash 3.2 of macOS: no mapfile, no associative array, no "${empty[@]}".
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMPOSE=(docker compose -f "$ROOT/lab/compose.yaml" -f "$ROOT/lab/compose.participant.yaml")
NETWORK="lease-lab_default"
LAB_IMAGE="lease-lab:local"
TOOLS_IMAGE="lease-lab-tools:local"
GRAFANA="http://127.0.0.1:3000"
FAULT_DIR="$ROOT/var/fault"
DEPENDENCIES="lab/dependencies.participant.txt"

usage() {
  cat <<'EOF'
usage: scripts/lab.sh <command> [arguments]

the lab
  up [--with kafka,postgres,nats]   build the image from the working tree and start the lab;
                                    without --with, the dependencies are those that
                                    lab/dependencies.participant.txt names
  down                              stop the lab; its data stays
  reset                             stop the lab and delete its data and the witness files
  new-run                           start the given processes and yours again, with empty state
  ps                                the state of each service
  logs [service ...]                follow what the services print

faults, each marked on the dashboards; a worker is worker-a or worker-b
  fault pause|resume <worker>       stop and continue a process where it is: Docker freezes its
                                    cgroup, and the process receives no signal
  fault kill <worker>               end a process at once (SIGKILL)
  fault restart <worker>            start a process again
  fault hold <worker>               both receivers hold the writes of this worker, and of those
                                    held before, ...
  fault release                     ... until here, as a network that delays them

checks, in the tools container
  check                             formatting, lints, unit tests, features, dashboards
  test                              every test, with those that need the lab; the lab must be up.
                                    A test asks for a fault with support::fault
  model [Module ...]                check the models with TLC
  tools <command ...>               any command there, for example: tools cargo add tokio-postgres

other
  check-dashboard [--strict]        evaluate every Prometheus query of the dashboards against the lab
  mcp                               print the registration of the MCP servers
EOF
}

die() {
  echo "lab: $*" >&2
  exit 1
}

wait_http() {
  local url=$1 timeout=${2:-60} start=$SECONDS
  while ! curl -fsS -o /dev/null "$url" 2>/dev/null; do
    (( SECONDS - start < timeout )) || return 1
    sleep 1
  done
}

wait_healthy() {
  local service=$1 timeout=${2:-120} start=$SECONDS id status
  while true; do
    id="$("${COMPOSE[@]}" ps -q "$service" 2>/dev/null || true)"
    status=""
    if [[ -n "$id" ]]; then
      status="$(docker inspect -f '{{.State.Health.Status}}' "$id" 2>/dev/null || true)"
    fi
    [[ "$status" == "healthy" ]] && return 0
    (( SECONDS - start < timeout )) || return 1
    sleep 1
  done
}

mcp_json() {
  python3 - "$ROOT" <<'PY'
import json
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
servers = {
    name: {"type": "http", "url": f"http://127.0.0.1:{port}/mcp"}
    for name, port in [
        ("lab-grafana", 8000),
        ("example-counter", 9100),
        ("example-sink", 9101),
        ("receiver-check", 9201),
        ("receiver-untagged", 9202),
        ("load", 9203),
    ]
}
manifest = root / "lab" / "mcp.participant.json"
extra = json.loads(manifest.read_text()) if manifest.exists() else {}
for name, config in extra.get("mcpServers", {}).items():
    if name in servers:
        sys.exit(f"lab/mcp.participant.json: the name {name} belongs to the lab")
    servers[name] = config
print(json.dumps({"mcpServers": servers}, indent=2))
PY
}

# A mark on the dashboards. Both carry an annotation query for the tag `fault`.
annotate() {
  curl -fsS -o /dev/null -u admin:admin -X POST "$GRAFANA/api/annotations" \
    -H 'content-type: application/json' \
    -d "{\"text\":\"$1\",\"tags\":[\"fault\"]}" 2>/dev/null ||
    echo "lab: Grafana did not take the annotation" >&2
}

# The Grafana MCP server reads Grafana with the token of a service account that can only view.
ensure_grafana_token() {
  local env_file="$ROOT/lab/.env" token="" account_id=""

  if [[ -f "$env_file" ]]; then
    # shellcheck disable=SC1090
    source "$env_file"
    token="${GRAFANA_SERVICE_ACCOUNT_TOKEN:-}"
  fi
  if [[ -n "$token" ]] && curl -fsS -o /dev/null \
    -H "Authorization: Bearer $token" "$GRAFANA/api/search?limit=1" 2>/dev/null; then
    return
  fi

  account_id="$(curl -fsS -u admin:admin "$GRAFANA/api/serviceaccounts/search?query=lab-mcp" |
    python3 -c 'import json,sys; found=json.load(sys.stdin).get("serviceAccounts") or []; print(found[0]["id"] if found else "")')"
  if [[ -z "$account_id" ]]; then
    account_id="$(curl -fsS -u admin:admin -X POST "$GRAFANA/api/serviceaccounts" \
      -H 'content-type: application/json' -d '{"name":"lab-mcp","role":"Viewer"}' |
      python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])')"
  fi
  # A token name is taken for as long as Grafana keeps its data.
  token="$(curl -fsS -u admin:admin -X POST "$GRAFANA/api/serviceaccounts/$account_id/tokens" \
    -H 'content-type: application/json' -d "{\"name\":\"lab-$(date +%s)\"}" |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["key"])')"

  (umask 077 && printf 'GRAFANA_SERVICE_ACCOUNT_TOKEN=%s\n' "$token" > "$env_file")
}

wait_given() {
  wait_http "http://127.0.0.1:9100/health" || die "example-counter did not start"
  wait_http "http://127.0.0.1:9101/health" || die "example-sink did not start"
  wait_http "http://127.0.0.1:9201/health" || die "receiver-check did not start"
  wait_http "http://127.0.0.1:9202/health" || die "receiver-untagged did not start"
  wait_http "http://127.0.0.1:9203/health" || die "load did not start"
}

cmd_up() {
  local with="" from="" name profiles=() optional=()

  while (( $# > 0 )); do
    case "$1" in
      --with)
        (( $# >= 2 )) || die "--with needs a list: kafka,postgres,nats"
        with=$2
        from="--with"
        shift 2
        ;;
      *) die "unknown option of up: $1" ;;
    esac
  done
  # A delivery is checked with a plain `up`, so the file must name what the design needs.
  if [[ -z "$from" && -f "$ROOT/$DEPENDENCIES" ]]; then
    with="$(sed 's/#.*//' "$ROOT/$DEPENDENCIES")"
    from="$DEPENDENCIES"
  fi
  for name in ${with//,/ }; do
    case "$name" in
      kafka) profiles+=(--profile kafka); optional+=(redpanda) ;;
      postgres) profiles+=(--profile postgres); optional+=(postgres) ;;
      nats) profiles+=(--profile nats); optional+=(nats) ;;
      *) die "unknown dependency in $from: $name (kafka, postgres, nats)" ;;
    esac
  done

  mkdir -p "$ROOT/var/log"
  docker build --target lab -t "$LAB_IMAGE" "$ROOT"
  "${COMPOSE[@]}" ${profiles[@]+"${profiles[@]}"} up -d --remove-orphans

  wait_given
  wait_http "http://127.0.0.1:9090/-/ready" || die "Prometheus did not start"
  wait_http "http://127.0.0.1:3100/ready" 120 || die "Loki did not start"
  wait_http "$GRAFANA/api/health" 120 || die "Grafana did not start"
  # A Grafana that ran already may hold an old dashboard: a file changed on the host does not
  # always reach it through the file share of a Docker VM.
  curl -fsS -o /dev/null -u admin:admin -X POST \
    "$GRAFANA/api/admin/provisioning/dashboards/reload" ||
    echo "lab: Grafana did not read the dashboards again" >&2
  for name in ${optional[@]+"${optional[@]}"}; do
    wait_healthy "$name" || die "$name did not become healthy"
  done

  ensure_grafana_token
  "${COMPOSE[@]}" --profile mcp up -d mcp-grafana
  wait_http "http://127.0.0.1:8000/healthz" ||
    echo "lab: the Grafana MCP server did not report ready" >&2

  mcp_json > "$ROOT/.mcp.json.new" || {
    rm -f "$ROOT/.mcp.json.new"
    die ".mcp.json is not written; see the message above"
  }
  mv "$ROOT/.mcp.json.new" "$ROOT/.mcp.json"

  cat <<EOF

the lab is up
  Grafana             $GRAFANA   admin / admin; dashboards Lab and Participant
  Prometheus          http://127.0.0.1:9090
  Loki                http://127.0.0.1:3100
  example-counter     http://127.0.0.1:9100   example-sink  http://127.0.0.1:9101
  receiver-check      http://127.0.0.1:9201
  receiver-untagged   http://127.0.0.1:9202
  load                http://127.0.0.1:9203
  witness files       var/log/*.log
  MCP servers         .mcp.json, written now; start your coding agent again to load it
EOF
  case " ${optional[*]-} " in *" redpanda "*) echo "  Kafka (Redpanda)    redpanda:9092 in the lab, 127.0.0.1:19092 from the host" ;; esac
  case " ${optional[*]-} " in *" postgres "*) echo "  PostgreSQL          postgres:5432 in the lab, 127.0.0.1:15432 from the host; lab / lab, database lab" ;; esac
  case " ${optional[*]-} " in *" nats "*) echo "  NATS, JetStream     nats:4222 in the lab, 127.0.0.1:4222 from the host" ;; esac

  local size
  size="$(du -sk "$ROOT/var/log" | cut -f1)"
  if (( size > 512000 )); then
    echo "lab: var/log holds $((size / 1024)) MiB of witness files; scripts/lab.sh reset deletes them" >&2
  fi
}

cmd_down() {
  (( $# == 0 )) || die "down takes no argument; scripts/lab.sh reset also deletes the data"
  "${COMPOSE[@]}" --profile "*" down --remove-orphans
}

cmd_reset() {
  "${COMPOSE[@]}" --profile "*" down --remove-orphans -v
  # The containers wrote the witness files; where Docker runs as root, the files are root's.
  if ! rm -f "$ROOT"/var/log/*.log 2>/dev/null; then
    docker run --rm -v "$ROOT/var/log:/logs" "$LAB_IMAGE" sh -c 'rm -f /logs/*.log'
  fi
  echo "the lab is stopped; its data and the witness files are deleted"
}

# A run is what the witness files hold after the last `start` event. Every process of the lab
# image keeps its state in memory, so starting them all again begins a run with empty state.
cmd_new_run() {
  local services
  services="$("${COMPOSE[@]}" config --format json | python3 -c '
import json, sys
services = json.load(sys.stdin)["services"]
print(" ".join(name for name, service in services.items() if service.get("image") == sys.argv[1]))
' "$LAB_IMAGE")"
  # shellcheck disable=SC2086
  "${COMPOSE[@]}" --profile "*" up -d --force-recreate $services
  wait_given
  annotate "new run"
  echo "a new run has begun: $services"
}

cmd_fault() {
  local action=${1:-} target=${2:-} id state="" port
  local usage="usage: lab.sh fault pause|resume|kill|restart|hold <worker>, fault release"

  # The faults of the exercise go into the two workers and into nothing else. The counter of the
  # worked example is a target too: the given tests inject a fault into a process that is no
  # part of the exercise.
  case "$action:$target" in
    pause:worker-[ab] | resume:worker-[ab] | kill:worker-[ab] | restart:worker-[ab]) ;;
    pause:example-counter | resume:example-counter | kill:example-counter | restart:example-counter) ;;
    hold:worker-[ab] | release:) ;;
    pause:?* | resume:?* | kill:?* | restart:?* | hold:?*)
      die "a fault goes into worker-a or worker-b, not into $target"
      ;;
    *) die "$usage" ;;
  esac

  case "$action" in
    pause | resume | kill | restart)
      id="$("${COMPOSE[@]}" ps -a -q "$target")"
      [[ -n "$id" ]] || die "$target has no container: scripts/lab.sh up"
      state="$(docker inspect -f '{{.State.Status}}' "$id")"
      ;;
  esac

  # A pause, a resume or a kill of a process that is stopped changes nothing. It gets no mark,
  # since a mark names a fault that happened, and it is no error, so that a schedule of faults
  # goes on.
  case "$action:$state" in
    pause:running | pause:paused | resume:running | resume:paused | kill:running | kill:paused) ;;
    pause:* | resume:* | kill:*)
      echo "lab: $target is $state: nothing to $action, and nothing is marked" >&2
      return 0
      ;;
  esac

  case "$action" in
    pause)
      [[ "$state" == running ]] || die "$target is paused already"
      "${COMPOSE[@]}" pause "$target"
      ;;
    resume)
      [[ "$state" == paused ]] || die "$target is not paused"
      "${COMPOSE[@]}" unpause "$target"
      ;;
    kill) "${COMPOSE[@]}" kill "$target" ;;
    restart)
      if [[ "$state" == running || "$state" == paused ]]; then
        "${COMPOSE[@]}" restart "$target"
      else
        "${COMPOSE[@]}" start "$target"
      fi
      ;;
    hold)
      for port in 9201 9202; do
        curl -fsS -o /dev/null -X POST "http://127.0.0.1:$port/fault/hold" \
          -H 'content-type: application/json' -d "{\"writer\":\"$target\"}" ||
          die "the receiver on port $port did not take the hold"
      done
      ;;
    release)
      for port in 9201 9202; do
        curl -fsS -o /dev/null -X POST "http://127.0.0.1:$port/fault/release" ||
          die "the receiver on port $port did not take the release"
      done
      ;;
  esac

  annotate "$action${target:+ $target}"
}

# Runs a command in the tools container, as the user of the host, in the working tree.
tools() {
  local options=() quiet=()

  if docker image inspect "$TOOLS_IMAGE" >/dev/null 2>&1; then
    quiet=(-q)
  else
    echo "lab: building the tools image; the first build takes a few minutes" >&2
  fi
  docker build ${quiet[@]+"${quiet[@]}"} --target tools -t "$TOOLS_IMAGE" "$ROOT" >/dev/null

  if [[ -t 0 && -t 1 ]]; then
    options+=(-it)
  fi
  if [[ -n "${LAB_TOOLS_NETWORK:-}" ]]; then
    options+=(--network "$LAB_TOOLS_NETWORK" -e LAB_IN_NETWORK=1)
  fi
  docker run --rm --init ${options[@]+"${options[@]}"} \
    --user "$(id -u):$(id -g)" \
    -v "$ROOT:/work" \
    -v lease-lab-tools-cache:/cache \
    "$TOOLS_IMAGE" "$@"
}

# The tests run in the tools container, which has no Docker. support::fault of
# tests/support/mod.rs leaves a request in var/fault/: a file <id>.request with the arguments of
# `fault`. This loop runs on the host while the tests run. It injects each fault with this script,
# in a process of its own, and answers with the output in <id>.ok or <id>.failed.
serve_faults() {
  local request id action target output answer
  while true; do
    for request in "$FAULT_DIR"/*.request; do
      [[ -f "$request" ]] || continue
      id="$(basename "$request" .request)"
      action="" target=""
      read -r action target < "$request" || true
      rm -f "$request"
      answer=ok
      output="$("$ROOT/scripts/lab.sh" fault "$action" ${target:+"$target"} 2>&1)" || answer=failed
      printf '%s\n' "$output" > "$FAULT_DIR/$id.answer"
      mv "$FAULT_DIR/$id.answer" "$FAULT_DIR/$id.$answer"
    done
    sleep 0.2
  done
}

stop_faults() {
  kill "$FAULT_SERVER" 2>/dev/null || true
  rm -rf "$FAULT_DIR"
}

cmd_test() {
  docker network inspect "$NETWORK" >/dev/null 2>&1 || die "the lab is not up: scripts/lab.sh up"
  # A request that an interrupted run left would be injected into this one.
  rm -rf "$FAULT_DIR"
  mkdir -p "$FAULT_DIR"
  serve_faults </dev/null &
  FAULT_SERVER=$!
  trap stop_faults EXIT
  LAB_TOOLS_NETWORK="$NETWORK" tools cargo test --all-features -- --include-ignored "$@"
}

cmd_tools() {
  (( $# > 0 )) || die "usage: lab.sh tools <command ...>"
  tools "$@"
}

command=${1:-help}
(( $# > 0 )) && shift

case "$command" in
  up) cmd_up "$@" ;;
  down) cmd_down "$@" ;;
  reset) cmd_reset ;;
  new-run) cmd_new_run ;;
  ps | status) "${COMPOSE[@]}" --profile "*" ps ;;
  logs) "${COMPOSE[@]}" --profile "*" logs -f --tail=200 "$@" ;;
  fault) cmd_fault "$@" ;;
  check) tools scripts/check.sh ;;
  test) cmd_test "$@" ;;
  model) tools model/run.sh "$@" ;;
  tools) cmd_tools "$@" ;;
  check-dashboard) python3 "$ROOT/scripts/check-dashboard.py" "$@" ;;
  mcp) mcp_json ;;
  help | --help | -h) usage ;;
  *) die "unknown command: $command; scripts/lab.sh help" ;;
esac
