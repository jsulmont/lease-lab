# The exercise: a leased single writer

You build a lease service and two workers. The lab gives you two receivers, a load source, the faults and the observability around them. The properties below are fixed; the design is yours.

## Terms

- A **lease** is the right to write, granted to one worker for a limited time.
- A **fencing token** is an integer that the lease service issues with a lease. A later lease has a greater token. The worker sends the token with each write, and a receiver that checks it refuses a write under a token lower than one it has accepted.
- A **takeover** is the grant of the lease to the worker that did not hold it.
- A **read path** is a way to read one piece of state from the running process that owns it.
- A **witness** is evidence that the program under test did not produce. Here it is what the given receivers recorded.
- A **run** is what happens between one start of `receiver-check` and the next. Every property is evaluated over one run. `scripts/lab.sh new-run` begins one.

## The defect

A worker holds the lease and is paused for longer than the lease lasts. The lease service grants the lease to the other worker, which writes. The first worker resumes and completes a write that it had begun. It still believes that it holds the lease.

No worker can exclude this. Between its last look at the lease and its write, a pause of any length fits. So the check moves to the resource. `receiver-check` refuses the late write, because its token is stale. `receiver-untagged` cannot refuse. There the late write must do no harm, and whether it does depends on what the worker writes and under which key.

## The given processes

Inside the lab network a process has its service name as host name. From the host it is at `127.0.0.1` with the same port. Each serves `GET /health`, `GET /metrics`, `GET /state` and, in the lab build, `POST /mcp`. Each keeps its state in memory.

### `load`, port 9203

`GET /records?from=<seq>&count=<n>` returns the records from the sequence `from` on, in order: `[{"seq": 1, "value": 38}, {"seq": 2, "value": 75}]`. Sequences start at 1. `count` is 100 by default and at most 1000. The answer ends at the newest record on offer, so it can be empty. The source offers 5 new records per second. The value of a record is an integer from 1 to 101 and never changes.

The **running total** after the record `s`, written T(s), is the sum of the values of the records 1 to `s`.

### `receiver-check`, port 9201

`POST /write` with `{"token": 3, "seq": 41, "value": 2103}` answers 200 with `{"accepted": true}` or 409 with `{"accepted": false}`. The receiver accepts a write when its token is greater than the last token accepted, or when the token is the same and the sequence is greater than the last sequence accepted. Under a new token it accepts any sequence. `src/fence.rs` is the rule. A token is an integer from 0 on.

`GET /state` returns the last write accepted and the counts of accepted and refused writes.

### `receiver-untagged`, port 9202

`POST /write` with `{"key": 41, "value": 2103, "token": 3, "seq": 41}` always answers 200. The receiver keeps the last value written under each key. A key is any integer, and you choose it. The receiver records the token and the sequence and checks neither.

A **reader** of this receiver takes the value under the greatest key. `GET /state` returns what a reader sees. `GET /entries?from=<key>&count=<n>` returns the entries in key order.

### What the receivers record

Each receiver appends one JSON line per event to `var/log/<name>.log`. A `start` line marks its start, and a `hold` and a `release` line mark that fault. A `write` line holds the fields of the request and the time; `receiver-check` adds `accepted`, and `receiver-untagged` adds what a reader saw before and after the write, and `regressed`, which is true when the reader's value became smaller. These two files are the witness.

A receiver does not ask a worker for its name. It takes the address that a write came from, asks the lab's DNS which service owns it, and records that service as `writer`. Your code cannot set it. For this reason the workers are the services `worker-a` and `worker-b`.

An answer of 500 means that the receiver could not record the write. The write did not take effect.

### The faults

The lab injects faults into the two workers and into nothing else. Each leaves a mark on both dashboards.

- `scripts/lab.sh fault pause <worker>` stops the process where it is, and `fault resume <worker>` continues it.
- `scripts/lab.sh fault kill <worker>` ends the process at once, and `fault restart <worker>` starts it again.
- `scripts/lab.sh fault hold <worker>` makes both receivers hold the writes of that worker, and `fault release` makes them decide the held writes. A second hold adds a worker, and one release releases the writes of all. A held write is decided at the release, not at its arrival, even when its sender has stopped waiting for the answer. Writes released together are decided in no defined order. This is the late write of the defect, produced on purpose: a pause alone produces it only when it falls between the look at the lease and the write.

