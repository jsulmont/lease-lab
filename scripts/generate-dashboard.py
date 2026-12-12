#!/usr/bin/env python3
"""Writes the two dashboards of the lab from two short lists of panels.

    lab/grafana/dashboards/lab.json          from LAB_PANELS, below
    lab/grafana/dashboards/participant.json  from lab/grafana/participant-panels.json, yours

The script asks the running Grafana to read the files again, so a change shows at once. Without a
running Grafana they are read at its start. Never edit the JSON files or a dashboard in Grafana:
change the list and run this script.

    usage: scripts/generate-dashboard.py [--check]

A panel in a list is an object:

    {"title": "Leases granted per second", "type": "timeseries", "unit": "ops",
     "queries": [{"expr": "rate(lease_grants_total[$__rate_interval])", "legend": "grants"}]}

    title        what the panel shows, as a noun phrase
    type         stat: the last value of one query
                 timeseries: one to four queries over time; more than four series are a table,
                 and no table is offered here, so choose what to show
                 logs: one LogQL query; {job="output", service="worker-a"} is what worker-a prints
    queries      each with `expr` and, in a timeseries, a `legend`
    unit         optional, a Grafana unit: ops, s, ms, bytes, short
    description  optional, shown behind the (i) of the panel
    red_from     optional, stat only: the value from which the number is red; green below it

Write a rate over `$__rate_interval`, which Grafana derives from the scrape interval of 2 s. A
fixed window shorter than 8 s holds too few samples; a long one hides a fault that lasts seconds.

Both dashboards show the faults that `scripts/lab.sh fault` injects as vertical marks.
"""
import base64
import json
import os
import pathlib
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
DASHBOARDS = ROOT / "lab" / "grafana" / "dashboards"
PARTICIPANT_PANELS = ROOT / "lab" / "grafana" / "participant-panels.json"

GRAFANA = os.environ.get("GRAFANA_URL", "http://127.0.0.1:3000")

PROMETHEUS = {"type": "prometheus", "uid": "prometheus"}
LOKI = {"type": "loki", "uid": "loki"}

# Width and height on the grid of 24 columns.
SIZE = {"stat": (4, 4), "timeseries": (12, 8), "logs": (24, 10), "text": (24, 4)}

CHECK = 'receiver="receiver-check"'
UNTAGGED = 'receiver="receiver-untagged"'

LAB_PANELS = [
    {
        "title": "Counter value",
        "type": "stat",
        "description": "The worked example. docs/worked-example.md",
        "queries": [{"expr": "example_counter_value"}],
    },
    {
        "title": "Sink value",
        "type": "stat",
        "description": "What the counter reported to example-sink. It equals the counter's value, or leads it by one after a report whose answer was lost.",
        "queries": [{"expr": 'receiver_reader_value{receiver="example-sink"}'}],
    },
    {
        "title": "Newest sequence",
        "type": "stat",
        "description": "The sequence of the newest record the load source offers.",
        "queries": [{"expr": "load_head"}],
    },
    {
        "title": "Token accepted",
        "type": "stat",
        "description": "The last token receiver-check accepted. -1 until the first write is accepted.",
        "queries": [{"expr": f"receiver_last_token{{{CHECK}}}"}],
    },
    {
        "title": "Reader regressions",
        "type": "stat",
        "description": "Writes to receiver-untagged after which a reader saw a smaller value than before. Stage 2 keeps this at 0.",
        "red_from": 1,
        "queries": [{"expr": f"receiver_reader_regressions_total{{{UNTAGGED}}}"}],
    },
    {
        "title": "Targets down",
        "description": "Processes that Prometheus cannot scrape.",
        "type": "stat",
        "red_from": 1,
        "queries": [{"expr": "count(up == 0) or vector(0)"}],
    },
    {
        "title": "Sequence offered and sequence accepted",
        "type": "timeseries",
        "description": "The distance between the lines is the work not done yet. A flat lower line is a system that makes no progress.",
        "queries": [
            {"expr": "load_head", "legend": "offered by load"},
            {"expr": f"receiver_last_seq{{{CHECK}}}", "legend": "accepted by receiver-check"},
        ],
    },
    {
        "title": "Writes per second at receiver-check, by result",
        "type": "timeseries",
        "unit": "ops",
        "description": "A refused write is a stale token or a sequence that is not new.",
        "queries": [
            {
                "expr": f"sum by (result) (rate(receiver_writes_total{{{CHECK}}}[$__rate_interval]))",
                "legend": "{{result}}",
            }
        ],
    },
    {
        "title": "Token accepted by receiver-check",
        "type": "timeseries",
        "description": "A step is a takeover.",
        "queries": [{"expr": f"receiver_last_token{{{CHECK}}}", "legend": "token"}],
    },
    {
        "title": "Value a reader of receiver-untagged sees",
        "type": "timeseries",
        "description": "The value under the greatest key. A regression that lasts less than a scrape interval of 2 s shows no fall here: the count of regressions is the evidence, not this line.",
        "queries": [{"expr": f"receiver_reader_value{{{UNTAGGED}}}", "legend": "value"}],
    },
    {
        "title": "Witness files",
        "type": "logs",
        "description": "What the given receivers recorded: var/log/*.log",
        "queries": [{"expr": '{job="witness"}'}],
    },
    {
        "title": "What the processes print",
        "type": "logs",
        "queries": [{"expr": '{job="output"}'}],
    },
]

