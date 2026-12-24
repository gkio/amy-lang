"""Compares parsers for JavaScript and TypeScript: `python3 benchmarks/jsparse/run.py [part...]`. Needs macOS, Rust and Zig.

Parts are `build`, `time`, `memory` and `report`. Without any, all run; without `build`, that takes about a minute. The raw
samples are in benchmarks/results/jsparse.json. `run.py project <name> <folder>` parses every file of a project instead, and
stores only totals under that name. `run.py wrong` counts how many wrong programs of Test262 each parser refuses."""
import ctypes
import hashlib
import json
import os
import statistics
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

here = Path(__file__).resolve().parent
root = here.parents[1]
out = root / "target/bench/jsparse"
stored = root / "benchmarks/results/jsparse.json"

FILES = "https://raw.githubusercontent.com/yuku-toolchain/parser-benchmark-files/e25ab06730f743838b2c693d2126ea0162a661c6"
OXC = "https://raw.githubusercontent.com/oxc-project/bench-javascript-parser-written-in-rust/dd5ed52adfb4e5212b352caf8b7cd7015e416f9b/files"
DOWNLOADS = {
    f"{FILES}/typescript.js": "804f9c1b6c64568c39dd48eee88b77ba92d0b5d0f44f425bc96bcfe052824644",
    f"{FILES}/checker.ts": "ae146e68e6a201befeb45683310d13fc5eaa8875146daf046203a49648286ab1",
    f"{FILES}/lib.dom.d.ts": "d6b1eba8496bdd0eed6fc8a685768fe01b2da4a0388b5fe7df558290bffcf32f",
    f"{OXC}/cal.com.tsx": "9e5766aecbce9b71b6e0f1536386c40638e0c754c7e99ad157eb3f96a7e976b7",
    f"{FILES}/react.js": "ec670cc82d2aac81844bae49353d11bef1a8a21e727290a3bcc24a2928839496",
}
YUKU = ("https://github.com/yuku-toolchain/yuku", "22cd8216e957f779e2f7b66506c6696ef4679e86")
NAMES = [url.rsplit("/", 1)[1] for url in DOWNLOADS]
PROGRAMS = {"Amy": "amy amy", "Amy with `check`": "amy checked", "SWC Next": "rust swc-next", "Yuku": "yuku yuku", "Oxc": "rust oxc", "SWC": "rust swc"}
PAIRS = 7


def sh(*command, **options):
    return subprocess.run(list(map(str, command)), check=True, text=True, stdout=subprocess.PIPE, **options).stdout


def build():
    (out / "files").mkdir(parents=True, exist_ok=True)
    sh("cargo", "build", "--release", "--quiet", cwd=root)
    sh(root / "target/release/amy", "build", here / "bench.amy", "-o", out / "amy")
    for url, expected in DOWNLOADS.items():
        path = out / "files" / url.rsplit("/", 1)[1]
        if not path.exists():
            with urllib.request.urlopen(url) as answer:
                path.write_bytes(answer.read())
        found = hashlib.sha256(path.read_bytes()).hexdigest()
        assert found == expected, f"{path} is not the file that was measured before: {found}"
    yuku = out / "src/yuku"
    if not yuku.exists():
        sh("git", "init", "--quiet", yuku)
        sh("git", "remote", "add", "origin", YUKU[0], cwd=yuku)
    sh("git", "fetch", "--quiet", "--depth", "1", "origin", YUKU[1], cwd=yuku)
    sh("git", "checkout", "--quiet", YUKU[1], cwd=yuku)
    (out / "codegen_options.zig").write_text("pub const source_maps = true;\n")
    (out / "dialect.zig").write_text("")
    source = yuku / "src"
    sh("zig", "build-exe", "-OReleaseFast", "-mcpu", "native", f"-femit-bin={out / 'yuku'}",
       "--dep", "parser", f"-Mroot={here / 'bench.zig'}",
       "--dep", "util", "--dep", "spec", "--dep", "codegen_options", "--dep", "dialect", f"-Mparser={source / 'parser/root.zig'}",
       f"-Mutil={source / 'util/root.zig'}", "--dep", "util", "--dep", "parser", f"-Mspec={source / 'spec/root.zig'}",
       f"-Mcodegen_options={out / 'codegen_options.zig'}", f"-Mdialect={out / 'dialect.zig'}")
    sh("cargo", "build", "--release", "--quiet", "--locked", "--manifest-path", here / "rust/Cargo.toml", "--target-dir", out / "rust-target",
       env={**os.environ, "RUSTFLAGS": "-C target-cpu=native"})
    (out / "rust").write_bytes((out / "rust-target/release/jsparse-bench").read_bytes())
    (out / "rust").chmod(0o755)