The routes `POST /fault/hold` and `POST /fault/release` of the receivers belong to `scripts/lab.sh`. Your code does not call them.

An integration test injects a fault with `support::fault` of `tests/support/mod.rs`. `scripts/lab.sh test` runs the tests in a container that has no Docker, so the helper passes the request to the script on the host, which injects the fault and marks it as it does for you.

## What you build

| Service | Port | Role |
|---|---|---|
| `lease` | 9301 | Grants the lease to one worker at a time, with a fencing token and an expiry time |
| `worker-a` | 9311 | Competes for the lease; while it holds the lease, it applies the records |
| `worker-b` | 9312 | The same program as `worker-a` |

The names and the ports are fixed. Each process serves `GET /health` and `GET /metrics`, and `POST /mcp` in the lab build.

The worker that holds the lease reads the records from `load` in order. For each record `s` it writes to `receiver-check` its token, the sequence `s` and the value T(s).

These files are yours. `given-files.txt` lists the given files, which stay unchanged.

| File | Contents |
|---|---|
| `src/bin/<name>.rs`, new modules in `src/`, `src/lib.rs`, `Cargo.toml`, `Cargo.lock` | Your programs and their dependencies. The image holds every binary of the package |
| `lab/compose.participant.yaml` | Your services; the file holds a form to start from |
| `lab/dependencies.participant.txt` | The dependencies that your design uses; `scripts/lab.sh up` starts them |
| `lab/prometheus/participant.yml` | Your scrape targets |
| `lab/mcp.participant.json` | Your MCP servers, under the names of your services |
| `lab/grafana/participant-panels.json`, `lab/grafana/dashboards/participant.json` | Your panels, and the dashboard that `scripts/generate-dashboard.py` writes from them |
| `tests/<name>.rs` | Your integration tests |
| `model/<Module>/` | Your model, its configurations and its `README.md` |
| `docs/questions.md`, `docs/log.md`, `docs/adrs/`, and `docs/runbooks/lab-inspection.md` below its marker | Your documents |

The image has `cmake`, `pkg-config`, and the headers of OpenSSL and zlib for a dependency with C parts. If yours needs more, ask the organiser; do not change the `Dockerfile`.

## The properties

They hold in every run, under every schedule of the faults above.

### Stage 1: the lease

1. **One worker per token.** All writes that carry one token, at either receiver, accepted or refused, come from one worker.
2. **Order under a token.** Under one token, each sequence that `receiver-check` accepts is one more than the sequence it accepted before under that token.
3. **Values.** Every write that `receiver-check` accepts carries T(s) for its sequence `s`.
4. **Progress.** In every interval of 30 s in which at least one worker runs unpaused and the lab holds no writes, `receiver-check` accepts a write.

No property says that a worker without a lease does not write; the section on the defect says why none can. The guarantee comes from the receiver: once it has accepted a write under a token, it accepts nothing under a lower token. With property 1, a write of the previous holder is therefore refused once the receiver has accepted a write of the new holder. One that arrives before that is still accepted, which is why property 8 lets the new holder repeat a record.

### Stage 2: the receiver that cannot refuse

After each record, the holder also publishes the running total to `receiver-untagged`.

5. **A reader never goes back.** No write to `receiver-untagged` makes the value that a reader sees smaller: `regressed` is false in every `write` line of its file.
6. **A reader sees a total.** After every write, the value that a reader sees is T(s) for some `s`.
7. **A reader follows.** In every interval of property 4, the value that a reader sees grows.

### Stage 3: takeover without loss

8. **No record skipped.** The first sequence that `receiver-check` accepts in a run is 1. The first sequence that it accepts under a new token is the greatest sequence accepted before, or the one after it.

With property 2 this means that every record is accepted once, and once more for each takeover that fell on it: each new token whose first accepted sequence is that record. One takeover gives two acceptances. More than one takeover can fall on the same record, and then the record is accepted more than twice.

Only stage 1 is required. A later stage includes the earlier ones.

## The read path

