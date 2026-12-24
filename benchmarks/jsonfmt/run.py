"""Compares JSON formatters: `python3 benchmarks/jsonfmt/run.py [part...]`. Needs macOS, Rust, clang, Go, Zig, Node and jq.

Parts are `build`, `memory` (in one process), `threads`, `command` (a new process for each file), `several` (files in one process),
`held` (files that nobody looked at while the formatter was made) and `report`. Without any, all run. Other programs for `memory` can be
named in ALSO, as in `ALSO="old=/tmp/old-bench expand|width"`. The raw samples are in benchmarks/results/jsonfmt.json."""
import ctypes
import hashlib
import json
import os
import random
import re
import statistics
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

here = Path(__file__).resolve().parent
root = here.parents[1]
out = root / "target/bench/jsonfmt"
stored = root / "benchmarks/results/jsonfmt.json"

DATA = "https://raw.githubusercontent.com/simdjson/simdjson-data/4197c425e857f0ec38e89822fdd0bd9ea21f4daf/jsonexamples"
YYJSON = "https://raw.githubusercontent.com/ibireme/yyjson/a20d571a4f209db1be4d6028774cf29ab57d9e34/src"
DOWNLOADS = {
    f"{DATA}/twitter.json": "30721e496a8d73cfc50658923c34eb2c0fbe15ee6835005e43ee624d8dedf200",
    f"{DATA}/citm_catalog.json": "a73e7a883f6ea8de113dff59702975e60119b4b58d451d518a929f31c92e2059",
    f"{DATA}/canada.json": "f83b3b354030d5dd58740c68ac4fecef64cb730a0d12a90362a7f23077f50d78",
    f"{DATA}/semanticscholar-corpus.json": "fd3a31c604da2529c51f0124fa74e186781185d3f4aeb49c0af2f740ffb63db3",
    f"{DATA}/github_events.json": "c9eebb2cf2d46649059e9d48700919bacb3e8e0fb58452065a1a9de7778fd22e",
    f"{DATA}/apache_builds.json": "f8e3422ac7d3c3550674afcb37e979e4e9bbeccffdb66933423495d55b6f5c74",
    f"{DATA}/gsoc-2018.json": "72f1ef4898d88049da856c2ab8f4ec3e2c968ce209b2bbfd16cef842eb2e185f",
    f"{DATA}/marine_ik.json": "61590a397542ae274ccd8a47ba9f64e7c9216a223a5e7e702dea5b2375411d62",
    f"{DATA}/instruments.json": "f3069235d4e2695d36c0c7735a435a7abb279fc4d64bbcf4ed9f888b8da1fdb9",
    f"{DATA}/random.json": "61a3544f2bc987b7378c66a9025b1f23eb5456d4f0443595c06d6fc20f3b0a68",
    f"{DATA}/update-center.json": "e7b6a037bfdb5abdf122fa3445ddfacea78522a23df31c4799884c4ebf4c01fa",
    f"{DATA}/google_maps_api_response.json": "5d65343aa0ac05be6c1f4ed1d0147ed5bf3f1529fda54fca0e3e752fa418cbbd",
    f"{YYJSON}/yyjson.h": "78f6d28b7c2b22da6a26fe85437ab302dd2af00055c969306f476635ec35ec9f",
    f"{YYJSON}/yyjson.c": "d43f68de297348f7fc895712f1b46d63511d3687a8f3b32b732da8ec91034068",
}
ZIG = ("https://github.com/lalinsky/json.zig", "28702fdefabfc586325c4a7388bc77d656ebd240")
HELD = ["github_events", "apache_builds", "gsoc-2018", "marine_ik", "instruments", "random", "update-center", "google_maps_api_response"]
WORKLOADS = ["twitter", "twitter-compact", "twitter-irregular", "citm_catalog", "citm_catalog-compact", "citm_catalog-irregular",
             "canada", "canada-irregular", "semanticscholar-corpus", "tiny", "numbers", "escapes", "deep", "wide", "array", "random-lengths"]
PAIRS = 10

