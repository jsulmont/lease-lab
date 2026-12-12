# Questions

You write this file yourself, before the first line of code; the agent does not write or edit it. It is short. Its purpose is to make you state what you will be able to ask the running system, and what you do not know yet, before a design exists that would answer for you.

## Questions to the running system

Each about one identifier at one time. `docs/requirement.md` gives three; add your own. These become the read path.

## Properties in my own words

Restate each property of the stages you attempt, and say how a test will see that it holds: through which metric, which tool, and which line of the witness.

## What the requirement leaves open

Each decision that the requirement does not make. Each becomes an ADR.

## What the model must show

The rules of your design, one per line. Each becomes a `Fault-*` configuration. Then the claims that must be refuted, one per line. Each becomes a `Witness-*` configuration.
