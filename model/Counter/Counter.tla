---- MODULE Counter ----
(* The worked example. A counter applies ticks. For each tick it reads its
   value, reports the next value to a sink, and then commits that value. The
   sink keeps the last value reported.

   The rule of the design: a tick holds a lock from its read to its end. *)
EXTENDS Naturals

CONSTANTS
    Ticks,        \* the tick requests; each runs once
    Atomic,       \* TRUE: the rule holds. FALSE: the rule is removed
    LoseAnswers   \* TRUE: the sink may take a report whose answer is lost

VARIABLES
    counter,      \* the value the counter holds
    sink,         \* the last value the sink took
    locked,       \* a tick holds the lock
    pc,           \* the step each tick is at
    next,         \* the value each tick is about to commit
    applied       \* the ticks that ended with a commit

vars == <<counter, sink, locked, pc, next, applied>>

Init ==
    /\ counter = 0
    /\ sink = 0
    /\ locked = FALSE
    /\ pc = [t \in Ticks |-> "idle"]
    /\ next = [t \in Ticks |-> 0]
    /\ applied = 0

\* With the rule, a tick starts only when no other tick holds the lock.
Start(t) ==
    /\ pc[t] = "idle"
    /\ Atomic => ~locked
    /\ locked' = Atomic
    /\ pc' = [pc EXCEPT ![t] = "read"]
    /\ UNCHANGED <<counter, sink, next, applied>>

Read(t) ==
    /\ pc[t] = "read"
    /\ next' = [next EXCEPT ![t] = counter + 1]
    /\ pc' = [pc EXCEPT ![t] = "report"]
    /\ UNCHANGED <<counter, sink, locked, applied>>

Report(t) ==
    /\ pc[t] = "report"
    /\ sink' = next[t]
    /\ pc' = [pc EXCEPT ![t] = "commit"]
    /\ UNCHANGED <<counter, locked, next, applied>>

Commit(t) ==
    /\ pc[t] = "commit"
    /\ counter' = next[t]
    /\ applied' = applied + 1
    /\ locked' = FALSE
    /\ pc' = [pc EXCEPT ![t] = "done"]
    /\ UNCHANGED <<sink, next>>

\* A fault of the environment, not of the design: the sink took the report,
\* its answer is lost, and the tick ends without a commit.
AnswerLost(t) ==
    /\ LoseAnswers
    /\ pc[t] = "commit"
    /\ locked' = FALSE
    /\ pc' = [pc EXCEPT ![t] = "done"]
    /\ UNCHANGED <<counter, sink, next, applied>>

\* Every tick has ended. The step keeps TLC from reporting a deadlock.
Finished ==
    /\ \A t \in Ticks : pc[t] = "done"
    /\ UNCHANGED vars

Next ==
    \/ \E t \in Ticks :
        Start(t) \/ Read(t) \/ Report(t) \/ Commit(t) \/ AnswerLost(t)
    \/ Finished

Spec == Init /\ [][Next]_vars

AtRest == \A t \in Ticks : pc[t] \in {"idle", "done"}

\* The property of the design. The sink is never behind the counter and at
\* most one ahead of it, and no tick that committed is lost.
Consistent ==
    /\ sink \in {counter, counter + 1}
    /\ AtRest => counter = applied

\* Holds only where no answer is lost.
AgreeAtRest == AtRest => sink = counter

\* A claim that nothing useful happens. A witness configuration refutes it.
SinkStaysZero == sink = 0

====
