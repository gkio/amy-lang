"""What messages about failures cost programs that never fail: `benchmarks/log/cost.py <amy from before>`.

Builds the same programs with both compilers, and compares their speed, their size, and what `amy run` keeps for them.
Writes benchmarks/results/log-cost.json. Counts instructions and cycles, so it needs macOS."""
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

WARMUPS, RUNS = 1, 10
root = Path(__file__).resolve().parents[2]
out = root / "target/bench/log-cost"
shutil.rmtree(out, ignore_errors=True)
out.mkdir(parents=True)
subprocess.run(["cargo", "build", "--release", "--quiet", "--locked"], cwd=root, check=True)
compilers = {"before": sys.argv[1], "now": str(root / "target/release/amy")}

# Recursion that checks an index each time: nothing here has more to lose.
(out / "checked.amy").write_text("""function down(xs: i64[], n: i64): i64 { return n == 0 ? xs[0] : down(xs, n - 1) + xs[n & 7]; }
const xs = [1, 2, 3, 4, 5, 6, 7, 8];
let total = 0;
for (let i = 0; i < 200000; i++) total += down(xs, 1000 + (i & 1));
print(total);
""")
(out / "handled.amy").write_text("""function half(n: i64): i64 throws { if (n % 2 != 0) throw new Error(`${n} is odd`); return n / 2; }
let total = 0;
for (let i = 0; i < 2000000; i++) { try { total += try half(i); } catch (e) { total += e.message.length; } }
print(total);
""")
sources = {name: root / f"benchmarks/{name}/{name}.amy" for name in "fib collatz sieve sort matrix strings lines text wc".split()}
sources |= {"hello": root / "benchmarks/start/hello.amy", "checked": out / "checked.amy", "handled": out / "handled.amy"}
inputs = {}
for name in ["text", "wc"]:
    inputs[name] = [str(out / f"{name}.txt")]
    with open(inputs[name][0], "wb") as file:
        subprocess.run([sys.executable, str(root / f"benchmarks/{name}/input.py")], stdout=file, check=True)


def measured(command, **more):
    """Runs a command: its output, and what the system counted for it."""
    result = subprocess.run(["/usr/bin/time", "-l", *command], capture_output=True, check=True, **more)
    said = result.stderr.decode()
    number = lambda what: int(re.search(rf"(\d+)\s+{what}", said)[1])
    return result.stdout, {"instructions": number("instructions retired"), "cycles": number("cycles elapsed"), "memory": number("peak memory footprint")}


report = {"runs": RUNS, "programs": {}, "cache": {}}
print("| | Instructions | Cycles | Most memory | Program |\n| --- | ---: | ---: | ---: | ---: |")
for name, source in sources.items():
    runs, sizes, outputs = {version: [] for version in compilers}, {}, set()
    for version, amy in compilers.items():
        subprocess.run([amy, "build", str(source), "-o", str(out / f"{name}-{version}")], check=True)
        sizes[version] = os.path.getsize(out / f"{name}-{version}")
    for i in range(WARMUPS + RUNS):
        for version in list(compilers)[:: 1 if i % 2 else -1]:
            printed, counted = measured([str(out / f"{name}-{version}"), *inputs.get(name, [])])
            outputs.add(printed)
            if i >= WARMUPS:
                runs[version].append(counted)
    assert len(outputs) == 1, name
    least = {version: {what: min(run[what] for run in runs[version]) for what in runs[version][0]} for version in runs}
    change = lambda what: f"{least['now'][what] / least['before'][what] - 1:+.1%}"
    print(f"| {name} | {change('instructions')} | {change('cycles')} | {change('memory')} | {sizes['before'] / 1024:.0f} → {sizes['now'] / 1024:.0f} KiB |")
    report["programs"][name] = {"runs": runs, "sizes": sizes}
    sys.stdout.flush()

print("\n| `amy run` | Before | Now |\n| --- | ---: | ---: |")
rows = {}
for version, amy in compilers.items():
    folder, cache = out / f"calls-{version}", out / f"cache-{version}"
    shutil.copytree(root / "examples/calls", folder)
    main = folder / "main.amy"

    def kept():
        """How many bytes all files in the cache have."""
        return sum(f.stat().st_size for f in cache.rglob("*") if f.is_file())

    def start():
        env = os.environ | {"XDG_CACHE_HOME": str(cache)}
        return measured([amy, "run", str(main), str(root / "crates/amy_cli/tests/calls/project"), "--list"], env=env)[1]["memory"], kept()

    first, size = start()
    again = [start() for _ in range(5)]
    assert all(after == size for _, after in again)
    main.write_text(main.read_text().replace("const none = -1\n", 'const none = -1\nprint("changed")\n'))
    _, edited = start()
    rows[version] = {"cache after the first run": size, "cache after five more": again[-1][1], "cache after a change": edited,
                     "most memory of the first run": first, "most memory of the others": min(memory for memory, _ in again)}
for what in rows["now"]:
    print(f"| {what} | {rows['before'][what] / 1024:,.0f} KiB | {rows['now'][what] / 1024:,.0f} KiB |")
report["cache"] = rows
(root / "benchmarks/results/log-cost.json").write_text(json.dumps(report, indent=1) + "\n")
