---- MODULE clients ----
\* Six clients read a counter and write it back in separate steps. It never gets larger than their number.
EXTENDS Integers
VARIABLES counter, step, seen
Clients == 1..6
Init == counter = 0 /\ step = [c \in Clients |-> 0] /\ seen = [c \in Clients |-> 0]
Read(c) == step[c] = 0 /\ step' = [step EXCEPT ![c] = 1] /\ seen' = [seen EXCEPT ![c] = counter] /\ UNCHANGED counter
Write(c) == step[c] = 1 /\ step' = [step EXCEPT ![c] = 2] /\ counter' = seen[c] + 1 /\ UNCHANGED seen
Done == (\A c \in Clients : step[c] = 2) /\ UNCHANGED <<counter, step, seen>>
Next == (\E c \in Clients : Read(c) \/ Write(c)) \/ Done
InRange == counter >= 0 /\ counter <= 6
====
