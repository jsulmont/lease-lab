# ADR 0001: the worked example uses no dependency

- Status: accepted
- Date: 2026-12-10

## Context

The worked example is a counter that reports each new value to a sink. It exists to show the form of a change: metric, read path, test through three routes, model. The exercise allows a design with no dependency.

## Decision

The counter keeps its value in memory. It uses no broker, no database and no cache.

## Alternatives

A value kept in PostgreSQL would survive a restart. It would also add a second process to start, a schema and a failure to handle, to an example that must be readable at once.

## Consequences

After a restart the counter begins at 0 while the sink still holds the last value, and the first tick makes the reader of the sink go back. The example accepts this. `model/Counter/README.md` lists the restart under what is not modelled, and the runbook lists the effect under what is by design.