# For every layout: a program, how it is started, and what is different about it. Those without a remark check the text
# as strictly as Amy does and keep every token.
PROGRAMS = {
    "expanded": {
        "Amy": ("amy expand 80", ""),
        "Oxc": ("oxc expand", ""),
        "Oxc, memory kept": ("oxc expand-again", ""),
        "Biome": ("biome expand", ""),
        "jsonxf": ("rust jsonxf", "checks nothing"),
        "jsonxf after sonic-rs": ("rust jsonxf-checked", ""),
        "JJPWRGEM": ("rust jjpwrgem-expand", ""),
        "Go json.Indent": ("go indent-strict", ""),
        "tidwall/pretty": ("go pretty", "checks nothing"),
        "tidwall/pretty after json.Valid": ("go pretty-strict", ""),
        "Zig std scanner": ("zig scan", ""),
    },
    "width": {
        "Amy": ("amy width 80", ""),
        "Oxc": ("oxc width", ""),
        "Oxc, memory kept": ("oxc width-again", ""),
        "Amy, rules of Biome": ("amy biome 80", ""),
        "Biome": ("biome width", ""),
        "JJPWRGEM": ("rust jjpwrgem", "a layout of its own"),
    },
    "tree": {
        "Amy": ("amy expand 80", ""),
        "yyjson (C)": ("yyjson", ""),
        "sonic-rs (Rust)": ("rust sonic-rs", ""),
        "serde_json (Rust)": ("rust serde_json", ""),
        "Zig std Stringify": ("zig stringify", ""),
        "json.zig (Zig)": ("zig dense", "writes no spaces"),
    },
}
# Whose bytes those of a program are compared with, if not Amy's.
SAME_AS = {"Biome": "Amy, rules of Biome"}
NODE = here / "node/node_modules/.bin"
# The command that npm installs is a script for Node that starts this one.
BIOME = here / "node/node_modules/@biomejs/cli-darwin-arm64/biome"
COMMANDS = {
    "expanded": {
        "Amy": [out / "amyjsonfmt"],
        "Prettier (json-stringify)": [NODE / "prettier", "--parser=json-stringify", "--stdin-filepath=a.json"],
        "Node JSON.stringify": ["node", "-e", 'process.stdout.write(JSON.stringify(JSON.parse(require("fs").readFileSync(0,"utf8")),null,2)+"\\n")'],
        "jq": ["jq", "."],
    },
    "width": {
        "Amy": [out / "amyjsonfmt", "--width", "80"],
        "Oxfmt": [NODE / "oxfmt", "--stdin-filepath=a.json"],
        "Amy, rules of Biome": [out / "amyjsonfmt", "--biome", "80"],
        "Biome": [BIOME, "format", "--indent-style=space", "--indent-width=2", "--line-width=80", "--files-max-size=100000000", "--stdin-file-path=a.json"],
        "Prettier": [NODE / "prettier", "--parser=json", "--stdin-filepath=a.json"],
    },
}


def sh(*command, **options):
    return subprocess.run(list(map(str, command)), check=True, text=True, stdout=subprocess.PIPE, **options).stdout


def download():
    for url, expected in DOWNLOADS.items():
        path = out / url.rsplit("/", 1)[1]
        if not path.exists():
            with urllib.request.urlopen(url) as answer:
                path.write_bytes(answer.read())
        found = hashlib.sha256(path.read_bytes()).hexdigest()
        assert found == expected, f"{path} is not the file that was measured before: {found}"


def generate():
    """Files that are the same every time."""
    text = {name: (out / f"{name}.json").read_text() for name in ("twitter", "citm_catalog", "canada")}
    token = re.compile(r'"(?:\\.|[^"\\])*"|[^\s"{}\[\],:]+|[{}\[\],:]')
    source = random.Random(1)
    letters = "abcdefghijklmnopqrstuvwxyz ABC-_./"
    word = lambda least, most: "".join(source.choice(letters) for _ in range(source.randrange(least, most)))
    dumps = lambda value, **options: json.dumps(value, ensure_ascii=False, **options)
    made = {}
    for name, whole in text.items():
        tokens = token.findall(whole)
        made[f"{name}-compact"] = "".join(tokens)
        made[f"{name}-irregular"] = "".join(token + source.choice(["", "", "", " ", "  ", "\n", "\t", "\r\n    ", "\n\n "]) for token in tokens)
    made["tiny"] = dumps({"name": "example", "version": "1.2.3", "private": True, "scripts": {"build": "tsc -p .", "test": "vitest run"}, "files": ["dist", "README.md"], "engines": {"node": ">=22"}, "dependencies": {}, "devDependencies": {"typescript": "^5.9.0", "vitest": "^4.0.0"}}, indent=2) + "\n"
    made["numbers"] = dumps([[source.choice([source.random(), source.randrange(10 ** source.randrange(1, 12)), -source.random() * 1000]) for _ in range(20)] for _ in range(5000)])
    made["escapes"] = json.dumps([word(0, 30) + source.choice(['"', "\\", "\n", "é", "日本", "\t"]) * source.randrange(4) + word(0, 9) for _ in range(40000)])
    made["deep"] = "[" + ",".join(['{"a":[' * 60 + "1" + "]}" * 60] * 60) + "]"
    made["wide"] = dumps({word(3, 20) + str(i): source.choice([i, word(0, 40), None, True, 1.5]) for i in range(40000)})
    made["array"] = dumps([source.choice([source.randrange(1000), word(1, 9), True, None]) for _ in range(150000)])
    made["random-lengths"] = dumps([{word(1, 20): word(0, 60) for _ in range(6)} for _ in range(8000)], indent=2)
    records = [{"id": i, "name": word(4, 30), "tags": [word(2, 9) for _ in range(source.randrange(5))], "place": {"x": source.random(), "y": source.random()}, "note": word(0, 200), "active": source.random() < 0.5} for i in range(90000)]
    made["large"] = dumps(records, indent=2)
    for name, content in made.items():
        (out / f"{name}.json").write_text(content)


