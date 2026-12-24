"""Compares HTTP servers on several threads: `benchmarks/http/scale.py`. Needs Rust, Go and Bun, on macOS or Linux.

`WORKERS=1,4,8` sets the numbers of threads, `RUNS` how often everything runs, `ONLY` which servers, `RATE` how many
requests a second there are while measuring how long an answer takes, and `IDLE` how many connections do nothing while
measuring memory: macOS keeps the port of each for half a minute, and has 16,000. Servers take turns, and each run starts a new one. Processor time and memory are those of the whole
process, as the system reports them at its end. Bun has one thread for each process, so it gets several processes where
the system shares a port among them, which is on Linux.

The load comes from the same computer. `load busy` is how much of the time its threads were computing: near 100 %, the
load is the limit, and not the server."""
import atexit
import json
import os
import resource
import signal
import socket
import statistics
import subprocess
import sys
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
here, out = root / "benchmarks/http", root / "target/bench/http"
out.mkdir(parents=True, exist_ok=True)
RUNS = int(os.environ.get("RUNS", "7"))
WORKERS = [int(n) for n in os.environ.get("WORKERS", "1,4,8").split(",")]
RATE, IDLE = int(os.environ.get("RATE", "5000")), int(os.environ.get("IDLE", "300"))
CONNECTIONS, THREADS = 64, 8
LINUX = os.uname().sysname == "Linux"
REQUEST = b"GET /hello HTTP/1.1\r\nHost: x\r\n\r\n"

amy = os.environ.get("AMY", str(root / "target/release/amy"))
for command in ([amy, "build", here / "http.amy", "-o", out / "one"], [amy, "build", here / "at_once.amy", "-o", out / "all"],
                ["cargo", "build", "--release", "--quiet", "--manifest-path", here / "rust/Cargo.toml", "--target-dir", out / "rust"],
                ["go", "build", "-o", out / "go", here / "server.go"], ["rustc", "-O", here / "load.rs", "-o", out / "load"]):
    subprocess.run(command, check=True)
servers = {"Amy, next()": (8101, [out / "one"]), "Amy, answer()": (8108, [out / "all"]), "Rust, hyper": (8103, [out / "rust/release/http-rust"]),
           "Go": (8107, [out / "go"]), "Bun": (8102, ["bun", here / "bun.js"])}
servers = {name: s for name, s in servers.items() if name in os.environ.get("ONLY", name).split(";")}
resource.setrlimit(resource.RLIMIT_NOFILE, (min(20000, resource.getrlimit(resource.RLIMIT_NOFILE)[1]), resource.getrlimit(resource.RLIMIT_NOFILE)[1]))


def connect(port):
    for _ in range(5000):
        try:
            return socket.create_connection(("127.0.0.1", port))
        except ConnectionRefusedError:
            time.sleep(0.001)
    raise SystemExit(f"nobody listens on {port}")


def ask(port):
    connection = connect(port)
    connection.sendall(REQUEST)
    answer = b""
    while not answer.endswith(b"Hello, World!"):
        answer += connection.recv(4096)
    return connection


def end(process):
    """Ends a process and returns the seconds of processor time and the KB of memory it needed."""
    process.kill()
    _, process.returncode, usage = os.wait4(process.pid, 0)
    return usage.ru_utime + usage.ru_stime, usage.ru_maxrss / (1 if LINUX else 1024)


def load(port, *args):
    """What the load prints, and how much of the time its threads were busy."""
    start = time.perf_counter()
    child = subprocess.Popen([out / "load", str(port), str(CONNECTIONS), *map(str, args)], env={**os.environ, "THREADS": str(THREADS)}, stdout=subprocess.PIPE, text=True)
    said = child.stdout.read().split()
    _, child.returncode, usage = os.wait4(child.pid, 0)
    assert child.returncode == 0, "an answer was wrong or missing"
    return [float(x) for x in said], (usage.ru_utime + usage.ru_stime) / (time.perf_counter() - start) / THREADS


def measure(name, workers):
    global running
    port, command = servers[name]
    environment = {**os.environ, "AMY_WORKERS": str(workers), "GOMAXPROCS": str(workers), "WORKERS": str(workers)}
    start = lambda: [subprocess.Popen(command, env=environment) for _ in range(workers if name == "Bun" else 1)]
    running = start()
    ask(port).close()
    (warm,), _ = load(port, 1)
    (rate,), busy = load(port, 1)
    (p50, _, p99, _), _ = load(port, 1, RATE)
    ended = [end(process) for process in running]
    result = {"rate": rate, "busy": busy * 100, "p50": p50, "p99": p99, "cpu": sum(cpu for cpu, _ in ended) / (warm + rate + RATE) * 1e6, "peak": sum(kb for _, kb in ended) / 1024}
    running = start()
    ask(port).close()
    time.sleep(0.05)
    size = lambda: sum(int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(process.pid)])) for process in running)
    before = size()
    idle = [ask(port) for _ in range(IDLE)]
    result["idle"] = (size() - before) / IDLE
    for connection in idle:
        connection.close()
    for process in running:
        end(process)
    return result


running = []
atexit.register(lambda: [process.kill() for process in running if process.returncode is None])
signal.signal(signal.SIGTERM, lambda *_: sys.exit("ended early"))
results = {}
for workers in WORKERS:
    # The first way of Amy and, on macOS, Bun cannot use more than one thread.
    taking = [name for name in servers if workers == 1 or name not in (["Amy, next()"] if LINUX else ["Amy, next()", "Bun"])]
    for _ in range(RUNS):
        taking.append(taking.pop(0))
        for name in taking:
            results.setdefault(f"{workers} {name}", []).append(measure(name, workers))
(out / "scale.json").write_text(json.dumps({"load": os.getloadavg(), "results": results}, indent=1))

print(f"load average {os.getloadavg()[0]:.0f}, {RUNS} runs, median (lowest to highest)\n")
print("| Threads | Server | Requests per second | Processor time per request, µs | P50, µs | P99, µs | Peak memory, MB | KB per idle connection | Load busy |")
print("| ---: | --- |" + " ---: |" * 7)
for case, runs in results.items():
    workers, name = case.split(" ", 1)
    show = lambda key, form: f"{statistics.median(r[key] for r in runs):{form}} ({min(r[key] for r in runs):{form}} to {max(r[key] for r in runs):{form}})"
    print(f"| {workers} | {name} | {show('rate', ',.0f')} | {show('cpu', '.1f')} | {show('p50', '.0f')} | {show('p99', '.0f')} | {show('peak', '.1f')} | {show('idle', '.1f')} | {statistics.median(r['busy'] for r in runs):.0f} % |")
