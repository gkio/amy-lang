#!/usr/bin/env python3
"""Says how much faster or slower a change made Amy: `benchmarks/compare.py [BEFORE]` writes `benchmarks/COMPARE.md`.

BEFORE is a commit. Without it, changes that are not committed are compared with the last commit. If there are none, the
last commit that changed the compiler is compared with the one before it.

Needs hyperfine 2, and measures Bun, Rust, Blood, Go and Zig if they are there. A compiler that is not in the path, like that
of Blood, can be unpacked into `target/blood`. `RUNS` says how often each version of Amy runs."""
import json
import os
import random
import re
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from datetime import date
from pathlib import Path

import pictures

RUNS = int(os.environ.get("RUNS", "15"))
# Other languages are much slower than a change of Amy is large, so a few runs are enough.
OTHER_RUNS = 3
# Less than 2 % can also come from where things end up in memory.
THRESHOLD = 0.02
VERSIONS = ("before", "now", "amy")
# How to ask for the version of the other languages.
LANGUAGES = {"bun": "bun --version", "rust": "rustc --version", "blood": "blood --version", "go": "go version", "zig": "zig version"}
COMPILER = ["crates", "std", "Cargo.toml", "Cargo.lock", ":!crates/*/tests/*"]
root = Path(__file__).resolve().parents[1]
out = root / "target/compare"
os.environ["PATH"] += f"{os.pathsep}{root / 'target/blood'}"


def run(*command, **options):
    return subprocess.run(command, check=True, capture_output=True, **{"cwd": root, **options}).stdout


def git(*command):
    return run("git", *command).decode().strip()


def versions(given):
    """The commit to compare with, and how to call what is there now."""
    changed = git("status", "--porcelain", "--", *COMPILER)
    before = given or ("HEAD" if changed else git("rev-list", "-1", "HEAD", "--", *COMPILER) + "~1")
    now = f"<code>{git('rev-parse', '--short', 'HEAD')}</code>" + (" with changes that are not committed" if changed else "")
    return git("rev-parse", "--short", f"{before}^{{commit}}"), now


def build_now():
    run("cargo", "build", "--release", "--quiet")
    return root / "target/release/amy"


def build_before(commit):
    """Builds an earlier compiler once and keeps it."""
    compiler = out / "compilers" / commit
    if not compiler.exists():
        # Not inside this folder, where cargo would take it for a part of this workspace.
        with tempfile.TemporaryDirectory() as source:
            # `-m` makes the files new. With the time of the commit, cargo would take them for those of an earlier build.
            run("tar", "-x", "-m", "-C", source, input=run("git", "archive", commit))
            run("cargo", "build", "--release", "--quiet", "--locked", "--target-dir", out / "cargo", cwd=source)
        compiler.parent.mkdir(exist_ok=True)
        shutil.copy(out / "cargo/release/amy", compiler)
    return compiler


def aligned():
    """The environment with a clang that starts functions and loops at multiples of 64 bytes.

    Otherwise a change of one function moves all code after it, and that alone made `sieve` 15 % slower on one processor and
    `matrix` 17 % faster on another (#42)."""
    clang = out / "aligned"
    clang.write_text(f'#!/bin/sh\nexec {shlex.quote(os.environ.get("AMY_CLANG", "clang"))} "$@" -falign-loops=64 -mllvm -align-all-functions=6\n')
    clang.chmod(0o755)
    return {**os.environ, "AMY_CLANG": str(clang)}


def version(language):
    return re.search(r"[0-9.]+[0-9]", run(*LANGUAGES[language].split()).decode())[0]


def build_other(language, source, program):
    """Builds a program in another language, unless it is there and its source did not change since."""
    if program.exists() and program.stat().st_mtime > source.stat().st_mtime:
        return
    if language == "rust":
        run("rustc", "-C", "opt-level=3", "-C", "panic=abort", "-o", program, source)
    elif language == "go":
        run("go", "build", "-o", program, source)
    elif language == "zig":
        run("zig", "build-exe", "-O", "ReleaseFast", f"-femit-bin={program}", source)
    elif language == "blood":
        with tempfile.TemporaryDirectory() as project:
            shutil.copy(source, project)
            Path(project, "package.blood").write_text(f'Package {{ name: "{source.stem}", src: ".", entry: "{source.stem}.main" }}\n')
            # `--lto thin` makes it faster. The cache would otherwise go into the home folder.
            run("blood", "build", "--lto", "thin", "-o", program, cwd=project, env={**os.environ, "HOME": project})


