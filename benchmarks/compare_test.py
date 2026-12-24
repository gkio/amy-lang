"""Checks what `compare.py` concludes from known times: `python3 benchmarks/compare_test.py`."""
from compare import averages, headline, judge, listed

steady = [100, 101, 99, 100, 102, 98, 100, 101, 99, 100, 100, 101, 99, 100, 100]
assert judge(steady, [n / 2 for n in steady]) == (0.5, "2.00× faster")
assert judge(steady, [n * 1.5 for n in steady]) == (1.5, "1.50× slower")
assert judge(steady, steady) == (1, "same")
# Too small to count, though every single run agrees.
assert judge(steady, [n * 1.01 for n in steady])[1] == "same"
# A third of the runs met a busy computer: that is not a slower program.
assert judge(steady, steady[:10] + [n * 2 for n in steady[10:]])[1] in ("same", "no clear change")
# The times differ so much from round to round that nothing can be said.
assert judge(steady, [80, 130, 90, 120, 100, 85, 125, 95, 115, 105, 82, 128, 92, 118, 103])[1] == "no clear change"

row = lambda ratio, changed=True: {"ratio": ratio, "changed": changed}
assert headline([row(0.5), row(0.5)]) == "Amy is 2.00× faster than before"
assert headline([row(2), row(2)]) == "Amy is 2.00× slower than before"
assert headline([row(0.5), row(2)]) == "Amy is as fast as before"
assert headline([row(0.9, False), row(1, False)]) == "Amy is as fast as before"

# Twice as long in one program and half as long in the other is the same on average.
assert averages([{"times": {"now": 10, "go": 20}}, {"times": {"now": 10, "go": 5}}]) == {"go": 1}
assert [listed(words) for words in (["Go"], ["Go", "Zig"], ["Bun", "Go", "Zig"])] == ["Go", "Go and Zig", "Bun, Go and Zig"]
print("ok")