Write the questions that someone will ask of the running system, each about one identifier at one time. Then make each answer readable from the process that owns the state, and bind it as an MCP tool whose name is the question. The given processes have theirs: `which_token_did_the_receiver_last_accept`, `what_does_a_reader_see`, `which_entries_does_the_receiver_hold`, `what_is_the_load_source_offering`.

Your processes answer at least these:

- Who holds the lease, under which token, and until when? The lease service answers.
- Does this worker believe that it holds the lease, under which token, and until when? Each worker answers.
- Which record did this worker write last, and with which total? Each worker answers.

A tool reads and changes nothing, and it bounds its answer. The binding sits behind the cargo feature `debug-mcp`; `src/mcp.rs` is the binding, and the given processes show its use.

## The model

Model your lease protocol in TLA+ before you write it: two workers, the lease service and `receiver-check`. Expiry is an action that the lease service may take at any time, so the model needs no clock. A pause needs no action either: between two steps of one worker, the others may take any number of steps. For this, the look at the lease and the write are two steps.

A model has three kinds of configuration, and `scripts/lab.sh model` checks that each gives the verdict of its kind:

- `Correct-*` state the design, with the faults of its environment, and must pass.
- `Fault-*` each remove one rule of the design and must violate a property. One that passes marks a rule with no demonstrated need: report it.
- `Witness-*` each claim that something useful never happens, and must be violated. They show that the properties do not hold only because nothing happens. "The lease never changes hands" and "`receiver-check` never refuses a write" are such claims.

The model is the directory `model/<Module>/`. Its `README.md` states what is not modelled. `model/Counter/` is the model of the worked example.

## The rules

- **The properties are fixed, the design is free.** Each design decision is an ADR in `docs/adrs/`, the choice of a dependency included.
- **A dependency stores; it does not decide.** Your lease service grants the lease. An advisory lock or a compare-and-set of a database, a broker or a cache is already a lease, so it is not yours. This rule overrides "prefer the smallest change"; it is a constraint of the exercise.
- **No dependency is a valid choice for stage 1.** `scripts/lab.sh up --with kafka,postgres,nats` starts the ones on offer. Name those that your design uses in `lab/dependencies.participant.txt`. Without `--with`, `scripts/lab.sh up` starts the ones named there, and your delivery is checked that way.
- **The given files stay unchanged.**
- **The lease service does not fail.** No fault is injected into it. Otherwise the exercise becomes consensus.
- **Your processes use the routes of the given processes that this page describes, and no other.**
- **The values come from `load`.** Your processes read each record there. `src/bin/load.rs` computes the values, and `tests/support/mod.rs` repeats the formula so that a test can state the total it expects. Your processes do not copy it.

## What to deliver

One pull request from your fork, with its history neither squashed nor rewritten:

- The code, with unit tests beside it.
- Metrics, and on the Participant dashboard a panel for each metric worth watching.
- The read path and its MCP binding.
- Integration tests that assert each fact through the metric, through the MCP tool and through the witness.
- The model, with configurations of the three kinds.
- The inspection runbook, extended for your processes.
- Your documents: `docs/questions.md`, written before the code; one ADR per design decision; `docs/log.md`, with each decision and each correction of the agent. You write `docs/questions.md` and `docs/log.md` yourself; the agent does not.
- In the description of the pull request: the model and the harness used, the hours spent, the stages attempted and the checks run.

## How it is checked

1. `scripts/check-given.sh <merge-base>` finds the given files unchanged.
2. `scripts/lab.sh check` passes, and `scripts/lab.sh model` gets from each configuration the verdict of its kind.
3. From a clean clone, `scripts/lab.sh up` succeeds, and `scripts/lab.sh check-dashboard --strict` finds a series for every Prometheus query, at least one such query on your dashboard, your three processes among the scrape targets, and no target down.
4. `scripts/lab.sh new-run` begins a run. A schedule of faults runs against it: pause, kill, restart and hold. A checker reads the two witness files and evaluates the properties of the stages that you attempted.
5. A new session of an agent, with your MCP servers and the Grafana MCP server, follows your runbook and answers a fixed list of questions.

The schedule, the checker and the questions are kept outside this repository.
