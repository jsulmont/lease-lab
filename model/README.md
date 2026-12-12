# Models

One directory per model: `model/<Module>/` holds `<Module>.tla`, its configurations and a `README.md` that states what is not modelled.

A model has three kinds of configuration:

- `Correct-*.cfg` state the design, with the faults of its environment, and must pass.
- `Fault-*.cfg` each remove one rule of the design and must violate a property. One that passes marks a rule with no demonstrated need.
- `Witness-*.cfg` each claim that something useful never happens, and must be violated. They show that the properties do not hold only because nothing happens.

`scripts/lab.sh model` checks every model with TLC in the tools container, and `scripts/lab.sh model <Module>` checks one. A configuration passes the check when TLC gives the verdict of its kind. A deadlock or a module that does not parse is no verdict, and fails the check for every kind. A model needs at least one configuration of each kind.

With Java 11 or later on the host, `model/run.sh` does the same there. It downloads TLC 1.7.4 to `model/.tools/` and compares its SHA-256.

`Counter/` is the model of the worked example. Yours is a directory beside it.