system = ctypes.CDLL(None)


def run(program, memory, rounds, file):
    """The nanoseconds of each round, for parsing and for freeing, and the most memory in bytes."""
    name, *words = program.split()
    process = subprocess.Popen([name if "/" in name else out / name, *words, memory, str(rounds), out / "files" / file], stdout=subprocess.PIPE)
    said = process.stdout.read()
    os.waitid(os.P_PID, process.pid, os.WEXITED | os.WNOWAIT)
    usage = (ctypes.c_uint64 * 100)()
    assert system.proc_pid_rusage(process.pid, 6, usage) == 0
    assert process.wait() == 0, (program, file)
    return [list(map(int, line.split())) for line in said.splitlines()], usage[2:][28]


def times(files, programs):
    """For every file and program, with new memory for each round and with memory kept: the median of each process, and the
    first round of each. The programs take turns, and the length of the environment does not matter as none is read."""
    middle = lambda rounds, of: statistics.median(one[of] for one in rounds)
    table = {}
    for file in files:
        cells = {(name, memory): {"parse": [], "free": [], "first": []} for name in programs for memory in ("new", "kept")}
        # Long enough for the clock, and more rounds for small files.
        rounds = {name: max(6, min(400, int(120e6 / middle(run(program, "kept", 4, file)[0], 0)))) for name, program in programs.items()}
        for turn in range(PAIRS):
            for name, memory in list(cells)[:: 1 if turn % 2 else -1]:
                all, _ = run(programs[name], memory, rounds[name], file)
                cell = cells[name, memory]
                cell["first"].append(all[0][0])
                cell["parse"].append(middle(all[2:], 0))
                cell["free"].append(middle(all[2:], 1))
        table[file] = {name: {memory: cells[name, memory] for memory in ("new", "kept")} for name in programs}
        print(file, *(f"{name} {statistics.median(table[file][name]['new']['parse']) / 1e6:.2f}/{statistics.median(table[file][name]['kept']['parse']) / 1e6:.2f}" for name in programs), flush=True)
    return table


def memory(files, programs):
    """What parsing once needs more than only reading the file."""
    return {file: {name: statistics.median(run(program, "new", 1, file)[1] - run(program, "new", 0, file)[1] for _ in range(5)) for name, program in programs.items()} for file in files}


def wrong():
    """How many of the wrong programs of Test262 each parser refuses. All get them as files, and may take them for scripts or modules."""
    import conform
    cases = conform.test262()[1]
    with tempfile.TemporaryDirectory() as folder:
        paths = [Path(folder) / f"{number}.js" for number in range(len(cases))]
        for path, case in zip(paths, cases):
            path.write_bytes(case.text)
        listed = Path(folder) / "all"
        listed.write_text("\n".join(map(str, paths)))
        return {"programs": len(cases), "refused": {name: run(program, "list", 1, listed)[0][0][1] for name, program in PROGRAMS.items()}}