def build():
    out.mkdir(parents=True, exist_ok=True)
    # Without it, Oxfmt has lines of 100 columns.
    (out / ".oxfmtrc.json").write_text('{"printWidth": 80}\n')
    download()
    if not (out / "large.json").exists():
        generate()
    if not (out / "json.zig").exists():
        sh("git", "clone", "--quiet", ZIG[0], out / "json.zig")
    sh("git", "checkout", "--quiet", ZIG[1], cwd=out / "json.zig")
    sh("cargo", "build", "--release", "--quiet", "--locked", cwd=root)
    amy = root / "target/release/amy"
    sh(amy, "build", here / "bench.amy", "-o", out / "amy")
    sh(amy, "build", root / "examples/jsonfmt/main.amy", "-o", out / "amyjsonfmt")
    environment = {**os.environ, "RUSTFLAGS": "-C target-cpu=native"}
    # JJPWRGEM uses what is not in a stable Rust yet.
    for folder, toolchain, binary in (("oxc", "+1.100.1", "oxc-bench"), ("biome", "+1.100.1", "biome-bench"), ("rust", "+nightly-2026-08-23", "jsonfmt-bench")):
        sh("cargo", toolchain, "build", "--release", "--quiet", "--locked", "--manifest-path", here / folder / "Cargo.toml", "--target-dir", out / f"{folder}-target", env=environment)
        (out / folder).write_bytes((out / f"{folder}-target/release" / binary).read_bytes())
        (out / folder).chmod(0o755)
    sh("go", "build", "-o", out / "go", ".", cwd=here / "go")
    sh("zig", "build-exe", "-O", "ReleaseFast", "-mcpu", "native", "-lc", f"-femit-bin={out / 'zig'}", "--dep", "json", f"-Mroot={here / 'bench.zig'}", f"-Mjson={out / 'json.zig/src/json.zig'}")
    sh("clang", "-O3", "-march=native", "-flto", "-I", out, "-o", out / "yyjson", here / "yyjson.c", out / "yyjson.c")
    sh("npm", "ci", "--silent", cwd=here / "node")


system = ctypes.CDLL(None)


def watch(command, **options):
    """Runs a program. How many cycles it took on the fast cores, how many instructions, its processor and wall time in ms
    and its most memory in bytes."""
    start = time.perf_counter()
    process = subprocess.Popen(list(map(str, command)), stdout=subprocess.PIPE if "stdout" not in options else options.pop("stdout"), stderr=subprocess.DEVNULL, **options)
    said = process.stdout.read() if process.stdout else b""
    os.waitid(os.P_PID, process.pid, os.WEXITED | os.WNOWAIT)
    wall = (time.perf_counter() - start) * 1000
    usage = (ctypes.c_uint64 * 100)()
    assert system.proc_pid_rusage(process.pid, 6, usage) == 0
    status = process.wait()
    numbers = usage[2:]
    # Cycles on the slow cores are other ones, so those on the fast cores stand for all instructions.
    cycles = numbers[39] / max(numbers[38], 1) * numbers[29]
    return said, status, [round(cycles), numbers[29], (numbers[0] + numbers[1]) * 125 / 3 / 1e6, wall, numbers[28]]


def start_of(program, samples, rounds, path, result):
    name, *words = program.split()
    return [name if "/" in name else out / name, *words, samples, rounds, path, result]


TOKEN = re.compile(rb'"(?:\\.|[^"\\])*"|[^\s"]')


