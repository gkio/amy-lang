"""Compares reading and writing JSON: `benchmarks/json/run.py`. Needs macOS, Rust, clang, Go, Zig, Bun and Node.

Every program reads the same three files into values of known types, except in JavaScript, which has none. Before
anything is measured, all have to show the same values as Python reads. The files and simdjson are downloaded once."""
import hashlib
import json
import os
import re
import subprocess
import urllib.request
from pathlib import Path

ROUNDS = 5
# How much text each measurement reads or writes.
BYTES = 100_000_000
DATA = "https://raw.githubusercontent.com/simdjson/simdjson-data/4197c425e857f0ec38e89822fdd0bd9ea21f4daf/jsonexamples"
SIMDJSON = "https://github.com/simdjson/simdjson/releases/download/v5.5.0"
DOWNLOADS = {
    f"{DATA}/twitter.json": "30721e496a8d73cfc50658923c34eb2c0fbe15ee6835005e43ee624d8dedf200",
    f"{DATA}/citm_catalog.json": "a73e7a883f6ea8de113dff59702975e60119b4b58d451d518a929f31c92e2059",
    f"{DATA}/canada.json": "f83b3b354030d5dd58740c68ac4fecef64cb730a0d12a90362a7f23077f50d78",
    f"{SIMDJSON}/simdjson.h": "32ace8e818e47a9202539fbd7768c93ca9228f84c64ce0e6e7983f831181de4a",
    f"{SIMDJSON}/simdjson.cpp": "cbc8e29213bcc634a137667cdb1b50cf51ce4708334a6db9aec5e69f92f007fe",
}
FILES = ["twitter", "citm_catalog", "canada"]
# These programs cannot write.
READ_ONLY = ["simdjson (C++)"]
here = Path(__file__).resolve().parent
root = here.parents[1]
out = root / "target/bench/json"


def sh(*command, **options):
    return subprocess.run(list(map(str, command)), check=True, text=True, stdout=subprocess.PIPE, **options).stdout


def download(url, expected):
    out.mkdir(parents=True, exist_ok=True)
    path = out / url.rsplit("/", 1)[1]
    if not path.exists():
        with urllib.request.urlopen(url) as answer:
            path.write_bytes(answer.read())
    assert hashlib.sha256(path.read_bytes()).hexdigest() == expected, f"{path} is not the file that was measured before"


def declared(name, language):
    return sh("python3", "-I", here / "declare.py", out / f"{name}.json", language)


def write_program(name):
    """Writes the program in Amy for the types in one file."""
    path = out / f"{name}.amy"
    path.write_text((here / "json.amy").read_text() + declared(name, "amy"))
    return path


def write_dense(name):
    """Writes the same file without spaces and line breaks, as programs send it to each other."""
    path = out / f"{name}.dense.json"
    path.write_text(re.sub(r'("(?:\\.|[^"\\])*")|\s+', r"\1", (out / f"{name}.json").read_text()))
    return path


def build(name):
    """Compiles the program of every language for the types in one file."""
    types = {language: out / f"{name}.types.{language}" for language in ("rust", "go", "zig", "cpp")}
    for language, path in types.items():
        path.write_text(declared(name, language))

    amy = write_program(name)
    sh(root / "target/release/amy", "build", amy, "-o", out / f"{name}-amy")

    environment = {**os.environ, "TYPES": str(types["rust"]), "RUSTFLAGS": "-C target-cpu=native -A non_snake_case"}
    for library in ("sonic-rs", "serde_json"):
        folder = out / library
        sh("cargo", "build", "--release", "--quiet", "--locked", "--manifest-path", here / "rust/Cargo.toml", "--target-dir", folder, "--features", library, env=environment)
        (folder / "release/json").rename(out / f"{name}-{library}")

    for library, functions in {"encoding/json": "json.Marshal, json.Unmarshal", "github.com/bytedance/sonic": "sonic.ConfigStd.Marshal, sonic.ConfigFastest.Unmarshal"}.items():
        folder = out / "go"
        folder.mkdir(exist_ok=True)
        for file in ("json.go", "go.mod", "go.sum"):
            (folder / file).write_bytes((here / "go" / file).read_bytes())
        (folder / "types.go").write_text("package main\n" + types["go"].read_text())
        (folder / "library.go").write_text(f'package main\n\nimport "{library}"\n\nvar marshal, unmarshal = {functions}\n')
        sh("go", "build", "-o", out / f"{name}-go-{library.rsplit('/')[-1]}", ".", cwd=folder)

    zig = out / f"{name}.zig"
    zig.write_text(types["zig"].read_text() + (here / "json.zig").read_text())
    sh("zig", "build-exe", "-O", "ReleaseFast", "-lc", f"-femit-bin={out / f'{name}-zig'}", zig)

    sh("clang++", "-std=c++20", "-O3", "-march=native", f'-DTYPES="{types["cpp"]}"', "-I", out, "-o", out / f"{name}-simdjson", here / "json.cpp", out / "simdjson.o")


