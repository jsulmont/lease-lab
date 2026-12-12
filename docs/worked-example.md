# The worked example

A counter that increments when asked, and reports each new value to another process. The problem is trivial on purpose: it is small enough to read at once, and it carries every item that `AGENTS.md` asks of a change. Copy the form, not the code.

## The two processes

`example-counter` (`src/bin/example-counter.rs`) holds one integer. `POST /tick` adds one. Before the counter commits a new value, it reports the value to `example-sink`, and it commits only when the sink has answered.

`example-sink` is a second instance of the given receiver `receiver-untagged`. It keeps the last value reported and records every report in `var/log/example-sink.log`.

## The items

1. **Unit tests.** The counter has no logic worth a unit test. The modules it uses have theirs, beside the code: `src/store.rs`, `src/logfile.rs`, `src/mcp.rs`.
2. **A metric and its panel.** `example_counter_value`. The dashboard `Lab` shows it beside the value that the sink holds. `scripts/generate-dashboard.py` writes the dashboard.
3. **A read path.** The question is "what is the counter's value?". `App::snapshot` returns the answer as a plain value. `GET /state` serves it, and the MCP tool `what_is_the_counter_value` binds it behind the feature `debug-mcp`.
4. **An integration test through three routes.** `tests/worked_example.rs` ticks the counter twice and asserts the new value three times: through the metric, through the MCP tool, and through the witness. From the witness it takes the effect and not only the report: what a reader of the sink saw before and after.
5. **A model.** `model/Counter/` states the one rule of the design and checks it. Its `README.md` explains each configuration.

## The witness

The witness is the file of the sink, not a file of the counter. A line that the counter wrote about itself would repeat the counter's own belief, and a defect in the counter would be in the line as well. The sink is another process: its file holds what arrived, from which address, and what a reader of the sink saw before and after.

The sink names the sender itself. It takes the address of the connection and asks the lab's DNS which service owns it. The test asserts that the line names `example-counter`.

## The rule and its model

Two ticks at the same time must not report in the other order, or the sink would end with the smaller value. The rule: a tick holds a lock from its read of the value to its end. `model/Counter/Counter.tla` states the rule as the constant `Atomic`.

- `Correct-lost-answers.cfg` and `Correct-reliable-sink.cfg` keep the rule and pass. The first lets the answer of the sink be lost, which is a fault of the environment.
- `Fault-no-lock.cfg` removes the rule, and TLC finds a tick that is lost.
- `Witness-sink-changes.cfg` claims that the sink never changes, and `Witness-answer-is-lost.cfg` claims that sink and counter always agree at rest. TLC refutes both: the model does something, and the lost answer does occur in it.

## What the example leaves out

The counter keeps its value in memory. After a restart it begins at 0, while the sink still holds the last value, so the first tick makes the reader of the sink go back. The model does not cover a restart, and its `README.md` says so. A design that must survive a restart needs a decision about where the state lives; that decision is an ADR. `docs/adrs/0001-no-dependency.md` records the decision for the example.

## Run it

```sh
scripts/lab.sh up
scripts/lab.sh test
scripts/lab.sh model Counter
scripts/lab.sh check-dashboard
```