def compared(result, expected):
    if result == expected:
        return "same"
    return "layout" if TOKEN.findall(result) == TOKEN.findall(expected) else "tokens"


def in_memory(files, programs):
    """For each layout, file and program: its bytes compared with ours, and pairs of a short and a long run. Their
    difference has nothing of starting and reading. The length of the environment moves the stack, so it varies."""
    table = {}
    for file in files:
        path = out / f"{file}.json"
        size = path.stat().st_size
        measured, results = {}, {}
        for name, (program, _) in programs.items():
            said, status, _ = watch(start_of(program, 1, 1, path, out / "result"))
            if status:
                measured[name] = {"failed": status}
                continue
            results[name] = (out / "result").read_bytes()
            # Long enough for the clock, and not much longer for slow ones. The first round finds nothing in the caches and
            # can take 20 times as long for a small file, so more of them say how long one takes.
            rounds = 1
            for _ in range(2):
                rounds = max(2, min(200000, int(0.025 * rounds / max(int(said) / 1e9, 1e-7))))
                said = watch(start_of(program, 1, rounds, path, "/dev/null"))[0]
            measured[name] = {"rounds": rounds, "short": [], "long": []}
        for name, result in results.items():
            ours = SAME_AS.get(name, "Amy")
            measured[name]["bytes"] = compared(result, results.get(ours, results["Amy"]))
        for turn in range(PAIRS):
            environment = {**os.environ, "PAD": "x" * (turn * 16)}
            names = [name for name in measured if "short" in measured[name]]
            for name in names if turn % 2 else names[::-1]:
                one = measured[name]
                for kind, rounds in (("short", 1), ("long", one["rounds"] + 1)):
                    one[kind].append(watch(start_of(programs[name][0], 1, rounds, path, "/dev/null"), env=environment)[2])
        table[file] = {"size": size, "programs": measured}
        print(file, *(f"{name} {cycles(table[file], name):.2f}" for name in names), flush=True)
    return table


