#!/usr/bin/env python3
"""Says which programs need more or fewer instructions after a change of Amy: `benchmarks/instructions.py [BEFORE [NOW]]`.

Computers of CI are too uneven for times of a few percent, but the number of instructions is nearly the same in each run.
Fewer instructions are not always faster, so this reports and a person decides.

Both are commits, and what is left out is as for `compare.py`. With `--page`, the result is added to `benchmarks/COMPARE.md`. Needs Valgrind
on Linux, which also says in which function the instructions are. On a Mac, the processor counts, which virtual machines do not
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
    """The instructions of each function in a file of Cachegrind. Copies of one function for several types count together."""
    functions, name = Counter(), ""
    for line in text.splitlines():
        if line.startswith("fn="):
            # The compiler adds a number to each name, which is another one as soon as the library has one more function.
            name = re.sub(r":\d+", "", line[3:])
        elif line[:1].isdigit():
            functions[name] += int(line.split()[1])
    return functions


def most_changed(old, new):
    """The function whose instructions changed the most, and by how many."""
    return max(((name, new[name] - old[name]) for name in old.keys() | new.keys()), key=lambda change: (abs(change[1]), change[0]), default=("", 0))


def is_changed(old, new):
    return abs(new - old) >= max(old * THRESHOLD, LEAST)


def count(amy, who, number, source, arguments):
    """How many instructions a program runs that `amy` builds, what it prints, and how many each function has, if that is known. `None` if
    it cannot build it."""
    program = compare.out / f"counted-{who}-{number}"
    if subprocess.run([amy, "build", source, "-o", program], capture_output=True).returncode:
        return None
    mac = sys.platform == "darwin"
    listed = program.with_suffix(".functions")
    counter = ["/usr/bin/time", "-l"] if mac else ["valgrind", "--tool=cachegrind", "--cache-sim=no", f"--cachegrind-out-file={listed}"]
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
        name, by = most_changed(old[2], new[2])
        where = f"`{name}` {by / 1e6:+,.1f} M" if name and is_changed(old[0], new[0]) else ""
        rows.append((title, old[0], new[0], new[0] / old[0] - 1, where))
    rows.sort(key=lambda row: -row[3])
    changed = [row for row in rows if is_changed(row[1], row[2])]
    more = sum(row[3] > 0 for row in changed)
    verdict = f"{more} of {len(rows)} programs run more instructions than before, and {len(changed) - more} fewer." if changed else f"All {len(rows)} programs run as many instructions as before."
    table = "\n".join(f"| {title} | {old / 1e6:,.1f} M | {new / 1e6:,.1f} M | {f'{change:+.2%}' if is_changed(old, new) else 'same'} | {where} |" for title, old, new, change, where in rows)
    text = f"""{HEADING}

{verdict} Before is <code>{before}</code>. More instructions are not always slower, but worth a look.

| | Before | Now | | Most of it in |
| --- | ---: | ---: | ---: | --- |
{table}
"""
    print(text)
    if "--page" in sys.argv:
        page = compare.root / "benchmarks/COMPARE.md"
        page.write_text(page.read_text().split(HEADING)[0].rstrip("\n") + "\n\n" + text)
    if more and "GITHUB_ACTIONS" in os.environ:
        print(f"::warning title=More instructions than before::{', '.join(f'{row[0]} {row[3]:+.2%} {row[4]}' for row in changed if row[3] > 0)}")


if __name__ == "__main__":
    main()