def project(folder):
    """The time for every file of a folder once, with memory kept, how many are refused, and the most memory."""
    import conform
    paths, size = [], 0
    for case in conform.programs([folder]):
        try:
            case.text.decode()
        except UnicodeDecodeError:
            continue
        paths.append(case.name)
        size += len(case.text)
    found = {"files": len(paths), "bytes": size, "time": {name: [] for name in PROGRAMS}, "refused": {}, "memory": {}}
    with tempfile.NamedTemporaryFile("w", suffix=".list") as file:
        file.write("\n".join(paths))
        file.flush()
        for name, program in PROGRAMS.items():
            run(program, "list", 0, file.name)
        for turn in range(5):
            for name, program in list(PROGRAMS.items())[:: 1 if turn % 2 else -1]:
                [(nanoseconds, refused)], most = run(program, "list", 1, file.name)
                found["time"][name].append(nanoseconds)
                found["refused"][name] = refused
                found["memory"][name] = max(most, found["memory"].get(name, 0))
    return found


def rows(heads, lines):
    return [f"| {' | '.join(heads)} |", f"| --- |{' ---: |' * (len(heads) - 1)}", *(f"| {' | '.join(line)} |" for line in lines), ""]


def report(results):
    lines = []
    sizes = results["sizes"]
    heads = ["", *(f"`{file}`, {sizes[file] / 1e6:.2f} MB" for file in NAMES)]
    names = list(results["time"][NAMES[0]])

    def cell(file, name, memory, of):
        samples = results["time"][file][name][memory][of]
        low, value, high = statistics.quantiles(samples, n=4)
        # How exact the time for freeing nothing is, says nothing.
        spread = f" ±{(high - low) / 2 / value * 100:.0f} %" if value > 5000 else ""
        return (f"{value / 1e6:.2f} ms" if value > 1e6 else f"{value / 1e3:.1f} µs") + spread

    for title, kind, of in (("Parsing, with memory kept from the round before", "kept", "parse"), ("Parsing, with new memory for each round", "new", "parse"),
                            ("The first file of a new process", "new", "first"), ("Freeing the tree", "new", "free")):
        lines += [f"### {title}", "", *rows(heads, [[name, *(cell(file, name, kind, of) for file in NAMES)] for name in names])]
    if "memory" in results:
        table = results["memory"]
        lines += ["### The most memory, without the text", "", *rows(heads, [[name, *(f"{table[file][name] / 1048576:.1f} MiB" for file in NAMES)] for name in names])]
    for title, found in results.get("projects", {}).items():
        lines += [f"### Every file of {title}: {found['files']:,} files, {found['bytes'] / 1e6:.0f} MB", ""]
        lines += rows(["", "time", "MB/s", "refused", "most memory, with the text"], [
            [name, f"{statistics.median(samples) / 1e6:.0f} ms", f"{found['bytes'] / statistics.median(samples) * 1e3:.0f}", str(found["refused"][name]), f"{found['memory'][name] / 1048576:.1f} MiB"]
            for name, samples in found["time"].items()])
    if "wrong" in results:
        found = results["wrong"]
        lines += [f"### Refused, of {found['programs']:,} wrong programs of Test262", "", *rows(["", "refused"], [[name, f"{count:,}"] for name, count in found["refused"].items()])]
    return "\n".join(lines)


def main():
    parts = sys.argv[1:] or ["build", "time", "memory", "report"]
    results = json.loads(stored.read_text()) if stored.exists() else {}
    if parts[0] == "project":
        results.setdefault("projects", {})[parts[1]] = project(parts[2])
        parts = ["report"]
    if parts[0] == "wrong":
        results["wrong"] = wrong()
        parts = ["report"]
    if "build" in parts:
        build()
    results["sizes"] = {file: (out / "files" / file).stat().st_size for file in NAMES}
    if "time" in parts:
        results["time"] = times(NAMES, PROGRAMS)
    if "memory" in parts:
        results["memory"] = memory(NAMES, PROGRAMS)
    stored.write_text(json.dumps(results, separators=(",", ":")) + "\n")
    if "report" in parts:
        print(report(results))


if __name__ == "__main__":
    main()