def threads(files):
    table = {}
    for file in files:
        path = out / f"{file}.json"
        rounds = max(1, 40_000_000 // path.stat().st_size)
        samples = {kind: [] for kind in ("one", "threads")}
        for _ in range(PAIRS):
            for kind in samples:
                said, _, usage = watch(start_of(f"amy {kind} 80", 1, rounds, path, "/dev/null"))
                samples[kind].append([int(said) / rounds / 1e6, usage[2] / rounds, usage[4]])
        table[file] = {"size": path.stat().st_size, **samples}
    return table


def command(files):
    table = {}
    for layout, programs in COMMANDS.items():
        for file in files:
            path = out / f"{file}.json"
            measured, results = {}, {}
            for name, words in programs.items():
                with open(path, "rb") as text, open(out / "result", "wb") as result:
                    _, status, _ = watch(words, stdin=text, stdout=result, cwd=out)
                results[name] = (out / "result").read_bytes()
                measured[name] = {"failed": status} if status else {"bytes": compared(results[name], results[SAME_AS.get(name, "Amy")]), "runs": []}
            for turn in range(PAIRS):
                names = [name for name in measured if "runs" in measured[name]]
                for name in names if turn % 2 else names[::-1]:
                    with open(path, "rb") as text:
                        measured[name]["runs"].append(watch(programs[name], stdin=text, stdout=subprocess.DEVNULL, cwd=out)[2])
            table.setdefault(layout, {})[file] = {"size": path.stat().st_size, "programs": measured}
    return table


def several():
    """Folders full of files, which each program formats in place in one process: small ones, and those from above."""
    source = random.Random(2)
    options = ["--indent-style=space", "--indent-width=2", "--line-width=80", "--files-max-size=100000000"]
    small = [json.dumps({"id": i, "names": ["name" * source.randrange(1, 9) for _ in range(source.randrange(30))], "nested": {"on": True, "size": [1, 2, 3]}}).encode() for i in range(5000)]
    batches = {
        "300 small files": {f"{i:04}.json": text for i, text in enumerate(small[:300])},
        "5000 small files": {f"{i:04}.json": text for i, text in enumerate(small)},
        "The files from above": {f"{name}.json": (out / f"{name}.json").read_bytes() for name in WORKLOADS + HELD},
    }
    results = {}
    for batch, texts in batches.items():
        amy = [out / "amyjsonfmt", "--width", "80", "--write", *texts]
        programs = {"Amy": amy, "Amy, one thread": amy, "Oxfmt": [NODE / "oxfmt", "."], "Biome": [BIOME, "format", "--write", *options, "."]}
        measured = {name: {"runs": []} for name in programs}
        # Not in `target`, since Oxfmt leaves out what git ignores.
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            (folder / ".oxfmtrc.json").write_text('{"printWidth": 80}\n')
            for turn in range(PAIRS + 1):
                for name in programs if turn % 2 else list(programs)[::-1]:
                    for file, text in texts.items():
                        (folder / file).write_bytes(text)
                    environment = {**os.environ, "AMY_WORKERS": "1"} if name == "Amy, one thread" else os.environ
                    _, status, usage = watch(programs[name], cwd=folder, env=environment)
                    assert status == 0, name
                    measured[name]["runs"].append(usage)
                    if turn == 0:
                        measured[name]["texts"] = [(folder / file).read_bytes() for file in texts]
        ours = measured["Amy"]["texts"]
        for one in measured.values():
            one["same"] = sum(text == our for text, our in zip(one.pop("texts"), ours))
            # The first time, the system reads the programs from the disk.
            one["runs"] = one["runs"][1:]
        results[batch] = {"files": len(texts), "size": sum(map(len, texts.values())), "programs": measured}
        print(batch, *(f"{name} {statistics.median(run[3] for run in one['runs']):.1f} ms" for name, one in measured.items()), flush=True)
    return results


def difference(file, name, of, choose=statistics.median):
    one = file["programs"][name]
    return (choose(run[of] for run in one["long"]) - choose(run[of] for run in one["short"])) / one["rounds"]


def cycles(file, name):
    return difference(file, name, 0) / file["size"]


def spread(file, name):
    """The middle half of the pairs around the median, in percent of it."""
    one = file["programs"][name]
    pairs = [long[0] - short[0] for short, long in zip(one["short"], one["long"])]
    low, middle, high = statistics.quantiles(pairs, n=4)
    return (high - low) / 2 / middle * 100


HEAD = """# Results

Made by `run.py report`; [README.md](README.md) says what the numbers mean. {processor}, macOS {system}, commit {commit}.

¹ another layout, ² other numbers or texts. Only programs that write the same bytes as Amy get a ratio: their time divided
by Amy's, so more than 1 means that Amy is faster.

"""
MARKS = {"same": "", "layout": " ¹", "tokens": " ²"}


def rows(heads, lines):
    return [f"| {' | '.join(heads)} |", f"| --- |{' ---: |' * (len(heads) - 1)}", *(f"| {' | '.join(line)} |" for line in lines), ""]


def in_memory_report(table, programs, detail):
    files = list(table)
    measured = table[files[0]]["programs"]
    programs = {**programs, **{name: ("", "") for name in measured if name not in programs}}
    ours = lambda name: SAME_AS[name] if SAME_AS.get(name) in measured else "Amy"

    def cell(name, file):
        one = table[file]["programs"][name]
        if "failed" in one:
            return "fails"
        value = cycles(table[file], name)
        if name.startswith("Amy"):
            return f"**{value:.2f}**"
        ratio = f"{value / cycles(table[file], ours(name)):.2f}×"
        return f"{value:.2f} ({ratio}){MARKS[one['bytes']]}" if one["bytes"] == "same" else f"{value:.2f}{MARKS[one['bytes']]}"

    lines = rows(["Cycles for a byte", *files], [[name + (f" ({remark})" if remark else ""), *(cell(name, file) for file in files)] for name, (_, remark) in programs.items()])
    if detail:
        of = lambda file, name: (table[file]["programs"][name], table[file])
        lines += rows(["Of " + ", ".join(files[:3]), "Time in ms", "MiB/s", "Instructions for a byte", "Spread", "Most memory in MiB"], [
            [name, *(" / ".join(texts) for texts in zip(*(
                ("fails",) * 5 if "failed" in of(file, name)[0] else (
                    f"{difference(table[file], name, 2):.2f}",
                    f"{table[file]['size'] / 1048576 / difference(table[file], name, 2) * 1000:.0f}",
                    f"{difference(table[file], name, 1) / table[file]['size']:.1f}",
                    f"±{spread(table[file], name):.0f} %",
                    f"{statistics.median(run[4] for run in of(file, name)[0]['short']) / 1048576:.1f}",
                ) for file in files[:3])))] for name in programs])
    return lines


def report(results):
    lines = []
    titles = {"expanded": "Every entry on a line of its own", "width": "As much on a line as fits into 80 columns", "tree": "Libraries that read into a tree and write it"}
    for part, title in (("memory", "In one process"), ("held", "Files that nobody looked at before")):
        if part not in results:
            continue
        lines += [f"## {title}", ""]
        for layout, table in results[part].items():
            lines += [f"### {titles[layout]}", ""]
            names = list(table)
            lines += in_memory_report({name: table[name] for name in names[:9]}, PROGRAMS[layout], part == "memory")
            if names[9:]:
                lines += in_memory_report({name: table[name] for name in names[9:]}, PROGRAMS[layout], False)
    if "threads" in results:
        lines += ["## All processors", "", "The time that goes by, and in brackets what the processors work together.", ""]
        middle = lambda samples, of: statistics.median(sample[of] for sample in samples)
        lines += rows(["At 80 columns", "MB", "One thread", "All", "Faster"], [
            [name, f"{one['size'] / 1e6:.1f}", f"{middle(one['one'], 0):.2f} ms", f"{middle(one['threads'], 0):.2f} ms ({middle(one['threads'], 1):.2f})", f"{middle(one['one'], 0) / middle(one['threads'], 0):.1f}×"] for name, one in results["threads"].items()])
    if "command" in results:
        lines += ["## A new process for each file", "", "The time that goes by, from standard input to nowhere, and the most memory.", ""]
        for layout, table in results["command"].items():
            def cell(name, file):
                one = table[file]["programs"][name]
                if "failed" in one:
                    return "fails"
                wall = lambda name: statistics.median(run[3] for run in table[file]["programs"][name]["runs"])
                ratio = "" if name in ("Amy", *SAME_AS.values()) or one["bytes"] != "same" else f" ({wall(name) / wall(SAME_AS.get(name, 'Amy')):.1f}×)"
                return f"{wall(name):.1f} ms{ratio}, {statistics.median(run[4] for run in one['runs']) / 1048576:.0f} MiB{MARKS[one['bytes']]}"
            lines += [f"### {titles[layout]}", ""] + rows(["", *table], [[name, *(cell(name, file) for file in table)] for name in COMMANDS[layout]])
    if "several" in results:
        lines += ["## Several files in one process", "", "The time until all are formatted in place, the most memory, and how many files have the same bytes as Amy's.", ""]
        batches = results["several"]
        def cell(name, batch):
            one = batch["programs"][name]
            wall = lambda name: statistics.median(run[3] for run in batch["programs"][name]["runs"])
            ratio = "" if name == "Amy" else f" ({wall(name) / wall('Amy'):.1f}×)"
            return f"{wall(name):.1f} ms{ratio}, {statistics.median(run[4] for run in one['runs']) / 1048576:.0f} MiB, {one['same']}"
        lines += rows(["At 80 columns", *(f"{name}, {batch['size'] / 1e6:.1f} MB" for name, batch in batches.items())], [[name, *(cell(name, batch) for batch in batches.values())] for name in batches["300 small files"]["programs"]])
    return "\n".join(lines)


def main():
    parts = sys.argv[1:] or ["build", "memory", "held", "threads", "command", "several", "report"]
    also = dict(entry.split("=", 1) for entry in filter(None, os.environ.get("ALSO", "").split(";")))
    results = json.loads(stored.read_text()) if stored.exists() else {}

    def store(part, result):
        results[part] = result
        stored.write_text(json.dumps(results, separators=(",", ":")) + "\n")

    if "build" in parts:
        build()
        store("machine", {"processor": sh("sysctl", "-n", "machdep.cpu.brand_string").strip(), "system": sh("sw_vers", "-productVersion").strip(), "commit": sh("git", "rev-parse", "HEAD", cwd=root).strip()})
    for part, files in (("memory", WORKLOADS), ("held", HELD)):
        if part in parts:
            tables = {}
            for layout, programs in PROGRAMS.items():
                more = {name: (command.replace("expand|width", "width" if layout == "width" else "expand"), "") for name, command in also.items()}
                print(f"--- {part}, {layout}: cycles for a byte")
                tables[layout] = in_memory(files, {**programs, **more})
            store(part, tables)
    if "threads" in parts:
        store("threads", threads(["tiny", "twitter", "citm_catalog", "canada", "semanticscholar-corpus", "large"]))
    if "command" in parts:
        store("command", command(["tiny", "twitter", "citm_catalog", "canada", "large"]))
    if "several" in parts:
        store("several", several())
    if "report" in parts:
        (here / "RESULTS.md").write_text(HEAD.format(**results["machine"]) + report(results) + "\n")
        print(here / "RESULTS.md")


if __name__ == "__main__":
    main()
