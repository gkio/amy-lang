"""Shows the results in `benchmarks/results`: prints Markdown tables, and writes them into `benchmarks/report.html`."""
import json
import math
import statistics
import subprocess
from datetime import datetime
from pathlib import Path

import pictures

NAMES = {"amy": "**Amy**", "rust": "Rust", "rust-tuned": "Rust, tuned by hand", "cpp": "C++", "zig": "Zig, unchecked", "zig-safe": "Zig, checked", "go": "Go",
         "swift": "Swift", "mojo": "Mojo", "java": "Java", "bun": "JavaScript, Bun", "node": "JavaScript, Node"}
BENCHMARKS = {
    "fib": "Calling functions",
    "collatz": "Arithmetic",
    "sieve": "Finding primes",
    "sort": "Sorting numbers",
    "matrix": "Multiplying matrices",
    "strings": "Building 3 million texts",
    "lines": "Printing 2 million lines",
    "text": "Searching and replacing",
    "wc": "Counting words",
}
here = Path(__file__).parent


def programs(text):
    """The measurements of each language in a file that hyperfine wrote."""
    return {result["name"]: result["measurements"] for result in json.loads(text)["results"]}


def values(runs, key):
    return [run[key]["value"] for run in runs]


def cycles(runs):
    """What else the computer does can only add to the processor cycles a program needs, so the least is the closest."""
    return min(values(runs, "cpu_cycles"))


def memory(runs):
    return max(values(runs, "memory_peak_resident"))


def percentile(numbers, share):
    return sorted(numbers)[int(len(numbers) * share)]


def table(title, value, show):
    """One row for each language, the lowest number of each column in bold."""
    print(f"\n{title}\n\n| | {' | '.join(BENCHMARKS)} |\n| --- |{' ---: |' * len(BENCHMARKS)}")
    for language, shown in NAMES.items():
        if not any(language in versions for versions in results.values()):
            continue
        cells = []
        for versions in results.values():
            if language not in versions:
                cells.append("–")
                continue
            text = show(value(versions[language]))
            lowest = min(value(runs) for runs in versions.values())
            cells.append(f"**{text}**" if text == show(lowest) else text)
        print(f"| {shown} | {' | '.join(cells)} |")


def git(*command):
    return subprocess.run(["git", *command], cwd=here, capture_output=True, text=True, check=True).stdout


def history():
    """How many times the cycles of Amy the same program in Rust needed, in every version of the results in git."""
    commits = []
    for line in git("log", "--reverse", "--format=%h %at", "--", "results").splitlines():
        commit, time = line.split()
        ratios = {}
        for name in BENCHMARKS:
            found = subprocess.run(["git", "show", f"{commit}:./results/{name}.json"], cwd=here, capture_output=True, text=True)
            # Older files were written by a version of hyperfine that did not count cycles.
            if found.returncode == 0 and "cpu_cycles" in found.stdout:
                versions = programs(found.stdout)
                ratios[name] = cycles(versions["rust"]) / cycles(versions["amy"])
        if ratios and (not commits or ratios != commits[-1]["rust"]):
            commits.append({"commit": commit, "time": int(time), "rust": ratios})
    return commits


results = {name: programs((here / f"results/{name}.json").read_text()) for name in BENCHMARKS}

table("Processor cycles, in millions:", cycles, lambda n: f"{n / 1e6:.0f}")
table("Fastest time, in milliseconds:", lambda runs: min(values(runs, "time_wall_clock")), lambda n: f"{n * 1e3:.0f}")
table("Peak memory, in MiB:", memory, lambda n: f"{n / 2**20:.1f}")

print("\nCycles compared with Amy, as the geometric mean of the benchmarks a language has:\n")
for language, shown in NAMES.items():
    ratios = [cycles(versions[language]) / cycles(versions["amy"]) for versions in results.values() if language in versions]
    if ratios:
        print(f"- {shown}: {math.exp(sum(map(math.log, ratios)) / len(ratios)):.2f}")



def json_cost(file, program):
    """Cycles for each byte of text, without those for starting and for reading it once."""
    runs = file["programs"][program]
    least = {part: min(run["cycles"] for run in runs[part]) for part in runs}
    return (least["runs"] - least["start"]) / file["times"] / file["size"]


http = {}
for server, measured in json.loads((here / "results/http.json").read_text()).items():
    turns = {key: [turn[key] for turn in measured["rounds"]] for key in measured["rounds"][0]}
    http[server] = {
        "rate": statistics.median(turns["rate"]),
        "cycles": statistics.median(turns["cycles"]),
        # What else the computer does makes the P99 of any server ten times longer in some rounds. Every round has
        # thousands of requests, so pauses of the server itself are also in the calmest one.
        "p50": min(turns["p50"]),
        "p99": min(turns["p99"]),
        "memory": max(turns["bytes"]),
        "first": statistics.median(measured["first_answer"]),
    }

page = {
    "time": max(path.stat().st_mtime for path in (here / "results").iterdir()),
    "machine": (here / "results/machine.txt").read_text().splitlines(),
    "programs": [{
        "name": name,
        "title": title,
        "languages": {language: {
            "cycles": cycles(runs),
            "p50": statistics.median(values(runs, "time_wall_clock")) * 1e3,
            "worst": max(values(runs, "time_wall_clock")) * 1e3,
            "memory": memory(runs),
            "runs": len(runs),
        } for language, runs in results[name].items()},
    } for name, title in BENCHMARKS.items()],
    "http": http,
    "start": {name: {"p50": statistics.median(runs), "p99": percentile(runs, 0.99), "runs": len(runs)}
              for name, runs in json.loads((here / "results/start.json").read_text()).items()},
    "calls": {name: {key: statistics.median(run[key] for run in runs) for key in runs[0]}
              for name, runs in json.loads((here / "results/calls.json").read_text()).items()},
    "json": {kind: {name: {program: {"cost": json_cost(file, program), "memory": max(run["bytes"] for run in runs["runs"])}
                           for program, runs in file["programs"].items()}
                    for name, file in files.items()}
             for kind, files in json.loads((here / "results/json.json").read_text()).items()},
    "tests": {suite: {tool: {state: statistics.median(sample["ms"] for sample in samples) for state, samples in states.items()} for tool, states in tools.items()}
              for suite, tools in json.loads((here / "results/test.json").read_text())["suites"].items()},
    "history": history(),
}
pictures.draw(page)
data = json.dumps(page).replace("</", "<\\/")
(here / "report.html").write_text((here / "report.template.html").read_text().replace("DATA", data, 1))
print(f"\nUpdated {here / 'report.html'} at {datetime.now():%H:%M}")
