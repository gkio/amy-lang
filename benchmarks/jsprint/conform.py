#!/usr/bin/env python3
"""Checks `apps/jsprint` against many programs: written without spaces and read again, each has to give the same tree.

    conform.py                 the tests of Test262, acorn-jsx and TypeScript, as in benchmarks/jsparse/conform.py
    conform.py FOLDER...       the programs in these folders

The first run fetches the tests, 3 GB, to ~/.cache/amy-jsparse or $JSPARSE_CACHE.
"""
import importlib.util
import os
import pathlib
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = pathlib.Path(__file__).parents[2]
AGAIN = ROOT / "target/bench/jsprint/again"
spec = importlib.util.spec_from_file_location("conform", ROOT / "benchmarks/jsparse/conform.py")
parsing = importlib.util.module_from_spec(spec)
spec.loader.exec_module(parsing)


def check(cases):
    """What the program says about these, with the name of each."""
    with tempfile.NamedTemporaryFile(suffix=".batch") as file:
        for case in cases:
            file.write(f"{case.language} {case.goal} none {len(case.text)}\n".encode() + case.text)
        file.flush()
        done = subprocess.run([AGAIN, file.name], capture_output=True, timeout=300)
    lines = done.stdout.decode("utf8", "replace").splitlines()
    wrong = [(cases[int(number) - 1].name, why) for number, why in (line.split(" ", 1) for line in lines if line[:1].isdigit())]
    if done.returncode or not lines or not lines[-1].startswith("same"):
        return 0, 0, wrong + [("?", " ".join(done.stderr.decode("utf8", "replace").split())[:600])]
    return *map(int, re.findall(r"\d+", lines[-1])[:2]), wrong


def main():
    AGAIN.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run([ROOT / "target/release/amy", "build", ROOT / "benchmarks/jsprint/again.amy", "-o", AGAIN], check=True)
    if sys.argv[1:]:
        groups = {"programs": list(parsing.programs(sys.argv[1:]))}
    else:
        for name in parsing.SOURCES:
            parsing.fetch(name)
        groups = {"Test262": parsing.test262()[0], "acorn-jsx": parsing.jsx()[0], "TypeScript": parsing.typescript()[0]}
    failed = False
    with ThreadPoolExecutor(os.cpu_count() // 2) as pool:
        for name, cases in groups.items():
            results = list(pool.map(check, [cases[at:at + 500] for at in range(0, len(cases), 500)]))
            wrong = [one for result in results for one in result[2]]
            print(f"{name}: {sum(one[0] for one in results)} of {len(cases)} the same, {sum(one[1] for one in results)} no programs")
            for one, why in wrong[:40]:
                print(f"  {one}: {why}")
            failed |= bool(wrong)
    sys.exit(failed)


main()