def programs(name):
    return {
        "Amy": [out / f"{name}-amy"],
        "simdjson (C++)": [out / f"{name}-simdjson"],
        "sonic-rs (Rust)": [out / f"{name}-sonic-rs"],
        "serde_json (Rust)": [out / f"{name}-serde_json"],
        "sonic (Go)": [out / f"{name}-go-sonic"],
        "Go": [out / f"{name}-go-json"],
        "Zig": [out / f"{name}-zig"],
        "Bun": ["bun", here / "json.js"],
        "Node": ["node", here / "json.js"],
    }


def same(value):
    """Without the difference between 1 and 1.0, and between null and missing."""
    if isinstance(value, dict):
        return {key: same(item) for key, item in value.items() if item is not None}
    if isinstance(value, list):
        return [same(item) for item in value]
    # JavaScript has only numbers with a fraction, so it cannot hold some of the largest whole ones here.
    return float(value) if type(value) is int else value


def run(command, action, times, path):
    report = subprocess.run(["/usr/bin/time", "-l", *map(str, command), action, str(times), str(path)], check=True, capture_output=True, text=True).stderr
    find = lambda pattern: int(re.search(pattern, report)[1])
    return {"cycles": find(r"(\d+)\s+cycles elapsed"), "bytes": find(r"(\d+)\s+maximum resident")}


def cycles(file, program):
    """Cycles for each byte of text, without those for starting and for reading it once."""
    least = {key: min(run["cycles"] for run in file["programs"][program][key]) for key in ("start", "runs")}
    return (least["runs"] - least["start"]) / file["times"] / file["size"]


def main():
    for url, expected in DOWNLOADS.items():
        download(url, expected)
    sh("cargo", "build", "--release", "--quiet", cwd=root)
    sh("clang++", "-std=c++20", "-O3", "-march=native", "-c", "-o", out / "simdjson.o", out / "simdjson.cpp")
    results = {}
    for name in FILES:
        build(name)
        text = (out / f"{name}.json").read_text()
        dense = write_dense(name)
        expected = same(json.loads(text))
        for path in (out / f"{name}.json", dense):
            for program, command in programs(name).items():
                assert same(json.loads(sh(*command, "show", 0, path))) == expected, (program, path)
        for kind, action, path in (("read", "read", out / f"{name}.json"), ("read dense", "read", dense), ("write", "write", dense)):
            size = path.stat().st_size
            times = BYTES // size
            measured = {program: {"start": [], "runs": []} for program in programs(name) if action == "read" or program not in READ_ONLY}
            for _ in range(ROUNDS):
                for program, measurements in measured.items():
                    measurements["start"].append(run(programs(name)[program], action, 0, path))
                    measurements["runs"].append(run(programs(name)[program], action, times, path))
            results.setdefault(kind, {})[name] = {"size": size, "times": times, "programs": measured}
    (root / "benchmarks/results/json.json").write_text(json.dumps(results, separators=(",", ":")) + "\n")

    for kind, files in results.items():
        print(f"\n{kind}, cycles per byte\n\n| | {' | '.join(files)} |\n| --- |{' ---: |' * len(files)}")
        for program in files["twitter"]["programs"]:
            print(f"| {program} | {' | '.join(f'{cycles(file, program):.2f}' for file in files.values())} |")


if __name__ == "__main__":
    main()
