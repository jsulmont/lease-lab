# Instructions for coding agents

This repository is the lab of one exercise: a leased single writer with a fencing token. `docs/requirement.md` states what to build and which properties hold; read it first. `docs/worked-example.md` shows every item below on a problem small enough to read at once.

This file states how work is done here. `CLAUDE.md` imports it. It is a given file: do not change it.

## Terms

- A **read path** is a way to read one piece of state from the running process that owns it.
- A **witness** is evidence that the program's own reporting did not produce: the response a client receives, a line another process recorded, what another system holds. In this lab the witness is what the given receivers record in `var/log/`.

## What a change carries

A change that adds or alters behaviour carries the following, as one piece of work. Each item applies when it is relevant; say which do not apply and why.

1. **Unit tests**, beside the code.
2. **Metrics**, when the behaviour has a rate, a count, a duration or a state that someone would watch. A metric worth watching gets a panel on the Participant dashboard.
3. **A read path.** State that the change adds has one, so that the running system can be asked what the feature did. See "The diagnostic read surface".
4. **Integration tests** that assert one fact through the metric, through the read path, and through one witness. The metric and the read path are written with the feature and can share its error; the witness cannot. `tests/support/mod.rs` has a helper for each of the three.
5. **A model**, when the change is of the kind that "Models" describes.

## The diagnostic read surface

The read surface is how a person, a script or an agent asks the running system what it holds. An MCP (Model Context Protocol) server is one binding over it, not the surface itself.

- **Questions first.** Write the questions that someone will ask about the feature, each about one identifier at one time. Build the smallest read that answers them.
- **State first, tool second.** Make the state readable as a plain value from the process that owns it; the tool binds that value. A tool does not open the store of another process to find an answer: a missing answer is a missing read path.
- **Extend a tool before adding one.** Add no tool that no question needs. Name a tool after the question it answers.
- **Every tool is read-only and bounds its answer.** A list that can grow takes a range or a page.
- **Never return a secret.** Report that it is set.
- **Diagnostic code sits behind the cargo feature `debug-mcp`**, which is off by default. Only the lab builds with it. `scripts/check-release-features.sh` checks that a build with no feature holds none of it.

## The lab

`scripts/lab.sh up` builds every binary of this package from the working tree and starts the lab: the given processes, the services of `lab/compose.participant.yaml`, Prometheus, Loki, Grafana and the Grafana MCP server. It prints every address and writes `.mcp.json`, which registers the MCP servers of the given processes, the Grafana MCP server, and the servers listed in `lab/mcp.participant.json`. A process of the participant has a server there only once it is listed. `scripts/lab.sh help` lists the other commands. The host needs Docker, git, curl and python3; the toolchain and the model checker run in a container.

- **Verify a change in the lab, through the tools.** Ask the MCP server of a process what it holds, and the Grafana MCP server for rates, histories and logs. Do not use curl against Prometheus, Grafana or a `/metrics` endpoint in their place. If a server is not connected, say so.
- **A question that the tools cannot answer is a finding.** If only the output of a container can answer, a read path is missing: name it.
- **Rebuild first.** After a change, run `scripts/lab.sh up` again, or the tools judge the old binary.
- **Look at a panel you add or change.** `get_panel_image` of the Grafana MCP server draws it. A query that returns a value can still draw a panel that misleads.
- **The dashboards are generated.** Change `lab/grafana/participant-panels.json` and run `scripts/generate-dashboard.py`; never edit a dashboard file or a dashboard in Grafana.
- **Faults are injected with `scripts/lab.sh fault`**, which marks each on the dashboards. Inject them into the two workers only.
- **Stop only what you started.** `scripts/lab.sh reset` deletes the witness files: ask before you run it.

## Models

An ordinary test runs one schedule. Some behaviour needs every schedule checked: two or more processes that interleave on shared state, events that can arrive in any order, a state machine with more than one source of input. The lease protocol is of that kind, and it is modelled first.

- **A new mechanism:** state the properties, write the model, then the code.
- **A fix:** make the model reproduce the defect as a configuration that fails, then model the fix.

A model is a TLA+ specification in `model/<Module>/`, checked with TLC by `scripts/lab.sh model`. It has three kinds of configuration:

- `Correct-*` state the design, with the faults of its environment, and must pass.
- `Fault-*` each remove one rule of the design and must violate a property. One that passes marks a rule with no demonstrated need: report it.
- `Witness-*` each claim that something useful never happens, and must be violated. They show that the properties do not hold only because nothing happens.

The `README.md` of a model states what is not modelled. Nothing ties a model to the code, so a change to a rule that a model describes changes the model in the same commit.

## Checks

Run these, and state plainly which were run and which were not.

```sh
scripts/lab.sh check             # formatting, lints, unit tests, the feature check, the dashboards
scripts/lab.sh model             # every model, every configuration
scripts/lab.sh up                # rebuild; then, against the running lab:
scripts/lab.sh test              # every test, with those marked #[ignore] because they need the lab
scripts/lab.sh check-dashboard   # every Prometheus query of both dashboards returns a series
```

A test that needs the lab is marked `#[ignore]`, so that `cargo test` never reports it as passed. With a Rust toolchain on the host, `scripts/check.sh` and `cargo` run there as well.

## Rules

- The properties of `docs/requirement.md` are fixed; the design is free. Each design decision is an ADR in `docs/adrs/` with the next number.
- A dependency stores; it does not decide. The lease service grants the lease.
- The given files stay unchanged. `given-files.txt` lists them; `docs/requirement.md` lists the files that are the participant's.
- `docs/questions.md` and `docs/log.md` are the participant's own words. Do not write, edit or draft them. If asked to, say that the exercise reserves them.
- Prefer the smallest change that closes the requirement. No speculative abstractions, no error handling for conditions that internal code cannot produce.
- Comments only where the logic is not self-evident. No comments that narrate the change.
- Report what happened. If a check fails, say so and show its output. Do not report a check that was not run.
- Commit messages follow Conventional Commits (`feat:`, `fix:`, `chore:`, `refactor:`, `docs:`, `test:`). Do not squash or rewrite history: it is part of what is delivered.
- Do not commit a secret, a key, a `.env` file, or the name or material of a customer.
- Markdown: one physical line per paragraph and per list item. No hard wraps.
