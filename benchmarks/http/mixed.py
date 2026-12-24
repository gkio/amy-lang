"""Measures how long short requests take while others calculate for 3 ms each: `benchmarks/http/mixed.py`. Needs Rust and Go.

16 connections ask for a short answer every 5 ms, and `SLOW=3` others for one calculation after the other. `WORKERS=4,8` sets
the numbers of threads, `RUNS` how often everything runs. Servers take turns, and each run of one second starts a new one."""
import json
import os
import socket
import statistics
import subprocess
import threading
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
here, out = root / "benchmarks/http", root / "target/bench/http"
out.mkdir(parents=True, exist_ok=True)
RUNS, SLOW = int(os.environ.get("RUNS", "7")), int(os.environ.get("SLOW", "3"))
WORKERS = os.environ.get("WORKERS", "4,8").split(",")
for command in ([os.environ.get("AMY", root / "target/release/amy"), "build", here / "at_once.amy", "-o", out / "all"],
                ["cargo", "build", "--release", "--quiet", "--manifest-path", here / "rust/Cargo.toml", "--target-dir", out / "rust"],
                ["go", "build", "-o", out / "go", here / "server.go"]):
    subprocess.run(command, check=True)
SERVERS = {"Amy, answer()": (8108, out / "all"), "Rust, hyper": (8103, out / "rust/release/http-rust"), "Go": (8107, out / "go")}


def client(port, path, pause, end, took):
    """Asks until `end`, and adds how many microseconds each answer took."""
    with socket.create_connection(("127.0.0.1", port)) as connection:
        connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        while time.perf_counter() < end:
            start, answer = time.perf_counter(), b""
            connection.sendall(b"GET %s HTTP/1.1\r\nHost: x\r\n\r\n" % path)
            while b"\r\n\r\n" not in answer or len(answer.split(b"\r\n\r\n", 1)[1]) < int(answer.lower().split(b"content-length: ")[1].split(b"\r")[0]):
                more = connection.recv(4096)
                assert more, "the server closed a connection"
                answer += more
            took.append((time.perf_counter() - start) * 1e6)
            time.sleep(pause)


def measure(port, program, workers):
    server = subprocess.Popen([program], env={**os.environ, "AMY_WORKERS": workers, "GOMAXPROCS": workers, "WORKERS": workers})
    try:
        for _ in range(5000):
            try:
                socket.create_connection(("127.0.0.1", port)).close()
                break
            except ConnectionRefusedError:
                time.sleep(0.001)
        short, slow, end = [], [], time.perf_counter() + 1
        clients = [threading.Thread(target=client, args=(port, b"/hello", 0.005, end, short)) for _ in range(16)]
        clients += [threading.Thread(target=client, args=(port, b"/slow", 0, end, slow)) for _ in range(SLOW)]
        for one in clients:
            one.start()
        for one in clients:
            one.join()
    finally:
        server.kill()
        server.wait()
    short.sort()
    return {"p50": short[len(short) // 2], "p99": short[len(short) * 99 // 100], "calculations": len(slow)}


results = {}
for workers in WORKERS:
    for i in range(RUNS):
        names = list(SERVERS)
        for name in names[i % len(names):] + names[:i % len(names)]:
            results.setdefault(f"{workers} {name}", []).append(measure(*SERVERS[name], workers))
(out / "mixed.json").write_text(json.dumps({"load": os.getloadavg(), "results": results}, indent=1) + "\n")
print(f"load average {os.getloadavg()[0]:.0f}, {RUNS} runs, median (lowest to highest)\n")
print("| Threads | Server | P50 of a short request, µs | P99, µs | Calculations per second |\n| ---: | --- | ---: | ---: | ---: |")
for case, runs in results.items():
    workers, name = case.split(" ", 1)
    show = lambda key: f"{statistics.median(r[key] for r in runs):,.0f} ({min(r[key] for r in runs):,.0f} to {max(r[key] for r in runs):,.0f})"
    print(f"| {workers} | {name} | {show('p50')} | {show('p99')} | {show('calculations')} |")
