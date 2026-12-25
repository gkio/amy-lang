#!/usr/bin/env python3
"""Says which programs need more or fewer instructions after a change of Amy: `benchmarks/instructions.py [BEFORE [NOW]]`.

Computers of CI are too uneven for times of a few percent, but the number of instructions is nearly the same in each run.
Fewer instructions are not always faster, so on Linux it also estimates the cycles: an instruction is one, and data that is not in a
cache costs more. That is closer to the time, but knows nothing of slow instructions such as a division, of wrong guesses at branches
and of work that the processor does at once. So this reports and a person decides.

Both are commits, and what is left out is as for `compare.py`. With `--page`, the result is added to `benchmarks/COMPARE.md`. Needs Valgrind
on Linux, which also says in which function the cycles are. On a Mac, the processor counts, which virtual machines do not
offer. Try both: the change that made reading JSON slower in #16 only did so on Macs."""
import os
import re
import subprocess
import sys
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import compare
import pictures

sys.path.append(str(Path(__file__).with_name("json")))
import run as jsons

# Valgrind counts the same each time, but for a few thousand at the start. A busy Mac adds up to 1 %.
THRESHOLD, LEAST = (0.02, 0) if sys.platform == "darwin" else (0.001, 20_000)
# How often each program reads or writes its JSON.
TIMES = 20
HEADING = "## Instructions"
# The same caches on every computer, else Valgrind takes those of the one that it runs on.
CACHES = ["--cache-sim=yes", "--I1=32768,8,64", "--D1=32768,8,64", "--LL=8388608,16,64"]
# What an instruction costs, and what it costs more if a cache does not have its data, as KCachegrind estimates it.
CYCLES = {"Ir": 1, "I1mr": 10, "D1mr": 10, "D1mw": 10, "ILmr": 100, "DLmr": 100, "DLmw": 100}


def programs():
    """What to run: a title, the source and the arguments."""
    for name, title in pictures.BENCHMARKS.items():
        source = compare.root / f"benchmarks/{name}/{name}.amy"
        arguments = []
        if (make := source.with_name("input.py")).exists():
            text = compare.out / f"{name}.txt"
            if not text.exists():
                text.write_bytes(compare.run(sys.executable, make))
            arguments = [text]
        yield title, source, arguments
    for url, expected in jsons.DOWNLOADS.items():
        if url.endswith(".json"):
            jsons.download(url, expected)
    for name in jsons.FILES:
        source, dense = jsons.write_program(name), jsons.write_dense(name)
        yield f"Reading `{name}`", source, ["read", TIMES, dense]
        yield f"Writing `{name}`", source, ["write", TIMES, dense]


def by_function(text):
    """The estimated cycles of each function in a file of Cachegrind. Copies of one function for several types count together."""
    functions, name, events = Counter(), "", []
    for line in text.splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("fn="):
            # The compiler and LLVM add numbers to names, which are others as soon as the library has one more function.
            name = re.sub(r"[:.]\d+", "", line[3:])
        elif line[:1].isdigit():
            functions[name] += sum(CYCLES.get(event, 0) * int(count) for event, count in zip(events, line.split()[1:]))
    return functions


def most_changed(old, new):
    """The function whose cycles changed the most, and by how many."""
    return max(((name, new[name] - old[name]) for name in old.keys() | new.keys()), key=lambda change: (abs(change[1]), change[0]), default=("", 0))


def is_changed(old, new):
    return abs(new - old) >= max(old * THRESHOLD, LEAST)


def summary(counts):
    """What to say of all programs, from the instructions and the cost of each, both before and now. Only the cost says what is more
    and what is less: other instructions at the same cost are neither."""
    more, less = (sum(is_changed(*cost) and (cost[1] > cost[0]) == is_more for _, cost in counts) for is_more in (True, False))
    other = sum(is_changed(*instructions) and not is_changed(*cost) for instructions, cost in counts)
    text = f"{more} of {len(counts)} programs cost more than before, and {less} less." if more or less else f"All {len(counts)} programs cost as much as before."
    return text + (f" With other instructions, but at the same cost: {other}." if other else "")