def build(name, before, now, alike):
    """The commands that run one program, after checking that all print the same.

    `before` and `now` have aligned code, from `alike`, and are only for each other. `amy` is what `amy build` makes now, for comparing it
    with other languages."""
    source = root / f"benchmarks/{name}/{name}"
    # The same file name for all, since a program for macOS contains its name: equal programs are then equal byte for byte.
    others = [language for language, ask in LANGUAGES.items() if shutil.which(ask.split()[0])]
    built = {who: out / who / name for who in VERSIONS}
    built |= {language: out / f"{language}-{version(language)}" / name for language in others if language != "bun"}
    for program in built.values():
        program.parent.mkdir(exist_ok=True)
    run(now, "build", f"{source}.amy", "-o", built["amy"])
    run(now, "build", f"{source}.amy", "-o", built["now"], env=alike)
    try:
        run(before, "build", f"{source}.amy", "-o", built["before"], env=alike)
    except subprocess.CalledProcessError:
        print(f"{name}: left out, since the earlier Amy cannot compile it")
        return None
    for language in others:
        if language != "bun":
            build_other(language, source.with_suffix(".rs" if language == "rust" else f".{language}"), built[language])
    commands = {who: [str(built[who])] if who in built else ["bun", f"{source}.js"] for who in (*VERSIONS, *others)}
    if (make := source.with_name("input.py")).exists():
        text = out / f"{name}.txt"
        if not text.exists():
            text.write_bytes(run(sys.executable, make))
        commands = {who: [*command, str(text)] for who, command in commands.items()}
    if len({run(*command) for command in commands.values()}) > 1:
        sys.exit(f"{name}: the programs print different things")
    return commands


def measure(programs):
    """The times of all programs in milliseconds.

    Every round runs each program once. When the computer is busy for a while, that slows down one run of each program and
    not all runs of one, which would look like a change."""
    times = {name: {who: [] for who in commands} for name, commands in programs.items()}
    for turn in range(RUNS):
        print(f"\rRound {turn + 1} of {RUNS}", end="", flush=True)
        others = turn * OTHER_RUNS % RUNS < OTHER_RUNS
        order = [(name, who) for name, commands in programs.items() for who in commands if others or who in VERSIONS]
        if turn % 2:
            order.reverse()
        with tempfile.NamedTemporaryFile(suffix=".json") as file:
            named = [part for name, who in order for part in ("--command-name", f"{name} {who}", shlex.join(programs[name][who]))]
            run("hyperfine", "--shell=none", "--output", "pipe", "--runs", "1", "--export-json", file.name, *named)
            for result in json.load(file)["results"]:
                name, who = result["name"].split()
                times[name][who].append(result["measurements"][0]["time_wall_clock"]["value"] * 1000)
    print()
    return times


def judge(before, now):
    """How long it takes now compared with before, and what that means.

    It only counts as a change if it is large enough, and if 95 % of the results that other rounds could have given agree."""
    rounds, chance = list(zip(before, now)), random.Random(0)

    def ratio(chosen):
        return statistics.median(new for _, new in chosen) / statistics.median(old for old, _ in chosen)

    found = sorted(ratio(chance.choices(rounds, k=len(rounds))) for _ in range(2000))
    measured, low, high = ratio(rounds), found[50], found[1949]
    if high < 1 and measured <= 1 - THRESHOLD:
        return measured, f"{1 / measured:.2f}× faster"
    if low > 1 and measured >= 1 + THRESHOLD:
        return measured, f"{measured:.2f}× slower"
    return measured, "same" if low >= 1 - THRESHOLD and high <= 1 + THRESHOLD else "no clear change"


def compare(name, times, commands):
    ratio, verdict = judge(times["before"], times["now"])
    if Path(commands["before"][0]).read_bytes() == Path(commands["now"][0]).read_bytes():
        verdict = "same"
    return {"title": pictures.BENCHMARKS[name], "ratio": ratio, "verdict": verdict, "changed": verdict.endswith(("faster", "slower")),
            "times": {who: statistics.median(runs) for who, runs in times.items()}}


