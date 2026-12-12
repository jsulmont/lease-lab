# The model of the worked example

`Counter.tla` models the counter of `docs/worked-example.md`: ticks that read the value, report the next value to a sink, and commit it. It shows the form of a model and of its configurations. It is not a model of a lease.

## The rule and the property

The design has one rule: a tick holds a lock from its read to its end. The constant `Atomic` states it.

The property is the invariant `Consistent`: the sink is never behind the counter and at most one ahead, and at rest every tick that committed is counted.

## Configurations

| Configuration | What it sets | Verdict |
|---|---|---|
| `Correct-lost-answers.cfg` | The rule holds. The answer of the sink may be lost, which is a fault of the environment | `Consistent` holds |
| `Correct-reliable-sink.cfg` | The rule holds. No answer is lost | `Consistent` and `AgreeAtRest` hold |
| `Fault-no-lock.cfg` | The rule is removed | `Consistent` is violated: two ticks read the same value, and one is lost |
| `Witness-sink-changes.cfg` | Claims that the sink stays 0 | Violated: the model does something |
| `Witness-answer-is-lost.cfg` | Claims that sink and counter agree at rest when answers may be lost | Violated: the lost answer does occur |

Each configuration runs three ticks. Two suffice for the lost tick; three also let a late report put the sink behind the counter.

## What is not modelled

- A restart of the counter, which loses its value while the sink keeps its own.
- A restart of the sink.
- A report that never reaches the sink. Its effect is that of a tick that never began.
- More than one counter.
- Time. The model has no clock, and the timeout of the report is the action `AnswerLost`.
