"""Checks what `compare.py` concludes from known times: `python3 benchmarks/compare_test.py`."""
from compare import averages, calls_of, compare, headline, listed, why

def said(verdict, change, cause="more-work", functions=()):
    low, high = change - 0.01, change + 0.01
    metrics = [{"metric": "elapsed_ms", "a": 100, "b": 100 * (1 + change), "change": change, "change_95": [low, high]}, {"metric": "instructions", "change": change}]
    return {"status": "ok", "verdict": verdict, "cause": {"what": cause, "functions": list(functions)}, "metrics": metrics}


times = {"amy": [90, 100, 110], "go": [300]}
row = lambda *given, **more: compare("fib", times, said(*given, **more))
assert (row("improved", -0.5)["verdict"], row("regressed", 0.5)["verdict"], row("inconclusive", 0.05)["verdict"]) == ("2.00× faster", "1.50× slower", "no clear change")
assert why(row("regressed", 0.5, functions=[{"function": "main", "built_in": ["sieve"]}])) == "50.0% more instructions in `main` with `sieve`"
# Nobody measures the same code twice.
same = compare("fib", times, {"status": "ok", "verdict": "unchanged", "cause": {"what": "same-code"}})
assert (same["ratio"], same["times"]["before"], same["times"]["now"], same["verdict"], why(same)) == (1, 100, 100, "same", "same code")
assert compare("fib", times, {"status": "build-failure"}) is None

assert headline([row("improved", -0.5)] * 2) == "Amy is 2.00× faster than before"
assert headline([row("regressed", 1)] * 2) == "Amy is 2.00× slower than before"
assert headline([row("improved", -0.5), row("regressed", 1)]) == "Amy is as fast as before"
# Each is too small a change to be sure of, but not all nine.
assert headline([row("unchanged", 0.018)] * 9) == "Amy is 1.02× slower than before"
assert headline([row("unchanged", 0.015)] + [same] * 8) == "Amy is as fast as before"
# Code that only moved does not count, whatever the times say.
assert headline([row("unchanged", 0.1, cause="layout")] * 9) == "Amy is as fast as before"

change = {"function": "main", "machine_instructions": [10, 14], "calls": {"helper": [0, 9], "malloc": [1, 2], "print": [1, 0]}}
assert calls_of(change) == "`main` +4 instructions, `malloc` 1 → 2, `helper` 0 → 9"

# Twice as long in one program and half as long in the other is the same on average.
assert averages([{"times": {"amy": 10, "go": 20}}, {"times": {"amy": 10, "go": 5}}]) == {"go": 1}
assert [listed(words) for words in (["Go"], ["Go", "Zig"], ["Bun", "Go", "Zig"])] == ["Go", "Go and Zig", "Bun, Go and Zig"]
print("ok")
