"""Compares what a game needs in Amy, Rust, Go and Bun: `benchmarks/game/run.py [part...]`.

The parts are math, fill, tables, clock, audio, calls, ends, terminal, escapes, replay, lexer, programs, compiler and
features.
Needs clang, rustc, go, bun and hyperfine 2. All programs are built first, and one that does not build stops everything.
They take turns, and have to agree before a time counts. All times go to a new file in benchmarks/results/game.

`AMY` names another compiler. `BEFORE` names an older one, which `programs` and `compiler` compare with, and
`BEFORE_SOURCE` the folder it was made from, for `lexer`. `ROUNDS` sets how often everything runs, each time in another
order."""
import json
import math
import os
import platform
import pty
import re
import shutil
import statistics
import subprocess
import sys
import threading
import time
import tty
from pathlib import Path

root = Path(__file__).resolve().parents[2]
here, out = root / "benchmarks/game", root / "target/bench/game"
ROUNDS = int(os.environ.get("ROUNDS", "3"))
SEED = "20260927"
amy = os.environ.get("AMY", str(root / "target/release/amy"))
before, source_before = os.environ.get("BEFORE"), os.environ.get("BEFORE_SOURCE")
MAC = platform.system() == "Darwin"
LANGUAGES = ["Amy", "Rust", "Go", "Bun"]
PARTS = ["math", "fill", "tables", "clock", "audio", "calls", "ends", "terminal", "escapes", "replay", "lexer", "programs", "compiler", "features"]
parts = sys.argv[1:] or PARTS
results = {}


def do(*command, **options):
    return subprocess.run([str(c) for c in command], check=True, **options)


def said(*command, **options):
    return do(*command, capture_output=True, text=True, **options).stdout


def build(name):
    """The command for each language."""
    environment = {**os.environ, "LIBRARY_PATH": str(out), "CGO_LDFLAGS": f"-L{out}", "CGO_LDFLAGS_ALLOW": ".*"}
    do(amy, "build", here / f"{name}.amy", "-o", out / f"{name}-amy", env=environment)
    unwind = "unwind" if name == "ends" else "abort"
    do("rustc", "-C", "opt-level=3", "-C", f"panic={unwind}", "-L", out, "-o", out / f"{name}-rust", here / f"{name}.rs")
    source = here / "calls-go/main.go" if name == "calls" else here / f"{name}.go"
    do("go", "build", "-o", out / f"{name}-go", source, env=environment)
    return {"Amy": [str(out / f"{name}-amy")], "Rust": [str(out / f"{name}-rust")], "Go": [str(out / f"{name}-go")], "Bun": ["bun", str(here / f"{name}.js")]}


def turns():
    for i in range(ROUNDS):
        yield LANGUAGES[i % 4:] + LANGUAGES[:i % 4]


def close(a, b):
    return a == b or abs(a - b) <= 1e-9 * max(abs(a), abs(b))


def collect(text, language, rows):
    """Each line is a name, a number that all have to agree on, and times."""
    for line in text.splitlines():
        name, check, *times = line.split()
        row = rows.setdefault(name, {"check": float(check), "times": {}})
        assert close(row["check"], float(check)), f"{name}: {language} got {check}, not {row['check']}"
        row["times"].setdefault(language, []).extend(map(float, times))


def percentile(times, p):
    times = sorted(times)
    return times[min(len(times) - 1, math.ceil(p * len(times)) - 1)]


def show(rows, title, spread=False, better=None):
    """Medians. `spread` adds what 95% and 99% stay under, or else the distance from the 25th to the 75th percentile."""
    print(f"\n### {title}\n\n| | " + " | ".join(LANGUAGES) + " | Amy / Rust |\n| --- |" + " ---: |" * 5)
    for name, row in rows.items():
        cells = []
        for language in LANGUAGES:
            times = row["times"].get(language)
            if not times:
                cells.append("not possible")
                continue
            middle = statistics.median(times)
            if better:
                cells.append(better(name, middle))
            elif spread:
                cells.append(f"{middle:,.0f} / {percentile(times, 0.95):,.0f} / {percentile(times, 0.99):,.0f}")
            else:
                cells.append(f"{middle:.3g} ± {(percentile(times, 0.75) - percentile(times, 0.25)) / 2:.2g}")
        ours, theirs = (statistics.median(row["times"].get(l, [0])) for l in LANGUAGES[:2])
        ratio = f"{ours / theirs:.2f}" if ours and theirs else ""
        print(f"| {name} | " + " | ".join(cells) + f" | {ratio} |")
    results.setdefault("tables", {})[title] = rows


