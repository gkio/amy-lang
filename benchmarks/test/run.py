"""Compares `amy test` with the test runners of Rust, Go, Bun and Node: `python3 benchmarks/test/run.py`.

Needs cargo, go, bun and node, and nothing of the network. Takes about 20 minutes, and the computer should have nothing
else to do. `python3 benchmarks/test/run.py quick` takes a little over two minutes and writes no results. `suites.py` says what is tested and
`resources.py` measures memory and disk. Everything they make is in `target/bench/test` and deleted at the end.
`python3 benchmarks/test/run.py large` runs only the 100,000 tests, and writes no results either.

`python3 benchmarks/test/run.py try` measures nothing. It writes 1,000 tests for each tool to `target/try`, to run and change by hand."""
import hashlib
import json
import os
import platform
import random
import re
import shutil
import statistics
import subprocess
import sys
import time
from datetime import datetime, timezone

sys.dont_write_bytecode = True
import resources
from suites import COMMAND, FILE, LARGE, LIMIT, SUITES, TOOLS, Project, amy, out, prepare, prove, root

quick = sys.argv[1:] == ["quick"]
FRESH, EDITS, WARM_UP, UNCHANGED = (3, 5, 1, 10) if quick else (10, 10, 3, 30)
# The order of the tools changes in every round, in a way that can be repeated.
ORDER = 20261223
orders = random.Random(ORDER)
results = root / "benchmarks/results/test.json"


def measure(project, command=None):
    """Runs the tests once and returns how long it took, and what was printed. A wrong result ends everything."""
    before = time.perf_counter()
    result = project.run(command=command)
    took = (time.perf_counter() - before) * 1000
    project.check(result)
    return sample(took, result)


def sample(took, result):
    return {"ms": round(took, 3), "bytes": len(result.stdout) + len(result.stderr)}


def rounds(count, samples, state, turn):
    """`count` times, one turn for every tool."""
    for _ in range(count):
        for tool in orders.sample(list(samples), len(samples)):
            samples[tool].setdefault(state, []).append(turn(tool))


def fresh(suite, samples, projects):
    """New projects with new numbers in them, so that nothing in a cache fits. The one of the last round stays."""
    def turn(tool):
        project = Project(tool, suite, out / "run" / tool, orders.randrange(1, 1000000))
        projects[tool] = project
        return measure(project)
    rounds(FRESH, samples, "fresh", turn)


def edited(samples, projects, state, edit):
    def turn(tool):
        edit(projects[tool])
        return measure(projects[tool])
    rounds(EDITS, samples, state, turn)


def optimized(suite):
    """Rust with `--release`. Go always optimizes, and Amy never does for tests."""
    command, samples = [*COMMAND["Rust"], "--release"], {"fresh": [], "unchanged": [], "edit": []}
    for _ in range(FRESH):
        project = Project("Rust", suite, out / "run" / "Rust", orders.randrange(1, 1000000))
        samples["fresh"].append(measure(project, command))
    for _ in range(UNCHANGED):
        samples["unchanged"].append(measure(project, command))
    for _ in range(EDITS):
        project.edit_test()
        samples["edit"].append(measure(project, command))
    return samples


def large(suite):
    """Every tool once with new files and three times without a change, unless it takes too long."""
    samples = {}
    for tool in TOOLS:
        # Go and Rust want all files of a package at once, which nobody would write this way.
        if suite.files > 1000 and tool in ("Rust", "Go"):
            continue
        project = Project(tool, suite, out / "run" / tool, orders.randrange(1, 1000000))
        samples[tool] = []
        for _ in range(4):
            before = time.perf_counter()
            try:
                result = project.run(limit=LIMIT)
            except subprocess.TimeoutExpired:
                samples[tool] = None
                break
            took = (time.perf_counter() - before) * 1000
            project.check(result)
            samples[tool].append(sample(took, result))
        shutil.rmtree(project.folder)
        times = samples[tool] and [run["ms"] for run in samples[tool]]
        print(f"{suite.name}, {tool}:", f"first {times[0]:.0f} ms, then {statistics.median(times[1:]):.0f} ms" if times else f"not done after {LIMIT} s", flush=True)
    return samples


def built(projects):
    """How to run what is already built, without looking at the sources. Amy keeps nothing, Bun and Node build nothing."""
    environment = lambda tool: {"cwd": projects[tool].source, "env": projects[tool].environment, "check": True, "capture_output": True}
    messages = subprocess.run(["cargo", "test", "--lib", "--no-run", "--message-format=json"], **environment("Rust")).stdout
    [rust] = {message["executable"] for message in map(json.loads, messages.splitlines()) if message.get("executable")}
    subprocess.run(["go", "test", "-c", "-o", "suite.test", "."], **environment("Go"))
    runs = {"Rust": lambda: projects["Rust"].run(command=[rust]), "Go": lambda: projects["Go"].run(command=["./suite.test"])}

    def turn(tool):
        before = time.perf_counter()
        result = runs[tool]()
        return sample((time.perf_counter() - before) * 1000, result)
    return runs, turn