def headline(rows):
    """The geometric mean, in which every program counts the same. What did not clearly change counts as no change."""
    ratio = statistics.geometric_mean(row["ratio"] if row["changed"] else 1 for row in rows)
    faster, slower = f"{1 / ratio:.2f}", f"{ratio:.2f}"
    if "1.00" in (faster, slower):
        return "Amy is as fast as before"
    return f"Amy is {faster}× faster than before" if ratio < 1 else f"Amy is {slower}× slower than before"


def averages(rows):
    """How much longer the other languages take than Amy, also as a geometric mean."""
    return {language: statistics.geometric_mean(row["times"][language] / row["times"]["amy"] for row in rows)
            for language in LANGUAGES if language in rows[0]["times"]}


def listed(words):
    return " and ".join(filter(None, [", ".join(words[:-1]), words[-1]]))


def show(milliseconds):
    return f"{milliseconds:.1f} ms" if milliseconds < 99.95 else f"{milliseconds:.0f} ms"


def processor():
    if sys.platform == "darwin":
        return run("sysctl", "-n", "machdep.cpu.brand_string").decode().strip()
    return next(line.split(":")[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines() if line.startswith("model name"))


def page(rows, before, now):
    def picture(name, words):
        return f"""<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/{name}-dark.svg">
    <img alt="{words} The table below has the same numbers." src="../docs/images/{name}-light.svg">
  </picture>
</p>"""

    others = averages(rows)
    names = [language.title() for language in others]
    ratios = listed([f"{name} {ratio:.2f}" for name, ratio in zip(names, others.values())])
    versioned = [f"{language.title()} {version(language)}" for language in others]
    table = "\n".join(f"| {row['title']} | " + " | ".join(show(row["times"][who]) for who in ("before", "now")) + f" | {row['verdict']} | "
                      + " | ".join(show(row["times"][who]) for who in ("amy", *others)) + " |" for row in rows)
    today = date.today()
    return f"""# {headline(rows)}

{picture("compare", "Bars with the time of each program now and before.")}

<p align="center">
  <i>Shorter is better. {processor()}, {today.day} {today:%B %Y}, {RUNS} runs each, before and now in turns.<br>
  Before is <code>{before}</code>, now is {now}.<br>
  Both have functions and loops at multiples of 64 bytes, so that code which only moved does not count as a change.</i>
</p>

## Against {listed(names)}

{picture("compare-average", f"Bars with how long each language takes, where Amy is 1: {ratios}.")}

{picture("compare-languages", f"Bars with the time of each program in Amy and in {listed(names)}.")}

<p align="center">
  <i>Shorter is better, and each program has its own scale. This is Amy as <code>amy build</code> makes it.<br>
  {listed(versioned)} ran {min(OTHER_RUNS, RUNS)} times each.<br>
  The average is a geometric mean of these programs and not a general ranking.
  <a href="../BENCHMARKS.md#rules">Not every language does the same checks.</a></i>
</p>

<details>
<summary>The same numbers as a table</summary>

| | Before | Now | | Amy | {" | ".join(names)} |
| --- | ---: | ---: | --- | ---: |{" ---: |" * len(others)}
{table}

</details>
"""


def main():
    before, now = versions(sys.argv[1] if len(sys.argv) > 1 else None)
    out.mkdir(parents=True, exist_ok=True)
    print(f"Building Amy as it is now and as it was in {before}")
    with ThreadPoolExecutor(4) as pool:
        compilers = [job.result() for job in (pool.submit(build_before, before), pool.submit(build_now))]
        alike = aligned()
        built = list(pool.map(lambda name: build(name, *compilers, alike), pictures.BENCHMARKS))
    programs = {name: commands for name, commands in zip(pictures.BENCHMARKS, built) if commands}
    times = measure(programs)
    rows = sorted((compare(name, times[name], programs[name]) for name in programs), key=lambda row: row["ratio"])
    pictures.compared(rows, averages(rows), show)
    (root / "benchmarks/COMPARE.md").write_text(page(rows, before, now))
    for row in rows:
        print(f"{row['title']:<26}{show(row['times']['before']):>9} → {show(row['times']['now']):>8}  {row['verdict']}")
    print("Times as long as Amy: " + ", ".join(f"{language.title()} {ratio:.2f}" for language, ratio in averages(rows).items()))
    print(f"{headline(rows)}: benchmarks/COMPARE.md")


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"{shlex.join(map(str, error.cmd))}\n{error.stderr.decode()}")