NO_PANELS = {
    "title": "Your panels",
    "type": "text",
    "content": "No panel yet. List yours in `lab/grafana/participant-panels.json` and run `scripts/generate-dashboard.py`; its docstring gives the form.",
}


class Invalid(Exception):
    pass


KEYS = {"title", "type", "queries", "unit", "description", "red_from"}
QUERIES = {"stat": 1, "timeseries": 4, "logs": 1}


def validate(spec, number):
    """Raises Invalid for a panel of a list that does not have the form of the docstring."""
    if not isinstance(spec, dict):
        raise Invalid(f"panel {number}: a panel is an object, not {type(spec).__name__}")
    title, kind = spec.get("title"), spec.get("type")
    if not isinstance(title, str) or not title:
        raise Invalid(f"panel {number}: no title")
    if kind not in QUERIES:
        raise Invalid(f"{title}: type must be stat, timeseries or logs, not {kind!r}")
    unknown = set(spec) - KEYS
    if unknown:
        raise Invalid(f"{title}: unknown keys {sorted(unknown)}")
    for key in ("unit", "description"):
        if key in spec and not isinstance(spec[key], str):
            raise Invalid(f"{title}: {key} is a string")
    if "red_from" in spec and (kind != "stat" or not isinstance(spec["red_from"], (int, float))):
        raise Invalid(f"{title}: red_from is a number, on a stat panel only")

    queries = spec.get("queries")
    if not isinstance(queries, list) or not 1 <= len(queries) <= QUERIES[kind]:
        raise Invalid(f"{title}: a {kind} panel takes a list of 1 to {QUERIES[kind]} queries")
    for query in queries:
        if not isinstance(query, dict) or not isinstance(query.get("expr"), str) or not query["expr"]:
            raise Invalid(f'{title}: a query is an object with a string "expr"')
        if not isinstance(query.get("legend", ""), str) or set(query) - {"expr", "legend"}:
            raise Invalid(f'{title}: a query has "expr" and an optional string "legend"')


def panel(spec, panel_id, x, y):
    kind = spec["type"]
    title = spec["title"]
    width, height = SIZE[kind]
    out = {
        "id": panel_id,
        "type": kind,
        "title": title,
        "gridPos": {"h": height, "w": width, "x": x, "y": y},
    }
    if spec.get("description"):
        out["description"] = spec["description"]

    if kind == "text":
        out["options"] = {"mode": "markdown", "content": spec["content"]}
        return out

    queries = spec["queries"]
    datasource = LOKI if kind == "logs" else PROMETHEUS
    out["datasource"] = datasource
    out["targets"] = [
        {
            "refId": chr(ord("A") + index),
            "expr": query["expr"],
            **({"legendFormat": query["legend"]} if query.get("legend") else {}),
            "datasource": datasource,
        }
        for index, query in enumerate(queries)
    ]

    if kind == "logs":
        out["options"] = {
            "showTime": True,
            "sortOrder": "Descending",
            "wrapLogMessage": True,
            # One or two rows for an event. Without this, Grafana prints a JSON line as one row
            # for each field, and a panel shows two events.
            "prettifyLogMessage": False,
            "enableLogDetails": True,
        }
        return out

    defaults = {"unit": spec.get("unit", "short")}
    if kind == "stat":
        red_from = spec.get("red_from")
        steps = [{"color": "green" if red_from is not None else "text", "value": None}]
        if red_from is not None:
            steps.append({"color": "red", "value": red_from})
        defaults["thresholds"] = {"mode": "absolute", "steps": steps}
        defaults["color"] = {"mode": "thresholds"}
        out["options"] = {
            "reduceOptions": {"calcs": ["lastNotNull"], "fields": "", "values": False},
            "colorMode": "value",
            "graphMode": "none",
            "textMode": "value",
        }
    else:
        defaults["custom"] = {"lineWidth": 1, "fillOpacity": 0, "showPoints": "never"}
        defaults["min"] = None
        out["options"] = {
            "legend": {"displayMode": "list", "placement": "bottom", "showLegend": True},
            "tooltip": {"mode": "multi", "sort": "none"},
        }
    out["fieldConfig"] = {"defaults": defaults, "overrides": []}
    return out


