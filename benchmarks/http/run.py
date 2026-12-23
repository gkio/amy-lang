"""Compares HTTP servers, each on one thread: `benchmarks/http/run.py`. Needs macOS, Rust, Go, Bun and Node.

The load comes from the same computer. On a busy one, the processor cycles a server needs per request
say more than how many requests it answers per second."""
import ctypes
import json
import os
import resource
import socket
import statistics
import subprocess
import time
import urllib.error
import urllib.request
from pathlib import Path

ROUNDS, SECONDS, CONNECTIONS, IDLE, STARTS = 7, 1, 64, 1000, 15
# Requests per second while measuring how long an answer takes. Every server here can do more, also on a busy computer:
# at its limit, a server would only show how long its queue is.
RATE = 5000
root = Path(__file__).resolve().parents[2]
out = root / "target/bench"


def sh(*command, **options):
    return subprocess.run(command, cwd=root, check=True, text=True, stdout=subprocess.PIPE, **options).stdout


def usage(server):
    """The processor cycles a process has used, and its memory now, from `proc_pid_rusage`."""
    numbers = (ctypes.c_uint64 * 64)()
    assert ctypes.CDLL(None).proc_pid_rusage(server.pid, 4, numbers) == 0
    return numbers[32], numbers[8]


def launch(command):
    return subprocess.Popen(command, env={**os.environ, "NODE_ENV": "production"})


def first_answer(port, command):
    """Milliseconds from launching a server to its first answer."""
    before = time.perf_counter()
    server = launch(command)
    try:
        while True:
            try:
                connection = socket.create_connection(("127.0.0.1", port))
                break
            except ConnectionRefusedError:
                assert time.perf_counter() - before < 5, command
                time.sleep(0.0001)
        with connection:
            connection.sendall(b"GET /hello HTTP/1.1\r\nHost: x\r\n\r\n")
            answer = b""
            while not answer.endswith(b"Hello, World!"):
                part = connection.recv(4096)
                assert part, answer
                answer += part
        return (time.perf_counter() - before) * 1000
    finally:
        server.kill()
        server.wait()


def fetch(port, path):
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}{path}") as answer:
            return answer.status, answer.read(), sorted(k.lower() for k in answer.headers if k.lower() not in ("connection", "keep-alive"))
    except urllib.error.HTTPError as answer:
        return answer.status, answer.read(), None


sh("cargo", "build", "--release", "--quiet")
sh("target/release/amy", "build", "benchmarks/http/http.amy", "-o", str(out / "http-amy"))
sh("cargo", "build", "--release", "--quiet", "--manifest-path", "benchmarks/http/rust/Cargo.toml", "--target-dir", str(out / "http-rust"))
sh("bun", "install", "--frozen-lockfile", "--cwd", "benchmarks/http", stderr=subprocess.DEVNULL)
sh("go", "build", "-o", str(out / "http-go"), "benchmarks/http/server.go")
sh("rustc", "-O", "benchmarks/http/load.rs", "-o", str(out / "load"))

here = root / "benchmarks/http"
servers = {
    "Amy": (8101, [out / "http-amy"]),
    "Rust, hyper": (8103, [out / "http-rust/release/http-rust"]),
    "Go": (8107, [out / "http-go"]),
    "Bun": (8102, ["bun", here / "bun.js"]),
    "Elysia on Bun": (8105, ["bun", here / "elysia.js"]),
    "Hono on Bun": (8104, ["bun", here / "hono.js"]),
    "Node": (8106, ["node", here / "node.js"]),
}
results = {name: {"first_answer": [], "rounds": [], "rounds_with_idle": []} for name in servers}
for _ in range(STARTS):
    for name, (port, command) in servers.items():
        results[name]["first_answer"].append(first_answer(port, command))

resource.setrlimit(resource.RLIMIT_NOFILE, (8192, resource.getrlimit(resource.RLIMIT_NOFILE)[1]))
running = {name: launch(command) for name, (_, command) in servers.items()}


def measure(rounds):
    # The first round is not counted, so that JavaScript engines can compile what is used often. Each round starts
    # with another server, so that none always follows the same one.
    order = list(servers.items())
    for turn in range(ROUNDS + 1):
        order.append(order.pop(0))
        for name, (port, _) in order:
            before, _ = usage(running[name])
            rate = int(sh(str(out / "load"), str(port), str(CONNECTIONS), str(SECONDS)))
            after, memory = usage(running[name])
            result = {"rate": rate, "cycles": (after - before) / (rate * SECONDS), "bytes": memory}
            if rounds == "rounds":
                waits = sh(str(out / "load"), str(port), str(CONNECTIONS), str(SECONDS), str(RATE)).split()
                result |= zip(["p50", "p90", "p99", "p99.9"], map(float, waits))
            if turn > 0:
                results[name][rounds].append(result)


try:
    time.sleep(1)
    answers = [(fetch(port, "/hello"), fetch(port, "/other")) for port, _ in servers.values()]
    assert all(answer == answers[0] for answer in answers), answers
    measure("rounds")
    idle = []
    for port, _ in servers.values():
        for _ in range(IDLE):
            idle.append(socket.create_connection(("127.0.0.1", port)))
            time.sleep(0.0002)
    measure("rounds_with_idle")
finally:
    for server in running.values():
        server.kill()

(root / "benchmarks/results/http.json").write_text(json.dumps(results, indent=2) + "\n")
print(f"| Server | Cycles per request | With {IDLE:,} idle connections | Requests per second, median | Best | P50, calmest round | P99, calmest round | Memory | First answer after |")
print("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
for name, result in results.items():
    rates, cycles, memory, p50, p99 = ([turn[key] for turn in result["rounds"]] for key in ("rate", "cycles", "bytes", "p50", "p99"))
    idle_cycles = [turn["cycles"] for turn in result["rounds_with_idle"]]
    print(f"| {name} | {statistics.median(cycles):,.0f} | {statistics.median(idle_cycles):,.0f} | {statistics.median(rates):,.0f}"
          f" | {max(rates):,} | {min(p50) / 1000:.2f} ms | {min(p99) / 1000:.2f} ms | {max(memory) / 2**20:.1f} MiB | {statistics.median(result['first_answer']):.1f} ms |")
subprocess.run(["python3", str(root / "benchmarks/report.py")], stdout=subprocess.DEVNULL, check=True)
