#!/usr/bin/env python3
"""Times brew and AmyBrew with the same work, in turns, in a prefix that is only for tests.

bench.py LAB OUT.json [--amybrew PATH] [--rounds N] [--only search,queries,update,install,many,cask,source]

LAB has `prefix` and `cache`, and `prefix-update` and `cache-update` for `update`, which changes the version of Homebrew.
Never give it a prefix that somebody uses: it installs and uninstalls.
"""
import argparse, json, os, platform, subprocess, sys, tempfile, time

parser = argparse.ArgumentParser()
parser.add_argument("lab")
parser.add_argument("out")
parser.add_argument("--amybrew")
parser.add_argument("--rounds", type=int, default=7)
parser.add_argument("--only", default="search,update,install,uninstall")
options = parser.parse_args()
lab = os.path.abspath(options.lab)
if lab.startswith(("/opt/homebrew", "/usr/local")):
    sys.exit("this is a real Homebrew")


def environment(kind):
    prefix = f"{lab}/prefix{kind}"
    return {
        "HOME": f"{lab}/home", "USER": os.environ["USER"], "PATH": f"{prefix}/bin:/usr/bin:/bin:/usr/sbin:/sbin", "TERM": "dumb",
        "LANG": "en_US.UTF-8", "HOMEBREW_CACHE": f"{lab}/cache{kind}", "HOMEBREW_LOGS": f"{lab}/logs", "HOMEBREW_TEMP": f"{lab}/tmp",
        "HOMEBREW_NO_ANALYTICS": "1", "HOMEBREW_NO_AUTO_UPDATE": "1", "HOMEBREW_NO_ENV_HINTS": "1", "HOMEBREW_NO_INSTALL_CLEANUP": "1",
        "HOMEBREW_CASK_OPTS": f"--appdir={lab}/apps",
        "AMYBREW_PREFIX": prefix,
    }


def run(tool, words, kind=""):
    program = options.amybrew if tool == "amybrew" else f"{lab}/prefix{kind}/bin/brew"
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as errors:
        start = time.perf_counter()
        child = subprocess.Popen([program, *words], env=environment(kind), stdout=out, stderr=errors, stdin=subprocess.DEVNULL)
        _, status, usage = os.wait4(child.pid, 0)
        seconds = time.perf_counter() - start
        child.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0), errors.seek(0)
        said = errors.read().decode(errors="replace")
        if child.returncode != 0:
            sys.exit(f"{tool} {' '.join(words)} failed: {said}{out.read().decode(errors='replace')}")
    return {
        "tool": tool, "command": " ".join(words), "seconds": seconds, "cpu": usage.ru_utime + usage.ru_stime,
        "peak_mb": usage.ru_maxrss / 1e6, "load": os.getloadavg()[0],
    }


only = options.only.split(",")
tools = ["brew"] + (["amybrew"] if options.amybrew else [])
samples = []
if "update" in only:
    run("brew", ["update"], "-update")
if "install" in only and os.path.exists(f"{lab}/prefix/Cellar/jq"):
    run("brew", ["uninstall", "jq"])
for turn in range(options.rounds + 1):
    for tool in tools if turn % 2 else tools[::-1]:
        found = []
        if "search" in only:
            found.append(run(tool, ["search", "wget"]))
        if "queries" in only:
            for words in ("list", "outdated", "info jq", "deps wget", "uses jq", "search --desc json", "upgrade --dry-run"):
                found.append(run(tool, words.split()))
        if "update" in only:
            found.append(run(tool, ["update"], "-update"))
        if "many" in only:
            # With four that it needs.
            found.append(run(tool, ["install", "cava"]))
            found.append(run(tool, ["uninstall", "cava"]))
        if "source" in only:
            # Homebrew builds nothing in a prefix below /private/tmp.
            found.append(run(tool, ["install", "--build-from-source", "tree"]))
            run(tool, ["uninstall", "tree"])
        if "install" in only:
            found.append(run(tool, ["install", "jq"]))
            found.append(run(tool, ["uninstall", "jq"]))
        if "cask" in only:
            # One comes as a zip file, the other as a disk image.
            for cask in ("sloth", "hex-fiend"):
                found.append(run(tool, ["install", "--cask", cask]))
                found.append(run(tool, ["uninstall", "--cask", cask]))
        # The first turn only fills caches.
        if turn > 0:
            samples += found
if "install" in only:
    run("brew", ["install", "jq"])


def at(values, share):
    values = sorted(values)
    return values[min(len(values) - 1, round(share * (len(values) - 1)))]


print(f"{'command':28}{'tool':9}{'median s':>9}{'p95 s':>8}{'min s':>8}{'CPU s':>8}{'peak MB':>9}  n")
for command in dict.fromkeys(sample["command"] for sample in samples):
    for tool in tools:
        mine = [s for s in samples if s["command"] == command and s["tool"] == tool]
        wall = [s["seconds"] for s in mine]
        print(f"{command:28}{tool:9}{at(wall, .5):9.3f}{at(wall, .95):8.3f}{min(wall):8.3f}{at([s['cpu'] for s in mine], .5):8.3f}"
              f"{max(s['peak_mb'] for s in mine):9.0f}  {len(mine)}")
version = subprocess.run([f"{lab}/prefix/bin/brew", "--version"], env=environment(""), capture_output=True, text=True).stdout.strip()
json.dump({"homebrew": version, "macos": platform.mac_ver()[0], "cpu": subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip(),
           "samples": samples}, open(options.out, "w"), indent=1)
