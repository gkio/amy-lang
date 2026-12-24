"""Checks how `instructions.py` reads what Cachegrind writes: `python3 benchmarks/instructions_test.py`."""
from instructions import by_function, most_changed

text = """desc: I1 cache: 1
events: Ir
fl=???
fn=main
0 1000
fn=Array._grow:248
0 30
0 5
fn=Array._grow:260
0 7
summary: 1042
"""
old = by_function(text)
assert old == {"main": 1000, "Array._grow": 42}
assert most_changed(old, by_function(text.replace("0 1000", "0 1001"))) == ("main", 1)
assert most_changed(old, by_function(text.replace("Array._grow:260", "malloc"))) in (("Array._grow", -7), ("malloc", 7))
print("ok")
