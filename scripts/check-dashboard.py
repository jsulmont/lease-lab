#!/usr/bin/env python3
"""Evaluates every Prometheus query of the two dashboards against the running lab.

A query that returns no series fails, and so does a scrape target that does not answer. A LogQL
query of a logs panel is not evaluated: a process that printed nothing is no defect. A query that
returns a value can still draw a panel that misleads: look at a panel you add or change.

    usage: scripts/check-dashboard.py [--strict]

    --strict   also fail when the participant dashboard has no Prometheus query, or when lease,
               worker-a or worker-b is no scrape target
"""
import json
import os
import pathlib
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
PROMETHEUS = os.environ.get("PROMETHEUS_URL", "http://127.0.0.1:9090")
DASHBOARDS = ["lab.json", "participant.json"]
# The names and the ports that docs/requirement.md fixes for the processes of the participant.
PARTICIPANT_TARGETS = ["lease:9301", "worker-a:9311", "worker-b:9312"]

# What Grafana puts in place of its variables. The values only have to make the query valid.
VARIABLES = {
    "$__rate_interval": "1m",
    "$__interval": "15s",
    "$__range": "15m",
    "${__rate_interval}": "1m",
    "${__interval}": "15s",
    "${__range}": "15m",
}


def query(expr):
    url = f"{PROMETHEUS}/api/v1/query?" + urllib.parse.urlencode({"query": expr})
    try:
        with urllib.request.urlopen(url, timeout=10) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        try:
            return json.load(error)
        except ValueError:
            return {"status": "error", "error": str(error)}
    except (urllib.error.URLError, TimeoutError, ValueError) as error:
        return {"status": "error", "error": str(error)}


def series(result):
    return result.get("data", {}).get("result") or []


def query_until_data(expr, timeout=10.0):
    """A series appears with the first scrape after its process starts."""
    deadline = time.monotonic() + timeout
    while True:
        result = query(expr)
        if series(result) or result.get("status") != "success" or time.monotonic() >= deadline:
            return result
        time.sleep(1)


def panels(container):
    for panel in container.get("panels", []):
        yield panel
        yield from panels(panel)


def prometheus_queries(dashboard):
    for panel in panels(dashboard):
        for target in panel.get("targets", []):
            datasource = target.get("datasource") or panel.get("datasource") or {}
            if target.get("expr") and datasource.get("type", "prometheus") == "prometheus":
                yield panel.get("title", "untitled"), target["expr"]


def main():
    strict = sys.argv[1:] == ["--strict"]
    if sys.argv[1:] and not strict:
        sys.exit(__doc__)

    failures = []
    checked = 0
    for name in DASHBOARDS:
        dashboard = json.loads((ROOT / "lab" / "grafana" / "dashboards" / name).read_text())
        found = list(prometheus_queries(dashboard))
        if not found and name == "participant.json":
            message = "participant.json: no Prometheus query; list your panels in lab/grafana/participant-panels.json"
            if strict:
                failures.append(message)
            else:
                print(f"note: {message}")
        for title, expr in found:
            checked += 1
            evaluated = expr
            for variable, value in VARIABLES.items():
                evaluated = evaluated.replace(variable, value)
            result = query_until_data(evaluated)
            if result.get("status") != "success":
                failures.append(f"{name}: {title}: {expr}: {result.get('error', 'no answer')}")
            elif not series(result):
                failures.append(f"{name}: {title}: {expr}: no series")
            else:
                print(f"ok: {name}: {title}")

    if not series(query_until_data("up")):
        failures.append("Prometheus has no scrape target; is the lab up?")
    if strict:
        scraped = {target["metric"].get("instance") for target in series(query('up{job="participant"}'))}
        for instance in PARTICIPANT_TARGETS:
            if instance not in scraped:
                failures.append(f"{instance} is no scrape target; list it in lab/prometheus/participant.yml")
    for target in series(query("up == 0")):
        labels = target["metric"]
        failures.append(f"scrape target down: {labels.get('instance', '?')} (job {labels.get('job', '?')})")

    if failures:
        print("dashboard check failed:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print(f"dashboard check passed: {checked} Prometheus queries return series, every scrape target answers")
    return 0


if __name__ == "__main__":
    sys.exit(main())
