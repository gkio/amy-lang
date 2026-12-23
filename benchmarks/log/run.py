"""Compares messages, inspected values and errors in Amy, Rust, Go and Bun: `benchmarks/log/run.py`.

Leaves out languages that are not installed. Everything it makes is in target/bench/log and in benchmarks/results/log.json."""
import json
import os
import platform
import pty
import random
import shutil
import socket
import statistics
import subprocess
import tempfile
import threading
import time
import tty
from pathlib import Path

WARMUPS, RUNS = 3, 31
root = Path(__file__).resolve().parents[2]
here = root / "benchmarks/log"
out = root / "target/bench/log"
out.mkdir(parents=True, exist_ok=True)

# Name: what the program does, how often, and where standard error goes. "Same bytes" is checked.
CASES = {
    "start": ("nothing", 1, "pipe"),
    "disabled debug": ("disabled", 60_000_000, "pipe"),
    "message, same bytes": ("matched", 60_000, "pipe"),
    "message, idiomatic": ("idiomatic", 60_000, "pipe"),
    "coloured message, same bytes": ("matched", 30_000, "terminal"),
    "list, same bytes": ("small", 1_000_000, "pipe"),
    "list, idiomatic": ("small-idiomatic", 300_000, "pipe"),
    "nested value, idiomatic": ("nested", 20_000, "pipe"),
    "caught error": ("caught", 1_000_000, "pipe"),
    "uncaught, 1 call deep": ("uncaught", 1, "pipe"),
    "uncaught, 10 calls deep": ("uncaught", 10, "pipe"),
    "uncaught, 100 calls deep": ("uncaught", 100, "pipe"),
}
BUILDS = {
    "Amy": [str(root / "target/release/amy"), "build", str(here / "log.amy"), "-o", str(out / "amy")],
    "Rust": ["rustc", "--edition=2024", "-C", "opt-level=3", "-C", "debuginfo=1", str(here / "log.rs"), "-o", str(out / "rust")],
    "Go": ["go", "build", "-o", str(out / "go"), str(here / "log.go")],
}
VERSIONS = {"Amy": ["git", "-C", str(root), "describe", "--always", "--dirty"], "Rust": ["rustc", "--version"], "Go": ["go", "version"], "Bun": ["bun", "--version"]}

subprocess.run(["cargo", "build", "--release", "--quiet", "--locked"], cwd=root, check=True)
programs = {}
for language, command in BUILDS.items():
    if shutil.which(command[0]):
        subprocess.run(command, check=True, cwd=root)
        programs[language] = [command[command.index("-o") + 1]]
if shutil.which("bun"):
    programs["Bun"] = ["bun", str(here / "log.js")]
