"""Replays the same edits with Amy's document code and with small programs in Rust, Go and TypeScript on Bun.
It is about texts and positions only and says nothing about compilers.

    document/run.py <folder for programs> <file for the results> [processes] [rounds]

Every program first checks each position and the final text against what trace.py worked out, and then measures itself."""
import json
import math
import pathlib
import subprocess
import sys
import time

here = pathlib.Path(__file__).parent
work, results = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
processes, rounds = (int(n) for n in (sys.argv[3:] + ["10", "20"][len(sys.argv) - 3 :]))
WARM_UP = 10

work.mkdir(parents=True, exist_ok=True)
subprocess.run([sys.executable, here / "trace.py", work], check=True)
subprocess.run(["rustc", "--edition=2024", "-Copt-level=3", "-Ccodegen-units=1", "-Cpanic=abort", "-Adead_code", "-o", work / "document-rust", here / "document.rs"], check=True)
subprocess.run(["go", "build", "-o", work / "document-go", here / "document.go"], check=True)
commands = {
    "Amy": [work / "document-rust", "amy"],
    "Rust": [work / "document-rust", "rust"],
    "Go": [work / "document-go"],
    "TypeScript on Bun": ["bun", here / "document.ts"],
}


def percentile(values, p):
    """The smallest value that at least this part of them does not exceed."""
    return sorted(values)[math.ceil(len(values) * p) - 1]


empty = work / "empty.trace"
empty.write_text("")
# macOS examines a new program before its first start, which takes far longer than the start.
for command in commands.values():
    subprocess.run([*command, empty, "0"], check=True)
samples = []
for process in range(processes):
    order = list(commands)
    order = order[process % len(order) :] + order[: process % len(order)]
    for name in order:
        begin = time.monotonic_ns()
        subprocess.run([*commands[name], empty, "0"], check=True)
        samples.append({"program": name, "trace": "start and exit", "process": process, "ns": [time.monotonic_ns() - begin]})
        for trace in sorted(work.glob("*-*.trace")):
            out = subprocess.run([*commands[name], trace, str(WARM_UP + rounds)], check=True, capture_output=True, text=True).stdout
            samples.append({"program": name, "trace": trace.stem, "process": process, "ns": [int(n) for n in out.split()][WARM_UP:]})

results.write_text(json.dumps({"processes": processes, "rounds": rounds, "warm_up": WARM_UP, "samples": samples}))
print("| trace | program | n | median ms | p95 ms | max ms | medians of processes |\n| --- | --- | ---: | ---: | ---: | ---: | --- |")
for trace in sorted({s["trace"] for s in samples}):
    for name in commands:
        runs = [[ns / 1e6 for ns in s["ns"]] for s in samples if s["program"] == name and s["trace"] == trace]
        all_ = [ms for run in runs for ms in run]
        medians = [percentile(run, 0.5) for run in runs]
        print(f"| {trace} | {name} | {len(all_)} | {percentile(all_, .5):.3f} | {percentile(all_, .95):.3f} | {max(all_):.3f} | {min(medians):.3f}–{max(medians):.3f} |")