def kernels(part, title, **how):
    rows = {}
    for order in turns():
        for language in order:
            collect(said(*programs["kernels"][language], part, SEED), language, rows)
    show(rows, title, **how)


def errors():
    """The worst error of each function, for cases from crates/amy_cli/tests/math/reference.py, which computes with 420 digits."""
    cases = out / "math.txt"
    cases.write_text(said(sys.executable, root / "crates/amy_cli/tests/math/reference.py", "plain"))
    rows = {}
    for language in LANGUAGES:
        collect(said(*programs["kernels"][language], "errors", SEED, cases), language, rows)
    show(rows, "Largest relative error, in units of 2^-52", better=lambda name, x: f"{x:.2f}")


class Run:
    """A process whose peak memory and end are measured."""

    def __init__(self, command, **options):
        self.process = subprocess.Popen(command, **options)

    def wait(self):
        _, status, usage = os.wait4(self.process.pid, 0)
        self.process.returncode = os.waitstatus_to_exitcode(status)
        return usage.ru_maxrss * (1 if MAC else 1024)


def counted(command, options):
    """Allocations, bytes asked for, and writes. None where they cannot be counted."""
    if not MAC or command[0] == "bun":
        return None
    file = out / "count.txt"
    file.unlink(missing_ok=True)
    do(*command, env={**os.environ, "DYLD_INSERT_LIBRARIES": str(out / "count.dylib"), "COUNT": str(file)}, capture_output="stdout" not in options, **options)
    return [int(n) for n in file.read_text().split()] if file.exists() else None


