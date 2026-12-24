#!/usr/bin/env python3
"""Compares ways to make machine code of the same Amy programs: `benchmarks/clang.py NAME=CLANG[,FLAG...]... [-- PROGRAM...]`.

    benchmarks/clang.py apple=clang llvm=/opt/homebrew/opt/llvm@22/bin/clang
    benchmarks/clang.py plain=clang recorded=clang,RECORDED

The first is what the others are compared with. RECORDED builds the program twice: the first one records which way its
branches go, with other input than what is measured where there is any. Programs run in turns, and the numbers are
processor cycles outside of the kernel, without those of the start. Needs macOS.

It takes the JSON files that `json/run.py` and `jsonfmt/run.py` have downloaded. CALLS names two folders with TypeScript for
`examples/calls`: the one to measure and the one to record with."""
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[1]
out = root / "target/bench/clang"
sys.path[:0] = [str(root / "benchmarks"), str(root / "benchmarks/json")]
import pictures
import run as jsons

ROUNDS = int(os.environ.get("RUNS", "9"))
AMY = os.environ.get("AMY", str(root / "target/release/amy"))
# Only Apple's clang finds it by itself.
SDK = subprocess.run(["xcrun", "--show-sdk-path"], check=True, capture_output=True, text=True).stdout.strip()
FORMATTED = root / "target/bench/jsonfmt"


