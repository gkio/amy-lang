---- MODULE counter_atomic ----
\* Written by hand: what `counter_atomic.tla.amy` has to be.
EXTENDS Integers
VARIABLES counter, finished
Clients == {0, 1}
Init == counter = 0 /\ finished = {}
Add(c) == c \notin finished /\ finished' = finished \union {c} /\ counter' = counter + 1
Next == (\E c \in Clients : Add(c)) \/ (finished = Clients /\ UNCHANGED <<counter, finished>>)
NothingLost == finished = Clients => counter = 2
====
