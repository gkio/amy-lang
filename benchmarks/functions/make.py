"""Writes the programs that compare functions that are borrowed with functions that are kept.

calls_borrowed.amy, calls_kept.amy: the same 50 `map` and 20 `sort` calls, each with a function of its own (experiment 3 of
docs/research/closures.md). table.amy, table_free.amy: calls through a table of 100 handlers, which took a number each
or nothing (experiment 4). All of them take their input from the command line and print a checksum."""
import sys
from pathlib import Path

HEAD = '''import { args } from "process"
const count = parseInt(args()[0]) ?? 0
const rounds = parseInt(args()[1]) ?? 0
'''
CHANGES = ["x * by + {i}", "(x ^ by) - {i}", "x + (by << {s})", "x - by * {i}", "(x >> {s}) + by"]


def calls(kept: bool) -> str:
    out = [HEAD, "function work(xs: i64[], by: i64): i64 {", "  let check = 0"]
    for i in range(1, 51):
        change = "x => " + CHANGES[i % len(CHANGES)].format(i=i, s=i % 7 + 1)
        if kept:
            out.append(f"  let f{i}: (x: i64, i: i64) => i64 = {change}")
            change = f"f{i}"
        out.append(f"  let m{i} = xs.map({change})")
        out.append(f"  check = (check * 31 + m{i}[by % xs.length]) & 0xffffffffffff")
    for i in range(1, 21):
        order = f"(a, b) => (a ^ (by + {i})) - (b ^ (by + {i}))"
        if kept:
            out.append(f"  let o{i}: (a: i64, b: i64) => i64 = {order}")
            order = f"o{i}"
        out.append(f"  m{i}.sort({order})")
        out.append(f"  check = (check * 31 + m{i}[by % xs.length]) & 0xffffffffffff")
    out += ["  return check", "}", "let xs: i64[] = []", "let seed = count",
            "for (let i = 0; i < count; i++) { seed = (seed * 1103515245 + 12345) & 0x7fffffff; xs.push(seed >> 8) }",
            "let check = 0",
            "for (let round = 0; round < rounds; round++) check = (check * 31 + work(xs, round)) & 0xffffffffffff",
            "print(check)"]
    return "\n".join(out) + "\n"


def table(captures: bool) -> str:
    out = [HEAD, "function handlers(by: i64): ((x: i64) => i64)[] {", "  let all: ((x: i64) => i64)[] = []"]
    for i in range(100):
        change = CHANGES[i % len(CHANGES)].format(i=i, s=i % 7 + 1)
        out.append(f"  all.push(x => {change if captures else change.replace('by', '3')})")
    out += ["  return all", "}", "let check = 0",
            "for (let i = 0; i < count; i++) check = (check * 31 + handlers(i)[i % 100](i)) & 0xffffffffffff",
            "const all = handlers(count)", "let at = 0",
            "for (let round = 0; round < rounds; round++) {",
            "  at = (at * 5 + 1 + (check & 3)) % 100",
            "  check = (check + all[at](round)) & 0xffffffffffff", "}", "print(check)"]
    return "\n".join(out) + "\n"


here = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent
for name, text in {"calls_borrowed": calls(False), "calls_kept": calls(True), "table": table(True), "table_free": table(False)}.items():
    (here / f"{name}.amy").write_text(text)
