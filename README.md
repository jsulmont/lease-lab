# lease-lab

The starting repository of the exercise "a leased single writer".

You build a lease service and two workers. A lease is the right to write, granted to one worker for a limited time. The lab gives you two receivers, a load source, the faults, and the observability around them.

The defect is this: a worker is paused for longer than its lease lasts, the other worker takes over, and the first resumes and completes a write. One receiver refuses that write by its fencing token, an integer that grows with each lease. The other receiver cannot refuse, and there the write must do no harm. You show both with a TLA+ model, with tests, and with what the receivers recorded.

[The lease slides](https://jsulmont.github.io/lease-lab/lease-slides.html) play four runs of the lab: a takeover, a pause before the worker checks its lease, a pause between that check and the write, and the lab's hold and release. The file is `docs/lease-slides.html`, and it plays from a clone as well. Its drawing follows [RaftScope](https://github.com/ongardie/raftscope) by Diego Ongaro.

This repository holds the lab and no part of the solution. There is no `lease` and no worker yet, and the five participant files under `lab/` are empty.

[`docs/requirement.md`](docs/requirement.md) states the exercise. [`docs/worked-example.md`](docs/worked-example.md) shows on a small problem every item that the exercise asks for. [`AGENTS.md`](AGENTS.md) states how work is done here, for you and for your coding agent.

## Take part

1. Fork this repository and clone your fork.
2. Add this repository as a second remote: `git remote add upstream https://github.com/jsulmont/lease-lab.git`. You compare with it, and you merge `upstream/main` if the lab is corrected.
3. Run the commands of "Start" below, until the dashboard `Lab` shows the given processes.
4. Read [`docs/requirement.md`](docs/requirement.md), then [`docs/worked-example.md`](docs/worked-example.md), then [`AGENTS.md`](AGENTS.md).
5. Write `docs/questions.md` before the code. Work on a branch of your fork. Its history is part of what you deliver, so do not squash it.
6. Only stage 1 is required. Keep it passing through every check before you begin stage 2.
7. Open one pull request from your fork to `main` of this repository. Its template lists what to state.

A pull request runs `.github/workflows/check.yml`: the given files, `scripts/lab.sh check`, `scripts/lab.sh model`, and the lab from a clean clone with its tests and `check-dashboard --strict`. [`docs/requirement.md`](docs/requirement.md#how-it-is-checked) states what is checked after that.

If the lab itself is defective, open an issue in this repository with the output of `scripts/check-setup.sh` and of `scripts/lab.sh ps`.

## Start

The host needs Docker, git, curl and python3, and bash to run the scripts: macOS, Linux, or WSL 2 on Windows. The Rust toolchain, Java and the model checker run in a container.

```sh
scripts/check-setup.sh           # is this machine ready, and are the ports free?
scripts/lab.sh up                # build and start the lab; prints every address
scripts/lab.sh check-dashboard   # every Prometheus query of the dashboards returns a series
scripts/lab.sh test              # every test, with those that need the lab
scripts/lab.sh model             # the models, with TLC
scripts/lab.sh help              # the other commands: faults, reset, new-run, tools
```

`scripts/lab.sh up` writes `.mcp.json`. It registers the MCP server of each given process, the Grafana MCP server, and the servers that you list in `lab/mcp.participant.json`; your processes are not registered until you list them. Start your coding agent after it, in this directory.

Grafana is at http://127.0.0.1:3000 with `admin` / `admin`. The dashboard `Lab` shows the given processes, and `Participant` shows yours.

## Layout

| Path | Contents |
|---|---|
| `docs/` | The requirement, the worked example, the slides, the runbook, the ADRs, and your questions and log |
| `src/bin/` | The given processes, the counter of the worked example, and your programs |
| `src/` | What the processes share: the fencing rule, the witness file, the MCP binding |
| `tests/` | The integration tests and their helpers |
| `model/` | One directory per TLA+ model, and `run.sh`, which checks them |
| `lab/` | The compose files, and the configuration of Prometheus, Loki and Grafana |
| `scripts/` | `lab.sh`, the checks, the dashboard generator |
| `var/log/` | The witness files of a running lab; not tracked |

[`docs/requirement.md`](docs/requirement.md#what-you-build) lists the files that are yours. The others are given and stay unchanged; `given-files.txt` lists them, and `scripts/check-given.sh upstream/main` compares them.

## The lab is local

Every port is published on `127.0.0.1` only. The credentials of Grafana and of PostgreSQL exist for this lab and for nothing else. Put no key and no name of a customer in this repository.

## Licence

The repository is under the MIT No Attribution licence, in `LICENSE`. It sets no condition on use, change or redistribution.
