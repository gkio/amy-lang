---- MODULE counter_split ----
\* Written by hand: what `counter_split.tla.amy` has to be.
EXTENDS Integers
VARIABLES counter, at, seen
Clients == {0, 1}
Init == counter = 0 /\ at = [c \in Clients |-> "idle"] /\ seen = [c \in Clients |-> 0]
Read(c) == at[c] = "idle" /\ at' = [at EXCEPT ![c] = "read"] /\ seen' = [seen EXCEPT ![c] = counter] /\ UNCHANGED counter
Write(c) == at[c] = "read" /\ at' = [at EXCEPT ![c] = "done"] /\ counter' = seen[c] + 1 /\ UNCHANGED seen
Done == \A c \in Clients : at[c] = "done"
Next == (\E c \in Clients : Read(c) \/ Write(c)) \/ (Done /\ UNCHANGED <<counter, at, seen>>)
NothingLost == Done => counter = 2
====