def dashboard(uid, title, other_uid, other_title, specs):
    panels = []
    x = y = row_height = 0
    for index, spec in enumerate(specs, start=1):
        if spec is not NO_PANELS:
            validate(spec, index)
        width, height = SIZE[spec["type"]]
        if x + width > 24:
            x, y, row_height = 0, y + row_height, 0
        panels.append(panel(spec, index, x, y))
        x, row_height = x + width, max(row_height, height)

    return {
        "uid": uid,
        "title": title,
        "tags": ["lab"],
        "schemaVersion": 39,
        "version": 1,
        "refresh": "5s",
        "time": {"from": "now-15m", "to": "now"},
        "timezone": "browser",
        "annotations": {
            "list": [
                {
                    "name": "Faults",
                    "datasource": {"type": "grafana", "uid": "-- Grafana --"},
                    "enable": True,
                    "iconColor": "red",
                    "target": {"type": "tags", "tags": ["fault"], "matchAny": False, "limit": 200},
                }
            ]
        },
        "links": [
            {
                "title": other_title,
                "url": f"/d/{other_uid}",
                "type": "link",
                "icon": "dashboard",
                "targetBlank": False,
            }
        ],
        "panels": panels,
    }


def reload_grafana():
    """Grafana looks for changed files itself, but a change made on the host does not always
    reach it through the file share of a Docker VM: seen with colima on macOS, where Grafana kept
    the old dashboard until it started again."""
    request = urllib.request.Request(
        f"{GRAFANA}/api/admin/provisioning/dashboards/reload",
        method="POST",
        headers={"Authorization": "Basic " + base64.b64encode(b"admin:admin").decode()},
    )
    try:
        with urllib.request.urlopen(request, timeout=10):
            print("Grafana read the dashboards again")
    except OSError as error:
        print(f"note: Grafana at {GRAFANA} did not read the dashboards again: {error}", file=sys.stderr)
        print("note: it reads them when it starts, and scripts/lab.sh up asks it again", file=sys.stderr)


def main():
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] and not check:
        sys.exit(__doc__)

    try:
        own = json.loads(PARTICIPANT_PANELS.read_text())
        if not isinstance(own, list):
            raise Invalid("the file holds a list of panels")
        outputs = {
            DASHBOARDS / "lab.json": dashboard("lab", "Lab", "participant", "Participant", LAB_PANELS),
            DASHBOARDS / "participant.json": dashboard(
                "participant", "Participant", "lab", "Lab", own or [NO_PANELS]
            ),
        }
    except (Invalid, json.JSONDecodeError) as error:
        sys.exit(f"{PARTICIPANT_PANELS.relative_to(ROOT)}: {error}")

    stale = []
    for path, content in outputs.items():
        text = json.dumps(content, indent=2) + "\n"
        if check:
            if not path.exists() or path.read_text() != text:
                stale.append(str(path.relative_to(ROOT)))
        else:
            path.write_text(text)
            print(f"wrote {path.relative_to(ROOT)}")

    if stale:
        sys.exit(f"not what the generator writes: {', '.join(stale)}; run scripts/generate-dashboard.py")
    if check:
        print("the dashboards match their generator")
    else:
        reload_grafana()


if __name__ == "__main__":
    main()
