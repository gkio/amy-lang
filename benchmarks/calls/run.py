"""Finds every use of a name in the source of VS Code: `benchmarks/calls/run.py <folder>`.

<folder> needs `git clone --depth 1 --branch 1.105.0 https://github.com/microsoft/vscode`, and in the same place
`npm install typescript@7.1.2 tsrs@7.1.0`. The other two only read and parse the files here (`--noCheck`). That is not
the same work: they keep the whole syntax and read the types of the language, but do not connect the files' functions.
"""
import json
import re
import statistics
import subprocess
import sys
from pathlib import Path

ROUNDS = 7
root = Path(__file__).resolve().parents[2]
folder = Path(sys.argv[1]).resolve()
source = folder / "vscode/src"
out = root / "target/bench"
out.mkdir(parents=True, exist_ok=True)

subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=root, check=True)
amy = [str(root / "target/release/amy"), "build", str(root / "examples/calls/main.amy"), "-o", str(out / "calls")]
subprocess.run(amy, check=True)
# The programs themselves, not the scripts that start them with Node.
[go] = folder.glob("node_modules/@typescript/typescript-*/lib/tsc")
[rust] = folder.glob("node_modules/@tsrs/*/tsrs")
options = ["-p", str(source / "tsconfig.json"), "--noEmit", "--noCheck", "--incremental", "false"]
tools = {
    "Amy": [str(out / "calls"), str(source), "nothing_has_this_name"],
    "TypeScript 7 (Go)": [str(go), *options],
    "tsrs (Rust)": [str(rust), *options],
}


def run(command):
    report = subprocess.run(["/usr/bin/time", "-l", *command], capture_output=True, text=True).stderr
    find = lambda pattern: float(re.search(pattern, report)[1])
    return {
        "seconds": find(r"([\d.]+) real"),
        "processor seconds": round(find(r"([\d.]+) user") + find(r"([\d.]+) sys"), 2),
        "MiB": round(find(r"(\d+)\s+maximum resident") / 2**20, 1),
        "M cycles": round(find(r"(\d+)\s+cycles elapsed") / 1e6),
    }


runs = {name: [] for name in tools}
for _ in range(ROUNDS):
    for name, command in tools.items():
        runs[name].append(run(command))

(root / "benchmarks/results/calls.json").write_text(json.dumps(runs, indent=2) + "\n")
print("| Program | Seconds | Processor seconds | MiB | M cycles |\n| --- | ---: | ---: | ---: | ---: |")
for name, all in runs.items():
    print(f"| {name} | " + " | ".join(f"{statistics.median(run[key] for run in all):g}" for key in all[0]) + " |")