def machine():
    def said(*command):
        done = subprocess.run(command, cwd=root, capture_output=True, text=True)
        return done.stdout.strip() if done.returncode == 0 else "unknown"
    mac = platform.system() == "Darwin"
    changes = said("git", "status", "--short", "--untracked-files=all")
    home = os.path.expanduser("~")
    return {
        "date": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "system": f"{platform.system()} {platform.release()} {platform.machine()}",
        "processor": said("sysctl", "-n", "machdep.cpu.brand_string") if mac else platform.processor(),
        "cores": os.cpu_count(),
        "memory in bytes": os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES"),
        "power": said("pmset", "-g", "batt").splitlines()[0] if mac else "unknown",
        "load": os.getloadavg(),
        "amy": said("git", "rev-parse", "HEAD"),
        "changed files": len(changes.splitlines()),
        "sha256 of amy": hashlib.sha256(amy.read_bytes()).hexdigest(),
        "clang": said("clang", "--version").splitlines()[0],
        "rust": said("rustc", "--version"),
        "cargo": said("cargo", "--version"),
        "go": said("go", "version"),
        "bun": said("bun", "--version"),
        "node": said("node", "--version"),
        "commands": {tool: " ".join(command).replace(str(root), ".") for tool, command in COMMAND.items()},
        "go cache": str(out / "go-cache").replace(home, "~"),
        "order": ORDER,
    }


def percentile(numbers, share):
    return sorted(numbers)[min(int(len(numbers) * share), len(numbers) - 1)]


def fastest(times):
    """The tool with the smallest median, unless the middle halves of two overlap."""
    order = sorted((tool for tool in times if times[tool]), key=lambda tool: statistics.median(times[tool]))
    first, second = order[:2]
    if percentile(times[first], 0.75) >= percentile(times[second], 0.25):
        return f"{first} or {second}"
    return f"{first}, {statistics.median(times[second]) / statistics.median(times[first]):.1f}× {second}"


def table(suites):
    for state, title in [("fresh", "Fresh build"), ("unchanged", "Unchanged rerun"), ("edit", "After an edit to one test"), ("shared edit", "After an edit to a file all others use"), ("built", "Only running what is built")]:
        print(f"\n{title}, median and range in ms:\n\n| | {' | '.join(TOOLS)} | Fastest |\n| --- |{' ---: |' * len(TOOLS)} --- |")
        for suite, tools in suites.items():
            if not any(state in samples for samples in tools.values()):
                continue
            cells = []
            for tool in TOOLS:
                times = [sample["ms"] for sample in tools[tool].get(state, [])]
                late = f", p95 {percentile(times, 0.95):.0f}" if state == "unchanged" else ""
                cells.append(f"{statistics.median(times):.1f} ({min(times):.0f}–{max(times):.0f}{late})" if times else "–")
            print(f"| {suite} | {' | '.join(cells)} | {fastest({tool: [sample['ms'] for sample in tools[tool].get(state, [])] for tool in TOOLS})} |")


def by_hand():
    """The second suite for every tool, and how to run it."""
    subprocess.run(["cargo", "build", "--release", "--quiet", "--locked"], cwd=root, check=True)
    print("1,000 tests, written once for each tool. Copy a line to run them, and again for a run without changes:\n")
    for tool in TOOLS:
        project = Project(tool, SUITES[1], root / "target/try" / tool.lower(), 42)
        print(f"  (cd {project.source} && time {' '.join(COMMAND[tool])})")
    print(f"\nThen change a number in the {FILE['Amy'].format(0)} of Amy, or its counterpart, and run it again: that test has to fail.")
    print(f"To delete everything: rm -r {root / 'target/try'}")


def main():
    for name in ["cargo", "go", "bun", "node"]:
        if not shutil.which(name):
            raise SystemExit(f"{name} is not installed")
    shutil.rmtree(out, ignore_errors=True)
    prepare()
    if sys.argv[1:] == ["large"]:
        for suite in LARGE:
            large(suite)
        return shutil.rmtree(out)
    for suite in SUITES[:3] if quick else SUITES:
        for tool in TOOLS:
            prove(tool, suite)
    print("Every tool runs every test, and none repeats an old result.", flush=True)

    measured = {"machine": machine(), "suites": {}}
    for suite in SUITES[:3] if quick else SUITES:
        samples, projects = {tool: {} for tool in TOOLS}, {}
        load = [os.getloadavg()[0]]
        fresh(suite, samples, projects)
        for tool in TOOLS:
            for _ in range(WARM_UP):
                measure(projects[tool])
        rounds(UNCHANGED, samples, "unchanged", lambda tool: measure(projects[tool]))
        runs, turn = built(projects)
        rounds(UNCHANGED, {tool: samples[tool] for tool in runs}, "built", turn)
        edited(samples, projects, "edit", Project.edit_test)
        if suite.files > 1:
            edited(samples, projects, "shared edit", Project.edit_shared)
        measured["suites"][suite.name] = samples
        measured["machine"].setdefault("load around each suite", {})[suite.name] = load + [os.getloadavg()[0]]
        print(suite.name, "is done", flush=True)
        shutil.rmtree(out / "run")
    table(measured["suites"])
    if quick:
        return shutil.rmtree(out)
    measured["Rust, optimized"] = optimized(SUITES[1])
    measured["large"] = {suite.name: large(suite) for suite in LARGE}
    measured["resources"] = resources.measure()
    shutil.rmtree(out)
    print(f"\nRust with --release, {SUITES[1].name}, median in ms:", {state: round(statistics.median(sample["ms"] for sample in samples)) for state, samples in measured["Rust, optimized"].items()})
    resources.table(measured["resources"])
    results.write_text(json.dumps(measured, indent=1) + "\n")
    subprocess.run([sys.executable, str(root / "benchmarks/report.py")], stdout=subprocess.DEVNULL, check=True)


if __name__ == "__main__":
    by_hand() if sys.argv[1:] == ["try"] else main()
