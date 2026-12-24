---- MODULE queue ----
\* A bounded queue: three different items go in, and come out in order. Nobody takes more than five.
EXTENDS Integers, Sequences
VARIABLES queue, received
Init == queue = <<>> /\ received = <<>>
Produce(item) == Len(queue) < 4 /\ queue' = Append(queue, item) /\ UNCHANGED received
Consume == queue # <<>> /\ Len(received) < 5 /\ received' = Append(received, Head(queue)) /\ queue' = Tail(queue)
Done == Len(received) = 5 /\ Len(queue) = 4 /\ UNCHANGED <<queue, received>>
Next == (\E item \in {1, 2, 3} : Produce(item)) \/ Consume \/ Done
Bounded == Len(queue) <= 4 /\ Len(received) <= 5
====
