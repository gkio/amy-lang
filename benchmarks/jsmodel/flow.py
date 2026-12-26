"""Compares the ways through functions with those that ESLint expects in its own tests: flow.py ARROWS [FOLDER]
ARROWS is the built `arrows.amy`. FOLDER is `tests/fixtures/code-path-analysis` of ESLint; without it, its tests are downloaded for this run."""
import pathlib
import re
import subprocess
import sys
import tempfile

COMMIT = "1f911d79da7333141dcb4cc2ab6cd57da2aa9a11"
FIXTURES = "tests/fixtures/code-path-analysis"


def fetch(folder):
    git = ["git", "-C", folder]
    subprocess.run(git + ["init", "-q"], check=True)
    subprocess.run(git + ["sparse-checkout", "set", "--no-cone", f"/{FIXTURES}/"], check=True)
    subprocess.run(git + ["fetch", "-q", "--depth", "1", "--filter=blob:none", "https://github.com/eslint/eslint", COMMIT], check=True)
    subprocess.run(git + ["checkout", "-q", "FETCH_HEAD"], check=True)
    return pathlib.Path(folder) / FIXTURES


def main():
    with tempfile.TemporaryDirectory() as temporary:
        folder = pathlib.Path(sys.argv[2]) if len(sys.argv) > 2 else fetch(temporary)
        files = sorted(folder.glob("*.js"))
        # As in ESLint's test: a module only where the file needs one.
        goals = ["module" if re.search(r"^(import|export|\s*await)\b", file.read_text(), re.M) else "script" for file in files]
        names = pathlib.Path(temporary) / "list"
        names.write_text("".join(f"{file}\t{goal}\n" for file, goal in zip(files, goals)))
        out = subprocess.run([sys.argv[1], str(names)], capture_output=True, text=True, check=True).stdout
    have = {part.split("\n", 1)[0]: part.split("\n")[1:-1] for part in out.split("F\t")[1:]}
    same = paths = 0
    for file in files:
        want = [re.sub(r"\s+", "", each) for each in re.findall(r"/\*expected\s+((?:.|[\r\n])+?)\s*\*/", file.read_text())]
        paths += len(want)
        if have[str(file)] == want:
            same += 1
            continue
        print(file.name)
        for i in range(max(len(want), len(have[str(file)]))):
            theirs, ours = (each[i] if i < len(each) else "nothing" for each in (want, have[str(file)]))
            if theirs != ours:
                print(f"  want {theirs}\n  have {ours}")
    print(f"{same} of {len(files)} files with {paths} pieces of code are the same")
    sys.exit(same != len(files))


if __name__ == "__main__":
    main()