def programs():
    """For each program: its source, what is measured, and what is recorded."""
    for name in pictures.BENCHMARKS:
        source = root / f"benchmarks/{name}/{name}.amy"
        make = source.with_name("input.py")
        if not make.exists():
            yield name, source, [], [[]]
            continue
        measured, recorded = out / f"{name}.txt", out / f"{name}.recorded.txt"
        for path, seed, size in ((measured, 7, 100_000_000), (recorded, 11, 20_000_000)):
            if not path.exists():
                changed = make.read_text().replace("random.seed(7)", f"random.seed({seed})").replace("100_000_000", str(size))
                path.write_bytes(subprocess.run([sys.executable, "-c", changed], check=True, capture_output=True).stdout)
        yield name, source, [measured], [[recorded]]
    for name in jsons.FILES:
        dense, spaced, source = jsons.write_dense(name), jsons.out / f"{name}.json", jsons.write_program(name)
        times = 100_000_000 // dense.stat().st_size
        both = [["read", times // 10, spaced], ["write", times // 10, spaced]]
        yield f"read {name}", source, ["read", times, dense], both
        yield f"write {name}", source, ["write", times, dense], both
    formatter = root / "benchmarks/jsonfmt/bench.amy"
    files = {path.stem: path for path in FORMATTED.glob("*.json")}
    if "twitter" in files:
        recorded = [[layout, 80, 1, 20, files[name], "/dev/null"] for name in ("twitter", "citm_catalog", "canada") for layout in ("expand", "width")]
        for name in ("twitter-irregular", "github_events", "instruments", "gsoc-2018", "numbers", "random"):
            for layout in ("expand", "width"):
                rounds = 100_000_000 // files[name].stat().st_size + 1
                yield f"format {name} {layout}", formatter, [layout, 80, 1, rounds, files[name], "/dev/null"], recorded
    if "CALLS" in os.environ:
        measured, recorded = os.environ["CALLS"].split(":")
        yield "calls", root / "examples/calls/main.amy", [measured, "nothing_has_this_name"], [[recorded, "nothing_has_this_name"]]
    threads = root / "benchmarks/parallel/parallel.amy"
    yield "parallel", threads, ["rising", 100000, 5, "parallel"], [["even", 100000, 2, "parallel"], ["even", 100000, 2, "serial"]]


def tool(clang, name):
    """A program that belongs to a clang."""
    beside = Path(shutil.which(clang)).resolve().with_name(name)
    return [str(beside)] if beside.exists() else ["xcrun", name]


def build(source, clang, flags, program):
    """Builds with `amy build`, so that the rest is as always."""
    wrapper = program.with_suffix(".clang")
    wrapper.write_text(f'#!/bin/sh\nexec "{shutil.which(clang)}" "$@" -isysroot "{SDK}" {" ".join(flags)}\n')
    wrapper.chmod(0o755)
    subprocess.run([AMY, "build", source, "-o", program], check=True, env={**os.environ, "AMY_CLANG": str(wrapper)})


def make(way, source, recorded, program):
    clang, *flags = way
    if "RECORDED" in flags:
        flags.remove("RECORDED")
        counts, raw = program.with_suffix(".profdata"), program.with_suffix(".raw")
        shutil.rmtree(raw, ignore_errors=True)
        build(source, clang, [*flags, f"-fprofile-generate={raw}"], program)
        for arguments in recorded:
            subprocess.run([program, *map(str, arguments)], check=True, stdout=subprocess.DEVNULL)
        subprocess.run([*tool(clang, "llvm-profdata"), "merge", "-o", counts, *raw.iterdir()], check=True)
        flags.append(f"-fprofile-use={counts}")
    build(source, clang, flags, program)


def cycles(program, arguments):
    """How many cycles, instructions and bytes of memory a run takes, and what it prints."""
    ran = subprocess.run(["/usr/bin/time", "-l", program, *map(str, arguments)], check=True, capture_output=True, text=True)
    find = lambda words: int(re.search(rf"(\d+)\s+{words}", ran.stderr)[1])
    return find("cycles elapsed"), find("instructions retired"), find("maximum resident"), ran.stdout


def main():
    split = sys.argv.index("--") if "--" in sys.argv else len(sys.argv)
    ways = {name: way.split(",") for name, way in (given.split("=", 1) for given in sys.argv[1:split])}
    wanted, results = sys.argv[split + 1:], {}
    out.mkdir(parents=True, exist_ok=True)
    first = next(iter(ways))
    print(f"| | {' | '.join(ways)} |\n| --- |{' ---: |' * len(ways)}", flush=True)
    for name, source, measured, recorded in programs():
        if wanted and not any(word in name for word in wanted):
            continue
        built = {way: out / f"{source.stem}-{way}" for way in ways}
        for way, program in built.items():
            # The same source with the same recording is there already.
            if program not in results.setdefault("built", []):
                make(ways[way], source, recorded, program)
                results["built"].append(program)
        runs, printed = {way: [] for way in ways}, set()
        for turn in range(ROUNDS):
            for way in (list(ways) if turn % 2 else list(ways)[::-1]):
                *counted, said = cycles(built[way], measured)
                runs[way].append(counted)
                # These print times.
                printed.add("" if name.startswith("format") or name == "parallel" else said)
        assert len(printed) == 1, f"{name}: they print different things"
        # Something else on the computer only ever adds cycles.
        least = {way: [min(values) for values in zip(*runs[way])] for way in ways}
        median = {way: statistics.median(run[0] for run in runs[way]) for way in ways}
        results[name] = {way: {"cycles": least[way][0], "median": median[way], "instructions": least[way][1], "memory": least[way][2], "bytes": built[way].stat().st_size} for way in ways}
        cells = [f"{least[first][0] / 1e6:,.0f} M"] + [f"{least[way][0] / least[first][0] - 1:+.1%} ({median[way] / median[first] - 1:+.1%})" for way in list(ways)[1:]]
        print(f"| {name} | {' | '.join(cells)} |", flush=True)
    del results["built"]
    (out / "results.json").write_text(json.dumps(results, indent=1) + "\n")
    for way in list(ways)[1:]:
        print(f"{way}: {statistics.geometric_mean(result[way]['cycles'] / result[first]['cycles'] for result in results.values()) - 1:+.1%} on average, the least of {ROUNDS} runs each, in brackets the median")


if __name__ == "__main__":
    main()
