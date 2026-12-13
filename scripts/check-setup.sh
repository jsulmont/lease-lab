#!/usr/bin/env bash
# Checks that this machine can run the lab. Run it before the week starts.
#
#   scripts/check-setup.sh              what is installed, and whether the lab's ports are free
#   scripts/check-setup.sh --with-lab   also start the lab and ask each MCP server
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fail=0

ok() { printf 'ok    %s\n' "$*"; }
note() { printf 'note  %s\n' "$*"; }
bad() { printf 'FAIL  %s\n' "$*"; fail=1; }

echo "== the host needs Docker, git, curl and python3"
for tool in docker git curl python3; do
  if command -v "$tool" >/dev/null 2>&1; then
    ok "$tool: $("$tool" --version 2>&1 | head -1)"
  else
    bad "$tool is missing"
  fi
done

echo "== Docker"
if docker info >/dev/null 2>&1; then
  if docker compose version >/dev/null 2>&1; then
    ok "docker compose $(docker compose version --short 2>/dev/null)"
  else
    bad "docker compose (version 2) is missing"
  fi
  if docker buildx version >/dev/null 2>&1; then
    ok "docker buildx, which the Dockerfile needs"
  else
    bad "docker buildx is missing; the Dockerfile uses cache mounts"
  fi
  # Docker Desktop, colima and Rancher Desktop run Docker in a VM, which sees only the directories
  # that are shared with it. One that is not shared arrives in a container empty, with no error.
  base="debian:bookworm-slim"
  if ! docker run --rm "$base" true >/dev/null; then
    bad "Docker cannot run a container of $base, the base of the lab image"
  elif docker run --rm -v "$ROOT:/work:ro" "$base" test -f /work/given-files.txt >/dev/null 2>&1; then
    ok "a container sees this directory"
  else
    bad "a container does not see $ROOT: share it with the VM of Docker, or clone below your home directory"
  fi
  memory="$(docker info --format '{{.MemTotal}}' 2>/dev/null || echo 0)"
  if [[ "$memory" =~ ^[0-9]+$ ]] && (( memory >= 7500000000 )); then
    ok "Docker has $((memory / 1000000000)) GB of memory"
  else
    note "Docker has less than 8 GB of memory; the first build and Redpanda may fail"
  fi
else
  bad "the Docker daemon does not answer"
fi

echo "== coding agent"
harness=""
for candidate in claude omp; do
  command -v "$candidate" >/dev/null 2>&1 && harness="$harness $candidate"
done
if [[ -n "$harness" ]]; then
  ok "found:$harness"
else
  note "neither claude nor omp is on PATH; another harness works if it reads AGENTS.md and .mcp.json"
fi

echo "== ports on 127.0.0.1"
if docker ps --format '{{.Label "com.docker.compose.project"}}' 2>/dev/null | grep -qx lease-lab; then
  note "the lab is running and holds its ports; not checked"
elif command -v python3 >/dev/null 2>&1; then
  python3 - <<'PY' || fail=1
import socket
import sys

PORTS = {
    3000: "Grafana", 3100: "Loki", 8000: "Grafana MCP server", 9090: "Prometheus",
    9100: "example-counter", 9101: "example-sink", 9201: "receiver-check",
    9202: "receiver-untagged", 9203: "load", 9301: "lease", 9311: "worker-a", 9312: "worker-b",
}
OPTIONAL = {19092: "Kafka", 15432: "PostgreSQL", 4222: "NATS", 8222: "NATS monitoring"}

def free(port):
    with socket.socket() as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            probe.bind(("127.0.0.1", port))
        except OSError:
            return False
    return True

taken = [f"{port} ({name})" for port, name in PORTS.items() if not free(port)]
maybe = [f"{port} ({name})" for port, name in OPTIONAL.items() if not free(port)]
if maybe:
    print("note  taken, and needed only with a dependency: " + ", ".join(maybe))
if taken:
    print("FAIL  taken by another program: " + ", ".join(taken))
    sys.exit(1)
print(f"ok    all {len(PORTS)} ports of the lab are free")
PY
fi

if [[ ${1:-} == "--with-lab" ]]; then
  echo "== the lab"
  if "$ROOT/scripts/lab.sh" up; then
    ok "scripts/lab.sh up"
    python3 - "$ROOT/.mcp.json" <<'PY' || fail=1
import json
import sys
import urllib.request

failed = False
for name, server in json.load(open(sys.argv[1]))["mcpServers"].items():
    request = urllib.request.Request(
        server["url"],
        data=json.dumps({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                       "clientInfo": {"name": "check-setup", "version": "0"}},
        }).encode(),
        headers={"content-type": "application/json",
                 "accept": "application/json, text/event-stream"},
    )
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            response.read()
        print(f"ok    MCP server {name} answers at {server['url']}")
    except OSError as error:
        print(f"FAIL  MCP server {name} at {server['url']}: {error}")
        failed = True
sys.exit(1 if failed else 0)
PY
  else
    bad "scripts/lab.sh up failed"
  fi
fi

echo
if (( fail )); then
  echo "this machine is not ready: see the lines marked FAIL"
  exit 1
fi
echo "this machine is ready"