# None of the caller's settings change what is measured. Rust only shows calls if it is asked to.
environment = {"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], "TERM": "xterm-256color", "RUST_BACKTRACE": "1"}


def run(language, what, count, where):
    """One start. Returns seconds, the most memory in bytes, status, and both outputs, which are read all the time."""
    styled = {"STYLED": "1"} if where == "terminal" else {}
    ours, theirs = pty.openpty() if where == "terminal" else os.pipe()
    if where == "terminal":
        tty.setraw(theirs)
    said = bytearray()

    def drain():
        while True:
            try:
                part = os.read(ours, 1 << 16)
            except OSError:
                return
            if not part:
                return
            said.extend(part)

    with tempfile.TemporaryFile() as printed:
        reader = threading.Thread(target=drain)
        reader.start()
        before = time.perf_counter()
        child = subprocess.Popen([*programs[language], what, str(count)], stdin=subprocess.DEVNULL, stdout=printed, stderr=theirs, env=environment | styled)
        os.close(theirs)
        _, status, usage = os.wait4(child.pid, 0)
        seconds = time.perf_counter() - before
        child.returncode = os.waitstatus_to_exitcode(status)
        reader.join()
        os.close(ours)
        printed.seek(0)
        return seconds, usage.ru_maxrss * (1 if platform.system() == "Darwin" else 1024), child.returncode, printed.read(), bytes(said)


def writes(language, what, where):
    """How many times a program writes ten messages: each write to such a socket is one packet."""
    ours, theirs = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
    child = subprocess.Popen([*programs[language], what, "10"], stdout=subprocess.DEVNULL, stderr=theirs, env=environment | ({"STYLED": "1"} if where == "terminal" else {}))
    theirs.close()
    child.wait()
    ours.setblocking(False)
    packets = 0
    while True:
        try:
            packets += len(ours.recv(1 << 16)) > 0
        except (BlockingIOError, ConnectionResetError):
            return packets


def check(name, language, result):
    """Whether a program did what it should, before anything about it counts."""
    what, count, where = CASES[name]
    _, _, status, printed, said = result
    lines = said.splitlines()
    if what == "uncaught":
        assert status != 0 and said and not printed, (name, language, status, said)
    elif what == "matched":
        start = "\x1b[36minfo\x1b[0m  " if where == "terminal" else "info  "
        assert said == "".join(f"{start}Loaded {i} scores\n" for i in range(count)).encode(), (name, language, said[:200])
    elif what == "idiomatic":
        assert len(lines) == count and b"9" in lines[9], (name, language, said[:200])
    else:
        assert status == 0 and not said, (name, language, status, said[:200])
        expected = {"nothing": 8, "disabled": count // 3 * 42 + sum([8, 13, 21][: count % 3]), "small": 11 * count, "caught": 12 * count}
        if what in expected:
            assert int(printed) == expected[what], (name, language, printed)


random.seed(1)
measured = {name: {language: [] for language in programs} for name in CASES}
details = {name: {} for name in CASES}
for name, case in CASES.items():
    order = list(programs)
    for i in range(WARMUPS + RUNS):
        random.shuffle(order)
        for language in order:
            result = run(language, *case)
            check(name, language, result)
            if i >= WARMUPS:
                measured[name][language].append(result[:2])
                details[name][language] = {"status": result[2], "bytes": len(result[4])}

def clearly(faster, slower):
    """Whether one is faster in 95 % of what other samples of the same runs would have shown, and by more than 3 %."""
    ratios = sorted(statistics.median(random.choices(faster, k=len(faster))) / statistics.median(random.choices(slower, k=len(slower))) for _ in range(2000))
    return ratios[int(len(ratios) * 0.975)] < 0.97


def milliseconds(runs):
    return [seconds * 1000 for seconds, _ in runs]


launch = {language: statistics.median(milliseconds(runs)) for language, runs in measured["start"].items()}


def compared(name, language):
    """The times that decide who is fastest: without the start, if there is anything else."""
    what, count, _ = CASES[name]
    start = launch[language] if count > 1 and what != "uncaught" else 0
    return [time - start for time in milliseconds(measured[name][language])]


print(f"| | {' | '.join(programs)} | Fastest |\n| --- |{' ---: |' * len(programs)} --- |")
winners = {}
for name, (what, count, where) in CASES.items():
    cells = []
    for language in programs:
        times = compared(name, language)
        median, p95 = statistics.median(times), sorted(times)[int(len(times) * 0.95)]
        if count > 1 and what != "uncaught":
            # As long as this is short, it could as well be a slower start.
            least = launch[language] * 0.2
            cells.append(f"{median / count * 1e6:,.1f} ns (p95 {p95 / count * 1e6:,.1f})" if median > least else f"< {least / count * 1e6:,.1f} ns")
        else:
            cells.append(f"{median:.1f} ms (p95 {p95:.1f})")
    ranking = sorted(programs, key=lambda language: statistics.median(compared(name, language)))
    first, *others = ranking
    winners[name] = first if all(clearly(compared(name, first), compared(name, other)) for other in others) else "inconclusive"
    print(f"| {name} | {' | '.join(cells)} | {winners[name]} |")

print(f"\n| | {' | '.join(programs)} |\n| --- |{' ---: |' * len(programs)}")
written = {}
for name in ["message, same bytes", "message, idiomatic", "coloured message, same bytes"]:
    what, count, where = CASES[name]
    written[name] = {language: writes(language, what, where) for language in programs}
    rates = [count / statistics.median(compared(name, language)) * 1000 for language in programs]
    print(f"| {name}: messages/s | {' | '.join(f'{rate:,.0f}' for rate in rates)} |")
    print(f"| bytes each, writes for ten | {' | '.join(f'{details[name][language]["bytes"] / count:.1f}, {written[name][language]}' for language in programs)} |")
for name in ["start", "message, same bytes", "nested value, idiomatic", "uncaught, 100 calls deep"]:
    peaks = [statistics.median(memory for _, memory in measured[name][language]) / 1024 for language in programs]
    print(f"| {name}: most memory | {' | '.join(f'{peak:,.0f} KiB' for peak in peaks)} |")
sizes = {language: os.path.getsize(command[0]) for language, command in programs.items() if language != "Bun"}
print(f"| program | {' | '.join(f'{sizes[language] / 1024:,.0f} KiB' if language in sizes else '–' for language in programs)} |")

versions = {language: subprocess.run(VERSIONS[language], capture_output=True, text=True).stdout.strip() for language in programs}
report = {
    "machine": platform.platform(), "load": os.getloadavg(), "versions": versions, "builds": {language: BUILDS[language][:-3] for language in BUILDS if language in programs},
    "warmups": WARMUPS, "runs": RUNS, "cases": CASES, "winners": winners, "writes": written, "sizes": sizes, "details": details,
    "failures": {language: run(language, "uncaught", 3, "pipe")[4].decode() for language in programs},
    "values": {language: run(language, "nested", 1, "pipe")[3].decode() for language in programs},
    "milliseconds and bytes of memory": {name: {language: [[s * 1000, m] for s, m in runs] for language, runs in languages.items()} for name, languages in measured.items()},
}
text = json.dumps(report, indent=1, ensure_ascii=False).replace(str(root), ".").replace(str(Path.home()), "~")
(root / "benchmarks/results/log.json").write_text(text + "\n")
