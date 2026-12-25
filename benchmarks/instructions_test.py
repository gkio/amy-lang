"""Checks how `instructions.py` reads what Cachegrind writes, and what it says of it: `python3 benchmarks/instructions_test.py`."""
from instructions import by_function, most_changed, summary

text = """desc: I1 cache: 1
events: Ir I1mr ILmr Dr D1mr DLmr Dw D1mw DLmw
fl=???
fn=main
0 1000
fn=Array._grow:248
0 30 0 0 9 2 1 0 0 0
0 5
fn=Array._grow:260.31
0 7
summary: 1042
"""
old = by_function(text)
assert old == {"main": 1000, "Array._grow": 162}, "one read in the second cache and one in memory cost 20 and 100"
assert most_changed(old, by_function(text.replace("0 1000", "0 1001"))) == ("main", 1)
assert most_changed(old, by_function(text.replace("Array._grow:260.31", "malloc"))) in (("Array._grow", -7), ("malloc", 7))

M = 1_000_000
same, slower, faster = ([10 * M, 10 * M], [11 * M, 11 * M]), ([10 * M, 10 * M], [11 * M, 12 * M]), ([10 * M, 9 * M], [11 * M, 10 * M])
# More instructions that cost as much as before are neither a loss nor a gain.
tied = ([10 * M, 11 * M], [11 * M, 11 * M])
assert summary([same]) == "All 1 programs cost as much as before."
assert summary([same, tied]) == "All 2 programs cost as much as before. With other instructions, but at the same cost: 1."
assert summary([same, tied, slower, slower, faster]) == "2 of 5 programs cost more than before, and 1 less. With other instructions, but at the same cost: 1."
print("ok")
