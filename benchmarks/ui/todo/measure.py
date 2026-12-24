#!/usr/bin/env python3
"""Measures the same todo app in several frameworks, in turns, and prints a table.

    measure.py [--build] [--rounds 2] [--only amy,swiftui] [--json FILE]

Needs macOS, and the right to record the screen and to send keys for the terminal. Windows come to the front while it
runs, so leave the computer alone. `--build` makes everything first; the programs go to build/todo in the repository.
"""
import argparse, json, os, pathlib, shutil, statistics, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[2]
OUT = pathlib.Path(os.environ.get("TODO_OUT", ROOT / "build" / "todo"))
RUST = ["gpui", "egui", "iced", "slint", "tauri"]
ELECTRON = HERE / "electron/node_modules/electron/dist/Electron.app"
APPS = ["amy", "swiftui", "gpui", "egui", "iced", "slint", "tauri", "electron"]
SOURCES = {
    "amy": [ROOT / "examples/ui/todo.amy"], "swiftui": [HERE / "swiftui/Todo.swift"], "electron": [HERE / "web/index.html", HERE / "electron/main.js"],
    "tauri": [HERE / "web/index.html", HERE / "tauri/src/main.rs"], "slint": [HERE / "slint/todo.slint", HERE / "slint/src/main.rs"],
    **{name: [HERE / name / "src/main.rs"] for name in ["gpui", "egui", "iced"]},
}


def run(*words, **more):
    return subprocess.run([str(word) for word in words], check=True, **more)


def command(name):
    if name == "electron":
        return [str(ELECTRON / "Contents/MacOS/Electron"), str(HERE / "electron")]
    return [str(OUT / f"target-{name}/release/todo-{name}" if name in RUST else OUT / f"todo-{name}")]


def build(names):
    OUT.mkdir(parents=True, exist_ok=True)
    amy = os.environ.get("AMY", "amy")
    for name in names:
        if name == "amy":
            run(amy, "build", ROOT / "examples/ui/todo.amy", "-o", OUT / "todo-amy")
        elif name == "swiftui":
            run("swiftc", "-O", "-parse-as-library", HERE / "swiftui/Todo.swift", "-o", OUT / "todo-swiftui")
        elif name == "electron":
            shutil.copy(HERE / "web/index.html", HERE / "electron/index.html")
            run("npm", "install", "--no-audit", "--no-fund", cwd=HERE / "electron")
            run("node", "node_modules/electron/install.js", cwd=HERE / "electron")
        else:
            run("cargo", "build", "--release", cwd=HERE / name, env={**os.environ, "CARGO_TARGET_DIR": str(OUT / f"target-{name}")})


def size(name):
    path = ELECTRON if name == "electron" else pathlib.Path(command(name)[0])
    files = [path] if path.is_file() else [each for each in path.rglob("*") if each.is_file() and not each.is_symlink()]
    return sum(each.stat().st_size for each in files) / 1e6


def ask(meter, what, *words):
    done = subprocess.run([str(meter), what, *map(str, words)], capture_output=True, text=True, timeout=90)
    if done.returncode != 0:
        print(f"{what} {words}: {done.stderr.strip()}", file=sys.stderr)
        return {}
    return json.loads(done.stdout)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", action="store_true")
    parser.add_argument("--rounds", type=int, default=2)
    parser.add_argument("--only", default=",".join(APPS))
    parser.add_argument("--json")
    options = parser.parse_args()
    names = options.only.split(",")
    if options.build:
        build(names)
    meter = OUT / "meter"
    if not meter.exists() or meter.stat().st_mtime < (HERE / "meter.swift").stat().st_mtime:
        OUT.mkdir(parents=True, exist_ok=True)
        run("swiftc", "-O", HERE / "meter.swift", "-o", meter)
    seen = {name: {"start_ms": []} for name in names}
    load = [os.getloadavg()[0]]
    for turn in range(options.rounds):
        # Not always the same one after the same one.
        for name in names if turn % 2 == 0 else names[::-1]:
            words = command(name)
            # The first start after a while reads the program from the disk.
            seen[name]["start_ms"] += [ms for ms in ask(meter, "start", 5, *words).get("ms", [])[1:] if ms > 0]
            for what, values in [("use", ask(meter, "use", *words)), ("scroll", ask(meter, "scroll", *words, *(["-NSTreatUnknownArgumentsAsOpen", "NO"] if name == "swiftui" else []), 1000))]:
                for key, value in values.items():
                    if key != "what":
                        seen[name].setdefault(key if what == "use" else f"scroll_{key}", []).append(value)
            print(f"round {turn + 1}: {name}", file=sys.stderr, flush=True)
        load.append(os.getloadavg()[0])
    result = {
        name: {**{key: statistics.median(values) for key, values in all.items() if values}, "size_mb": size(name), "lines": sum(len(path.read_text().splitlines()) for path in SOURCES[name])}
        for name, all in seen.items()
    }
    if options.json:
        pathlib.Path(options.json).write_text(json.dumps({"load": load, "median": result, "all": seen}, indent=1))
    rows = [
        ("Start until it can be seen, ms", "start_ms", 0), ("Memory, MB", "memory_mb", 0), ("Key until it can be seen, ms", "key_ms_p50", 1), ("... slowest 5 %", "key_ms_p95", 1),
        ("Processor per key, ms", "cpu_ms_per_key", 2), ("Pictures per second while scrolling", "scroll_pictures_per_s", 0), ("... late ones in 4 s", "scroll_late", 0),
        ("Processor while scrolling, ms/s", "scroll_cpu_ms_per_s", 0), ("Energy while scrolling, mW", "scroll_energy_mj_per_s", 0), ("Processor while idle, ms/s", "idle_cpu_ms_per_s", 1), ("Program, MB", "size_mb", 1), ("Lines", "lines", 0),
    ]
    print("| | " + " | ".join(names) + " |\n|---|" + "---:|" * len(names))
    for label, key, digits in rows:
        print(f"| {label} | " + " | ".join(f"{result[name][key]:.{digits}f}" if key in result[name] else "–" for name in names) + " |")
    print("\nload of the computer: " + ", ".join(f"{each:.1f}" for each in load))


if __name__ == "__main__":
    main()