def count(amy, who, number, source, arguments):
    """How many instructions a program runs that `amy` builds, what it prints, and the estimated cycles of each function, if they are
    known. `None` if it cannot build it."""
    program = compare.out / f"counted-{who}-{number}"
    if subprocess.run([amy, "build", source, "-o", program], capture_output=True).returncode:
        return None
    mac = sys.platform == "darwin"
    listed = program.with_suffix(".functions")
    counter = ["/usr/bin/time", "-l"] if mac else ["valgrind", "--tool=cachegrind", *CACHES, f"--cachegrind-out-file={listed}"]
    # On a Mac, the system also interrupts the program, which only ever adds some.
    ran = [subprocess.run([*map(str, [*counter, program, *arguments])], check=True, capture_output=True) for _ in range(5 if mac else 1)]
    found = [re.search(rb"([\d,]+)\s+instructions retired" if mac else rb"I\s+refs:\s+([\d,]+)", one.stderr) for one in ran]
    if not all(found):
        sys.exit("this computer does not count instructions")
    return min(int(one[1].replace(b",", b"")) for one in found), ran[0].stdout, Counter() if mac else by_function(listed.read_text(errors="replace"))


def main():
    given = [argument for argument in sys.argv[1:] if argument != "--page"]
    before, _ = compare.versions(given[0] if given else None)
    compare.out.mkdir(parents=True, exist_ok=True)
    compilers = {"before": compare.build_before(before), "now": compare.build_before(given[1]) if given[1:] else compare.build_now()}
    listed = list(programs())
    # Other programs that run at the same time change nothing here.
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        counted = {who: [pool.submit(count, amy, who, number, *program[1:]) for number, program in enumerate(listed)] for who, amy in compilers.items()}
    rows = []
    for (title, *_), old, new in zip(listed, *([job.result() for job in jobs] for jobs in counted.values())):
        if not old or not new:
            print(f"{title}: left out, since one of the compilers cannot build it")
            continue
        if old[1] != new[1]:
            sys.exit(f"{title}: the programs print different things")
        instructions, cycles = [old[0], new[0]], [sum(one[2].values()) for one in (old, new)]
        # A Mac does not say the cycles.
        cost = cycles if cycles[0] else instructions
        name, by = most_changed(old[2], new[2])
        where = f"`{name}` {by / 1e6:+,.1f} M" if name and (is_changed(*instructions) or is_changed(*cost)) else ""
        rows.append((title, instructions, cycles, cost, where))
    change = lambda cost: cost[1] / cost[0] - 1
    rows.sort(key=lambda row: -change(row[3]))
    more = [row for row in rows if is_changed(*row[3]) and row[3][1] > row[3][0]]
    verdict = summary([(instructions, cost) for _, instructions, _, cost, _ in rows])
    percent = lambda old, new: "" if not old else f"{new / old - 1:+.2%}" if is_changed(old, new) else "same"
    table = "\n".join(f"| {title} | {old / 1e6:,.1f} M | {new / 1e6:,.1f} M | {percent(old, new)} | {percent(*cycles)} | {where} |" for title, (old, new), cycles, _, where in rows)
    text = f"""{HEADING}

{verdict} Before is <code>{before}</code>. The cycles are estimated from the instructions and from data that a cache of 32 KB and one of 8 MB
would not have. More is not always slower, but worth a look.

| | Before | Now | Instructions | Cycles, estimated | Most of the cycles in |
| --- | ---: | ---: | ---: | ---: | --- |
{table}
"""
    print(text)
    if "--page" in sys.argv:
        page = compare.root / "benchmarks/COMPARE.md"
        page.write_text(page.read_text().split(HEADING)[0].rstrip("\n") + "\n\n" + text)
    if more and "GITHUB_ACTIONS" in os.environ:
        print(f"::warning title=Programs that cost more than before::{', '.join(f'{title} {change(cost):+.2%} {where}' for title, *_, cost, where in more)}")


if __name__ == "__main__":
    main()