def memory(commands, title):
    print(f"\n### {title}\n\n| | " + " | ".join(LANGUAGES) + " |\n| --- |" + " ---: |" * 4)
    rows = {}
    for name, command in commands.items():
        rows[name] = {}
        for language in LANGUAGES:
            peaks = []
            for _ in range(5):
                run = Run(command[language], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                peaks.append(run.wait())
            rows[name][language] = peaks
        print(f"| {name}, peak memory | " + " | ".join(f"{statistics.median(rows[name][l]) / 2**20:.1f} MiB" for l in LANGUAGES) + " |")
    results.setdefault("memory", {})[title] = rows


def hyperfine(name, commands, runs=15):
    """Whole processes, from start to end. They take turns by rounds. Returns milliseconds, and millions of cycles, which
    other programs disturb less."""
    times, cycles = {l: [] for l in commands}, {l: [] for l in commands}
    for i in range(ROUNDS):
        order = list(commands)[i % len(commands):] + list(commands)[:i % len(commands)]
        file = out / "hyperfine.json"
        do("hyperfine", "--shell=none", "--warmup", "3", "--runs", runs, "--export-json", file, *(" ".join(map(str, commands[l])) for l in order), capture_output=True)
        for l, result in zip(order, json.loads(file.read_text())["results"], strict=True):
            times[l] += [m["time_wall_clock"]["value"] * 1000 for m in result["measurements"]]
            cycles[l] += [m["cpu_cycles"]["value"] / 1e6 for m in result["measurements"] if "cpu_cycles" in m]
    results.setdefault("hyperfine", {})[name] = {"ms": times, "million cycles": cycles}
    return times, cycles


def spread(times, digits=2):
    return f"{statistics.median(times):.{digits}f} ± {statistics.pstdev(times):.{digits}f}"


VERSUS = "\n\n| | before, ms | now, ms | now / before | before, million cycles | now, million cycles | now / before |\n| --- |" + " ---: |" * 6


def versus(name, commands):
    cells = []
    for unit in hyperfine(name, commands):
        old, new = unit.values()
        cells += [spread(old), spread(new), f"{statistics.median(new) / statistics.median(old):.3f}"] if old else ["", "", ""]
    print(f"| {name} | " + " | ".join(cells) + " |", flush=True)


def terminal(command, *arguments, **more):
    """Runs a program on a terminal of its own. Returns what it wrote there, and what it said."""
    window, program = pty.openpty()
    # Only Amy does this itself. The others would need a package.
    tty.setraw(program)
    process = subprocess.Popen([*command, *arguments], stdin=program, stdout=program, stderr=subprocess.PIPE, env={**os.environ, "TERM": "xterm-256color", **more})
    seen = []

    def read():
        while True:
            try:
                piece = os.read(window, 1 << 16)
            except OSError:
                return
            if not piece or piece == b"\0stop":
                return
            seen.append(piece)

    reader = threading.Thread(target=read)
    reader.start()
    text = process.stderr.read().decode()
    assert process.wait() == 0, text
    os.write(program, b"\0stop")
    os.close(program)
    reader.join(2)
    os.close(window)
    return b"".join(seen).removesuffix(b"\0stop"), text


def terminals():
    # What Amy adds when it opens and closes the terminal.
    extra = re.compile(rb"^\x1b\[\?1049h\x1b\[\?25l\x1b\[2J\x1b\[H|\x1b\[0m\x1b\[\?25h\x1b\[\?1049l$")
    shown = {l: extra.sub(b"", terminal(programs["terminal"][l], "frames", "20")[0]) for l in LANGUAGES}
    assert len(set(shown.values())) == 1, "they draw different frames"
    rows = {}
    for order in turns():
        for language in order:
            collect(terminal(programs["terminal"][language], "frames", "2000")[1], language, rows)
    keys = rows.setdefault("terminal.key", {"check": 0, "times": {}})
    for order in turns():
        for language in order:
            keys["times"].setdefault(language, []).extend(latency(programs["terminal"][language]))
    show(rows, "A frame of 160 × 50 cells and an answer to a key, in ns: half / 95% / 99% are under", spread=True)
    print(f"\nA frame has {rows['terminal.write']['check'] / 2000:,.0f} bytes.")
    for l in LANGUAGES[:2] if MAC else []:
        few, many = ([], [])
        for frames, counts in [("500", few), ("1500", many)]:
            terminal(programs["terminal"][l], "frames", frames, DYLD_INSERT_LIBRARIES=str(out / "count.dylib"), COUNT=str(out / "count.txt"))
            counts += [int(n) for n in (out / "count.txt").read_text().split()]
        results.setdefault("frame counts", {})[l] = [few, many]
        print(f"\n{l}: {(many[2] - few[2]) / 1000:.2f} writes and {(many[0] - few[0]) / 1000:.2f} allocations a frame")


def latency(command):
    window, program = pty.openpty()
    tty.setraw(program)
    process = subprocess.Popen([*command, "keys", "0"], stdin=program, stdout=program, env={**os.environ, "TERM": "xterm-256color"})
    times = []
    try:
        seen = b""
        os.write(window, b"~")
        while not seen.endswith(b"~"):
            seen += os.read(window, 4096)
        for i in range(500):
            key = bytes([97 + i % 26])
            start = time.perf_counter_ns()
            os.write(window, key)
            assert os.read(window, 16) == key
            times.append(time.perf_counter_ns() - start)
            time.sleep(0.0005)
        os.write(window, b"\x03")
        process.wait(5)
    finally:
        process.kill()
        os.close(window)
        os.close(program)
    return times


def ends():
    rows = {}
    for order in turns():
        for language in order:
            collect(said(*programs["ends"][language], "scopes"), language, rows)
    show(rows, "Something to be done when a block ends, in ns per block")
    rows = {"ends.panic": {"check": 0, "times": {}}}
    for i in range(ROUNDS * 20):
        for language in LANGUAGES[i % 4:] + LANGUAGES[:i % 4]:
            run = subprocess.Popen([*programs["ends"][language], "panic"], stderr=subprocess.PIPE, bufsize=0)
            assert run.stderr.readline() == b"now\n"
            start = time.perf_counter_ns()
            rest = run.stderr.read()
            run.wait()
            rows["ends.panic"]["times"].setdefault(language, []).append((time.perf_counter_ns() - start) / 1000)
            assert b"cleaned up" in rest and b"on purpose" in rest, rest
    show(rows, "From a panic to the end of the process, in µs: half / 95% / 99% are under", spread=True)


def calls():
    rows = {}
    for order in turns():
        for language in order:
            arguments = [out / helper] if language == "Bun" else []
            collect(said(*programs["calls"][language], *arguments), language, rows)
    show(rows, "Between the language and C, in ns per call")


def replay():
    for steps in ["600", "3000"]:
        texts = {l: said(*programs["replay"][l], *(["replay"] if l == "Amy" else []), steps) for l in LANGUAGES}
        assert len(set(texts.values())) == 1, texts
    print("\n" + texts["Amy"])
    commands = {l: [*programs["replay"][l], *(["replay"] if l == "Amy" else []), "3000"] for l in LANGUAGES}
    times, cycles = hyperfine("replay", commands)
    print("| Replay | " + " | ".join(LANGUAGES) + " |\n| --- |" + " ---: |" * 4)
    print("| whole process, ms | " + " | ".join(spread(times[l], 1) for l in LANGUAGES) + " |")
    if cycles["Amy"]:
        print("| whole process, million cycles | " + " | ".join(spread(cycles[l], 0) for l in LANGUAGES) + " |")
    print("| frames per second | " + " | ".join(f"{3000 / statistics.median(times[l]) * 1000:,.0f}" for l in LANGUAGES) + " |")
    for l in LANGUAGES:
        text = subprocess.run(commands[l], capture_output=True, text=True, check=True).stderr.strip()
        results.setdefault("frames", {})[l] = text
        print(f"\n{l}: {text}")
    longer = {l: [*commands[l][:-1], "60000"] for l in LANGUAGES}
    sizes = {l: Path(shutil.which("bun") if l == "Bun" else commands[l][0]).stat().st_size for l in LANGUAGES}
    results["replay sizes"] = sizes
    print("\nSizes in bytes, for Bun that of Bun itself: " + ", ".join(f"{l} {size:,}" for l, size in sizes.items()))
    memory({"600 steps": {l: [*commands[l][:-1], "600"] for l in LANGUAGES}, "3,000 steps": commands, "60,000 steps": longer}, "Replay")
    for l in LANGUAGES:
        few, many = (counted([*commands[l][:-1], n], {}) for n in ["600", "3000"])
        text = "cannot be counted this way" if few is None or many is None else f"{(many[0] - few[0]) / 2400:.2f} allocations a step after the first 600, {few[0]:,} before"
        results.setdefault("allocations", {})[l] = [few, many]
        print(f"\n{l}: {text}")


def escapes():
    texts = {l: do(*command, capture_output=True).stdout for l, command in programs["escapes"].items()}
    assert len(set(texts.values())) == 1, texts
    want = "\0\x1b\x7f\x80\xe9\xff|\x1b[38;5;196mred\x1b[0m|\U0001f600\u20ac\xe9\u20ac\n".encode()
    assert texts["Amy"] == want
    print(f"\nEscapes: all four print the same {len(want)} bytes.")


def lexer():
    """How fast both versions read source text, without the rest of the compiler."""
    rows = {}
    for which, folder in [("before", Path(source_before)), ("now", root)]:
        package = out / f"lexer-{which}-package"
        package.mkdir(exist_ok=True)
        crates = "".join(f'{name} = {{ path = "{folder.resolve() / "crates" / name}" }}\n' for name in ["amy_common", "amy_parser"])
        (package / "Cargo.toml").write_text(f'[package]\nname = "lexer"\nedition = "2024"\n[[bin]]\nname = "lexer"\npath = "{here / "lexer.rs"}"\n[dependencies]\n{crates}[workspace]\n')
        do("cargo", "build", "--release", "--manifest-path", package / "Cargo.toml", "--target-dir", package / "target", capture_output=True)
        shutil.copy(package / "target/release/lexer", out / f"lexer-{which}")
    for i in range(ROUNDS):
        for which in ["before", "now"][::1 if i % 2 else -1]:
            collect(said(out / f"lexer-{which}", "new" if which == "now" else ""), which, rows)
    print("\n### Reading source text, in GB/s\n\n| | before | now | now / before |\n| --- | ---: | ---: | ---: |")
    for name, row in rows.items():
        old, new = (1 / statistics.median(row["times"][w]) if w in row["times"] else None for w in ("before", "now"))
        print(f"| {name} | " + (f"{old:.3f}" if old else "not possible") + f" | {new:.3f} | " + (f"{new / old:.3f}" if old else "") + " |")
    results["lexer"] = rows


def older():
    """Programs from before, made by both compilers."""
    print("\n### The same programs by the compiler from before and by this one" + VERSUS)
    for name in ["matrix", "sieve", "strings"]:
        source = root / f"benchmarks/{name}/{name}.amy"
        for which, compiler in [("before", before), ("now", amy)]:
            do(compiler, "build", source, "-o", out / f"{name}-{which}")
        assert said(out / f"{name}-before") == said(out / f"{name}-now")
        versus(name, {"before": [out / f"{name}-before"], "now": [out / f"{name}-now"]})


FEATURES = {
    "one line": "",
    "all modules imported, none used": """import { Audio } from "audio"
import { atEnd } from "cleanup"
import { now } from "clock"
import { sin } from "math"
import { Terminal } from "terminal"
""",
    "`sin`": 'import { sin } from "math"\nprint(sin(1.0))\n',
    "`now`": 'import { now } from "clock"\nprint(now() > 0)\n',
    "`atEnd`": 'import { atEnd } from "cleanup"\nlet end = atEnd(1, (n) => {})\n',
    "`Terminal`": 'import { Terminal } from "terminal"\nimport { args } from "process"\nif (args().length > 9) { let screen = try Terminal.open() }\n',
    "`Audio`, offline": 'import { Audio } from "audio"\nlet audio = Audio.offline()\n',
    "`Audio`": 'import { Audio } from "audio"\nimport { args } from "process"\nif (args().length > 9) { let audio = try Audio.open() }\n',
}


def features():
    """What each feature adds to a program that prints one line, and does as little as possible with it."""
    print("\n### What a feature adds\n\n| | bytes | start to end, ms | million cycles | `amy build`, ms |\n| --- | ---: | ---: | ---: | ---: |")
    runs, builds = {}, {}
    for i, (name, text) in enumerate(FEATURES.items()):
        source, program = out / f"feature-{i}.amy", out / f"feature-{i}"
        source.write_text(text + 'print("Hello")\n')
        do(amy, "build", source, "-o", program)
        runs[name], builds[name] = [program], [amy, "build", source, "-o", out / "scratch"]
    sizes = {name: program.stat().st_size for name, [program] in runs.items()}
    results["features"] = sizes
    (times, cycles), (built, _) = hyperfine("features", runs), hyperfine("building features", builds, runs=5)
    for name in FEATURES:
        print(f"| {name} | {sizes[name]:,} | {spread(times[name])} | {spread(cycles[name]) if cycles[name] else ''} | {spread(built[name], 0)} |")


def compiler():
    hello, large = out / "hello.amy", out / "large.amy"
    hello.write_text('print("Hello")\n')
    plain = "".join(f'function f{i}(x: i64): string {{ return x > {i} ? "plain text number {i}" : "é€😀 and more of it" }}\n' for i in range(4000))
    large.write_text(plain + "".join(f"print(f{i}({i}))\n" for i in range(4000)))
    print("\n### The compiler from before and this one" + VERSUS)
    for which, one in [("before", before), ("now", amy)]:
        do(one, "build", hello, "-o", out / f"hello-{which}")
        do(one, "run", hello, capture_output=True)
    sizes = [(out / f"hello-{which}").stat().st_size for which in ("before", "now")] + [Path(one).stat().st_size for one in (before, amy)]
    results["sizes"] = sizes
    versus("a program that prints one line", {w: [out / f"hello-{w}"] for w in ("before", "now")})
    versus("`amy run` of it, again", {"before": [before, "run", hello], "now": [amy, "run", hello]})
    versus("`amy build` of it", {"before": [before, "build", hello, "-o", out / "scratch"], "now": [amy, "build", hello, "-o", out / "scratch"]})
    versus("`amy ir` of it", {"before": [before, "ir", hello], "now": [amy, "ir", hello]})
    versus("`amy ir` of 8,000 lines", {"before": [before, "ir", large], "now": [amy, "ir", large]})
    print(f"\nHello: {sizes[0]:,} bytes before, {sizes[1]:,} now. The compiler: {sizes[2]:,} before, {sizes[3]:,} now.")


for tool in ["clang", "rustc", "go", "bun", "hyperfine"]:
    assert shutil.which(tool), f"{tool} is missing"
shutil.rmtree(out, ignore_errors=True)
out.mkdir(parents=True)
helper = "libgamebench.dylib" if MAC else "libgamebench.so"
# With its full path as its name, so that programs find it here.
do("clang", "-O2", "-shared", "-fPIC", *(["-install_name", out / helper] if MAC else []), here / "helper.c", "-o", out / helper)
if MAC:
    do("clang", "-O2", "-shared", here / "count.c", "-o", out / "count.dylib")
needed = {"kernels": {"math", "fill", "tables", "clock", "audio"}, "calls": {"calls"}, "ends": {"ends"}, "terminal": {"terminal"}, "escapes": {"escapes"}}
programs = {name: build(name) for name, users in needed.items() if users & set(parts)}
if "replay" in parts:
    do(amy, "build", root / "examples/dungeon.amy", "-o", out / "replay-amy")
    do("rustc", "-C", "opt-level=3", "-C", "panic=abort", "-o", out / "replay-rust", here / "replay.rs")
    do("go", "build", "-o", out / "replay-go", here / "replay.go")
    programs["replay"] = {"Amy": [str(out / "replay-amy")], "Rust": [str(out / "replay-rust")], "Go": [str(out / "replay-go")], "Bun": ["bun", str(here / "replay.js")]}

processor = said("sysctl", "-n", "machdep.cpu.brand_string").strip() if MAC else platform.processor()
results["machine"] = {
    "date": time.strftime("%Y-%m-%d %H:%M"), "system": platform.platform(), "processor": processor, "load": os.getloadavg(),
    "power": said("pmset", "-g", "batt").splitlines()[0] if MAC else "", "revision": said("git", "-C", root, "rev-parse", "HEAD").strip(),
    "changed files": len(said("git", "-C", root, "status", "--short").splitlines()), "seed": SEED, "rounds": ROUNDS, "command": " ".join(sys.argv),
    "tools": [said("clang", "--version").splitlines()[0], said("rustc", "--version").strip(), said("go", "version").strip(), "bun " + said("bun", "--version").strip()],
}
print(json.dumps(results["machine"], indent=1))
if "math" in parts:
    kernels("math", "Math, in ns per item")
    errors()
if "fill" in parts:
    kernels("fill", "Filling an array, in GiB/s", better=lambda name, ns: f"{1e9 / ns / 2**30:.1f}")
if "tables" in parts:
    kernels("tables", "Constant tables and defaults, in ns per item")
if "clock" in parts:
    kernels("clock", "Reading the clock, and waking up too late, in ns: half / 95% / 99% are under", spread=True)
if "audio" in parts:
    kernels("audio", "Mixing a block, voices.frames, in ns: half / 95% / 99% are under", spread=True)
if "calls" in parts:
    calls()
if "ends" in parts:
    ends()
if "terminal" in parts:
    terminals()
if "escapes" in parts:
    escapes()
if "replay" in parts:
    replay()
if source_before and "lexer" in parts:
    lexer()
if before and "programs" in parts:
    older()
if before and "compiler" in parts:
    compiler()
if "features" in parts:
    features()
results["machine"]["load at the end"] = os.getloadavg()
folder = root / "benchmarks/results/game"
folder.mkdir(parents=True, exist_ok=True)
file = folder / f"{time.strftime('%Y-%m-%d-%H%M%S')}.json"
file.write_text(json.dumps(results) + "\n")
print(f"\nAll times: {file.relative_to(root)}")
