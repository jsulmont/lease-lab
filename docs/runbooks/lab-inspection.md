# Lab inspection

How to ask the running lab what it holds. Each question names the MCP tool that answers it, the metric, and the witness.

<!-- given:start -->
This part covers the given processes and the lab itself. Do not change it; add your part below the end marker.

The MCP servers have the names of the services: `example-counter`, `example-sink`, `receiver-check`, `receiver-untagged`, `load`. `lab-grafana` is the Grafana MCP server; it answers for metrics (Prometheus) and logs (Loki). `.mcp.json` registers them all.

## Is the lab up?

- `scripts/lab.sh ps` lists the services and their state.
- Prometheus, through `lab-grafana`: `up` has one series per process, with the value 1. `count(up == 0)` is the panel "Targets down".
- Grafana is at http://127.0.0.1:3000, with `admin` / `admin`.

## Which token did `receiver-check` last accept?

- Tool `which_token_did_the_receiver_last_accept` of `receiver-check`: the last write accepted, with its token, sequence, value and writer, and the counts of accepted and refused writes.
- Metrics `receiver_last_token{receiver="receiver-check"}` and `receiver_last_seq{receiver="receiver-check"}`.
- Witness `var/log/receiver-check.log`: the last line with `"event":"write"` and `"accepted":true`.

## What did `receiver-check` refuse, and from whom?

- Witness: the lines with `"accepted":false`. `writer` is the service that sent the write. In Loki: `{job="witness", filename=~".*receiver-check.log"} | json | accepted="false"`.
- Metric `receiver_writes_total{receiver="receiver-check", result="refused"}`.

## What does a reader of `receiver-untagged` see?

- Tool `what_does_a_reader_see` of `receiver-untagged`: the greatest key and its value, the counts of keys and writes, and the count of regressions.
- Tool `which_entries_does_the_receiver_hold`: one page of entries in key order, each with the token, the sequence and the writer of its last write.
- Metrics `receiver_reader_value{receiver="receiver-untagged"}` and `receiver_reader_regressions_total{receiver="receiver-untagged"}`.
- Witness `var/log/receiver-untagged.log`: each `write` line has `reader_before`, `reader_after` and `regressed`.

## What is the load source offering?

- Tool `what_is_the_load_source_offering` of `load`: the newest sequence, the rate, the time of its start.
- Metric `load_head`.

## Which faults were injected, and when?

- The annotations with the tag `fault` in Grafana; both dashboards draw them as vertical marks.
- For a hold: the lines `"event":"hold"` and `"event":"release"` in both witness files, and `held_writers` in the answer of the two receiver tools.

## What did a process print?

- Loki: `{job="output", service="receiver-check"}`. Every service of the lab has the label `service`, yours included.
- `scripts/lab.sh logs <service>` follows the same output.

## What does the counter of the worked example hold?

- Tool `what_is_the_counter_value` of `example-counter`; metric `example_counter_value`.
- Witness `var/log/example-sink.log`, and the tool `what_does_a_reader_see` of `example-sink`.

## What looks like a fault and is by design?

- `receiver_last_token` and `receiver_last_seq` are -1 until `receiver-check` accepts its first write.
- Every given process keeps its state in memory, and after a start it holds nothing. Only the receivers write a witness file: `receiver-check`, `receiver-untagged` and `example-sink`. Each adds a `start` line when it starts. `load` and `example-counter` write no file.
- The properties are evaluated per run. A run is what follows the last `start` line of `var/log/receiver-check.log`. `scripts/lab.sh new-run` starts all processes again at once, so that the run of every file begins at the same time.
- `scripts/lab.sh up` starts a process again only when its image or its configuration changed. A lease service that starts again alone issues low tokens to a receiver that remembers a high one, and every write is refused: begin a new run.
- A refusal by `receiver-check` is not a fault. After a takeover it is the receiver doing its work.
- `receiver-untagged` never refuses. A regression there is not a fault of the receiver.
- While the lab holds the writes of a worker, its requests get no answer until the release. A second hold adds a worker; one release releases the writes of all.
- `scripts/lab.sh test` pauses and resumes `example-counter` once, to test the helper through which a test asks for a fault. Both marks appear on the dashboards.
- A write from the host, and not from a service of the lab, has `"writer":null`.
- `load_head` starts at 0, and `GET /records` returns an empty list until the first record is on offer.
- After a restart of `example-counter` its value is 0 and the sink still holds the last value. The next tick makes the reader of the sink go back; `docs/worked-example.md` says why the example leaves this out.
- The witness files grow until `scripts/lab.sh reset` deletes them.
<!-- given:end -->

## Your processes

Add one section per question, in the form above: the tool and its server, the metric, the witness. End with what looks like a fault in your processes and is by design.
