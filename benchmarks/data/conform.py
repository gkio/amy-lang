"""Compares `apps/data` with the official tests: conform.py EVENTS YAML_SUITE JSON_SUITE
EVENTS is the built `events.amy`. The others are https://github.com/yaml/yaml-test-suite, branch `data`, and https://github.com/nst/JSONTestSuite."""
import json
import pathlib
import subprocess
import sys


def read(kind, paths):
    lines = subprocess.run([sys.argv[1], kind, *paths], capture_output=True, text=True, errors="replace")
    if lines.returncode != 0:
        sys.exit(f"{kind}: ended with {lines.returncode} {lines.stderr[:500]}")
    all, now = [], []
    for line in lines.stdout.split("\n"):
        if line.startswith("= "):
            all.append((now, line[2:]))
            now = []
        else:
            now.append(line)
    if len(all) != len(paths):
        sys.exit(f"{kind}: {len(all)} answers for {len(paths)} files")
    return all


def wanted(events):
    """The events without those of documents, which only say how they are marked."""
    return [line for line in events.read_text().split("\n") if line and line[:4] not in ("+STR", "-STR", "+DOC", "-DOC")]


folders = sorted(file.parent for file in pathlib.Path(sys.argv[2]).glob("**/in.yaml") if "tags" not in file.parts and "name" not in file.parts)
right = 0
for folder, (events, reason) in zip(folders, read("yaml", [folder / "in.yaml" for folder in folders])):
    name = folder.relative_to(sys.argv[2])
    if (folder / "error").exists():
        if reason:
            right += 1
        else:
            print(f"{name}: has to be refused: {(folder / '===').read_text().strip()}")
    elif reason or events != wanted(folder / "test.event"):
        print(f"{name}: {(folder / '===').read_text().strip()}: {reason}")
        for a, b in zip(events + [""] * 99, wanted(folder / "test.event")):
            if a != b and not reason:
                print(f"    {a!r} and not {b!r}")
                break
    else:
        right += 1
print(f"yaml-test-suite: {right} of {len(folders)}")

files = sorted(pathlib.Path(sys.argv[3]).glob("test_parsing/*.json"))
right = [file for file, (_, reason) in zip(files, read("json", files)) if file.name[0] == "i" or (file.name[0] == "n") == (reason != "")]
print(f"JSONTestSuite: {len(right)} of {len(files)}", *(file.name for file in files if file not in right))
