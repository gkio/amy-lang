---- MODULE queue ----
\* Written by hand: what `queue.tla.amy` has to be. The ring keeps old values, so they are part of the state.
EXTENDS Integers, Sequences
VARIABLES ring, first, expected
Capacity == 3
Init == ring = [i \in 0..2 |-> 0] /\ first = 0 /\ expected = <<>>
Add(v) == /\ Len(expected) < Capacity
          /\ ring' = [ring EXCEPT ![(first + Len(expected)) % Capacity] = v]
          /\ expected' = Append(expected, v)
          /\ UNCHANGED first
Take == expected # <<>> /\ expected' = Tail(expected) /\ first' = (first + 1) % Capacity /\ UNCHANGED ring
Next == (\E v \in {1, 2} : Add(v)) \/ Take
InOrder == \A i \in 1..Len(expected) : ring[(first + i - 1) % Capacity] = expected[i]
====
