"""Compares HTTP servers in Amy, Rust (hyper) and Bun, each on one thread: `benchmarks/http/run.py`.

The load comes from the same computer. On a busy one, the processor time a server needs per request
says more than how many requests it answers per second."""
import json
import subprocess
import time
import urllib.error
import urllib.request
from pathlib import Path

ROUNDS, SECONDS, CONNECTIONS = 4, 3, 64
root = Path(__file__).resolve().parents[2]
out = root / "target/bench"


def sh(*command, **options):
    return subprocess.run(command, cwd=root, check=True, text=True, stdout=subprocess.PIPE, **options).stdout


def ps(server, what):
    return sh("ps", "-o", f"{what}=", "-p", str(server.pid)).strip()


def processor_time(server):
    total = 0.0
    for part in ps(server, "time").split(":"):
        total = total * 60 + float(part)
    return total


def fetch(port, path):
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}{path}") as answer:
            return answer.status, answer.read(), sorted(k.lower() for k in answer.headers if k.lower() != "connection")
    except urllib.error.HTTPError as answer:
        return answer.status, answer.read(), None


sh("cargo", "build", "--release", "--quiet")
sh("target/release/amy", "build", "benchmarks/http/http.amy", "-o", str(out / "http-amy"))
sh("cargo", "build", "--release", "--quiet", "--manifest-path", "benchmarks/http/rust/Cargo.toml", "--target-dir", str(out / "http-rust"))
sh("rustc", "-O", "benchmarks/http/load.rs", "-o", str(out / "load"))

servers = {
    "amy": (8101, [out / "http-amy"]),
    "bun": (8102, ["bun", root / "benchmarks/http/http.js"]),
    "rust": (8103, [out / "http-rust/release/http-rust"]),
}
running = {name: subprocess.Popen(command) for name, (_, command) in servers.items()}
try:
    time.sleep(1)
    first = [(fetch(port, "/hello"), fetch(port, "/other")) for port, _ in servers.values()]
    assert all(answer == first[0] for answer in first), first
    results = {name: [] for name in servers}
    for _ in range(ROUNDS):
        for name, (port, _) in servers.items():
            before = processor_time(running[name])
            rate = int(sh(str(out / "load"), str(port), str(CONNECTIONS), str(SECONDS)))
            used = processor_time(running[name]) - before
            results[name].append({"rate": rate, "microseconds": used * 1e6 / (rate * SECONDS), "kilobytes": int(ps(running[name], "rss"))})
finally:
    for server in running.values():
        server.kill()

(root / "benchmarks/results/http.json").write_text(json.dumps(results, indent=2) + "\n")
print("| Server | Requests per second, median | Best | Processor time per request | Memory |")
print("| --- | ---: | ---: | ---: | ---: |")
for name, runs in results.items():
    rates = sorted(run["rate"] for run in runs)
    middle = (rates[len(rates) // 2] + rates[(len(rates) - 1) // 2]) / 2
    best = min(run["microseconds"] for run in runs)
    print(f"| {name} | {middle:,.0f} | {rates[-1]:,} | {best:.2f} µs | {max(run['kilobytes'] for run in runs) / 1024:.1f} MiB |")
