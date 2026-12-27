"""Compares HTTP clients that talk to one server on this computer: `benchmarks/client/run.py [AMY]`. Needs macOS, Rust, Node and Bun.

Every client runs in turns with the others. The processor time a client needs per request says more than how many
requests it makes per second, since the server takes a part of the same computer."""
import json
import os
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

ROUNDS = 5
root = Path(__file__).resolve().parents[2]
here, out = root / "benchmarks/client", root / "target/bench"
amy = sys.argv[1] if len(sys.argv) > 1 else str(root / "target/release/amy")
# What is asked for, how often, and by how many tasks at once.
CASES = {
    "small, one after the other": ("http", "/small", 10_000, 1),
    "small, 64 at once": ("http", "/small", 50_000, 64),
    "small, encrypted, 64 at once": ("https", "/small", 50_000, 64),
    "1 GB in 1,000 answers, 16 at once": ("http", "/large/1", 1_000, 16),
    "1 GB in 1,000 answers, encrypted": ("https", "/large/1", 1_000, 16),
}


def once(command, environment):
    """Seconds, processor seconds and megabytes at most, from `/usr/bin/time`."""
    run = subprocess.run(["/usr/bin/time", "-l", *command], env=environment, text=True, capture_output=True, timeout=120)
    assert run.returncode == 0, (command, run.stderr[-2000:])
    words = run.stderr.split()
    peak = int(words[words.index("peak") - 1])
    return int(run.stdout), float(words[words.index("real") - 1]), float(words[words.index("user") - 1]) + float(words[words.index("sys") - 1]), peak / 1e6


def main():
    out.mkdir(parents=True, exist_ok=True)
    build = {**os.environ, "CARGO_TARGET_DIR": str(out / "client-rust")}
    subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=here / "rust", env=build, check=True)
    subprocess.run([amy, "build", here / "client.amy", "-o", out / "client-amy"], check=True, stdout=subprocess.DEVNULL)
    clients = {
        "Amy": [out / "client-amy"],
        "Rust (reqwest)": [out / "client-rust/release/client"],
        "Bun": ["bun", here / "client.mjs"],
        "Node": ["node", here / "client.mjs"],
    }
    with tempfile.TemporaryDirectory() as folder:
        server = subprocess.Popen([out / "client-rust/release/server", folder], stdout=subprocess.PIPE, text=True)
        try:
            plain, secure = server.stdout.readline().split()
            certificate = f"{folder}/cert.pem"
            environment = {**os.environ, "NODE_EXTRA_CA_CERTS": certificate}
            results = {}
            for case, (scheme, path, requests, tasks) in CASES.items():
                url = f"{scheme}://localhost:{secure if scheme == 'https' else plain}{path}"
                expected = requests // tasks * tasks * (1 << 20 if path.startswith("/large") else 1024)
                runs = {name: [] for name in clients}
                for _ in range(ROUNDS):
                    for name, command in clients.items():
                        count, *numbers = once([*command, url, str(requests), str(tasks), certificate], environment)
                        assert count == expected, (case, name, count, expected)
                        runs[name].append(numbers)
                print(f"\n{case}")
                for name, numbers in runs.items():
                    seconds, busy, peak = (statistics.median(column) for column in zip(*numbers))
                    results.setdefault(case, {})[name] = [seconds, busy, peak]
                    print(f"  {name:15} {seconds:6.2f} s  {requests / seconds:9,.0f}/s  {busy * 1e6 / requests:8.1f} us of processor each  {peak:7.1f} MB")
            (out / "client.json").write_text(json.dumps(results, indent=1))
        finally:
            server.kill()


main()
