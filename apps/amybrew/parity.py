#!/usr/bin/env python3
"""Runs commands with brew and with AmyBrew and compares output, errors and status, through a pipe. In a terminal AmyBrew has a look
of its own, see screens.py.

parity.py LAB AMYBREW [words of one command]
"""
import concurrent.futures, datetime, glob, hashlib, json, os, subprocess, sys

lab, amybrew = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
PREFIX = prefix = os.environ.get("LAB_PREFIX", f"{lab}/prefix")
assert PREFIX.startswith(("/private/tmp/", "/private/var/")) or os.environ.get("GITHUB_ACTIONS") == "true", "this is no disposable Homebrew"
ENVIRONMENT = {
    "HOME": f"{lab}/home", "USER": os.environ["USER"], "PATH": f"{prefix}/bin:/usr/bin:/bin:/usr/sbin:/sbin", "TERM": "xterm-256color",
    "LANG": "en_US.UTF-8", "HOMEBREW_CACHE": f"{lab}/cache", "HOMEBREW_LOGS": f"{lab}/logs", "HOMEBREW_TEMP": f"{lab}/tmp",
    "HOMEBREW_NO_ANALYTICS": "1", "HOMEBREW_NO_AUTO_UPDATE": "1", "HOMEBREW_NO_INSTALL_CLEANUP": "1", "AMYBREW_PREFIX": prefix, "AMYBREW_EXPLAIN": "1",
}

QUERIES = """
--prefix
--prefix jq
--prefix wget
--prefix python3
--prefix nothing-like-this
--cellar
--cellar jq
--cellar jq oniguruma
list --versions
list --versions jq
list --versions oniguruma jq
list --versions nothing
list --versions --formula
list --versions --cask
list --versions --json
list --versions --json --formula
list
search wget
search jq
search jqq
search node
search python@3
search firefox
search --formula fire
search --cask fire
search visual studio
search nothinglikethisatall
search openssl
search postgresql
search wgte
search c++
search /^jq$/
search libva
search Git
search python
search lib
search a
search gcc
search llvm@
search mysql
search imagemagik
search chrome
search --cask chrmoe
search rust
search
deps jq
deps
deps --installed
deps --tree jq
deps --tree --installed
deps wget
deps -n ffmpeg
deps --direct ffmpeg
deps --include-build jq
deps --union jq sqlite
deps jq sqlite
deps --for-each jq wget
deps --missing wget
deps --tree wget
deps --cask sloth
deps nothing-like-this
uses oniguruma
uses --installed oniguruma
uses --recursive oniguruma
uses --installed --recursive readline
uses --include-build jq
uses nothing-like-this
leaves
leaves -r
leaves -p
missing
missing jq
desc jq
desc jq wget sloth
desc --cask hex-fiend
desc nothing-like-this
info
info jq
info jq sqlite
info wget
info python@3.14
info oniguruma
info ffmpeg
info hex-fiend
info sloth
info --cask firefox
info openssl
info mysql
info postgresql@18
info gcc
info llvm
info node
info nothing-like-this
cleanup --dry-run
autoremove --dry-run
unlink --dry-run jq
link --dry-run sqlite
link sqlite
list
list -1
list jq
list jq lua
list hex-fiend
list --cask
list --formula
list --pinned
list nothing-like-this
list wget
outdated
outdated --verbose
outdated --json
outdated --json=v2 jq
outdated jq
outdated --cask
""".strip().splitlines()


def piped(program, words):
    done = subprocess.run([program, *words], env=ENVIRONMENT, capture_output=True, stdin=subprocess.DEVNULL, timeout=120)
    return done.returncode, done.stdout.decode(), done.stderr.decode()


def reference(line):
    """What brew says. For the same command and the same state it is only asked once, unless FRESH=1."""
    path = f"{lab}/reference/{hashlib.sha256(repr((line, "piped", STATE)).encode()).hexdigest()}.json"
    if os.path.exists(path) and "FRESH" not in os.environ:
        return tuple(json.load(open(path)))
    found = piped(f"{prefix}/bin/brew", line.split())
    os.makedirs(f"{lab}/reference", exist_ok=True)
    json.dump(found, open(path, "w"))
    return found


def differing(a, b):
    """The place where two texts part."""
    a, b = str(a), str(b)
    at = max(0, next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b))) - 60)
    return repr(a[at:at + 200]), repr(b[at:at + 200])


def check(line):
    status, out, errors = piped(amybrew, line.split())
    first, _, rest = errors.partition("\n")
    native = first == "amybrew: done without brew"
    reason = first.removeprefix("amybrew: left to brew: ")
    theirs = reference(line)
    same = (status, out, rest) == theirs
    return line, native, reason, same, (status, out, rest), theirs


def tree():
    found = subprocess.run(["find", prefix, "-path", f"{prefix}/Library", "-prune", "-o", "-path", f"{prefix}/.git", "-prune", "-o", "-print0", "-type", "l"], capture_output=True).stdout
    return {path: (os.lstat(path).st_mtime_ns, os.lstat(path).st_ino) for path in found.decode().split("\0") if path and os.path.lexists(path)}


if __name__ == "__main__":
    lines = [" ".join(sys.argv[3:])] if len(sys.argv) > 3 else QUERIES
    before = tree()
    STATE = [str(datetime.date.today()), sorted(before.items()), [os.stat(path).st_mtime_ns for path in glob.glob(f"{lab}/cache/api/internal/*.jws.json")], open(f"{prefix}/.git/HEAD").read()]
    wrong = 0
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        for line, native, reason, same, mine, theirs in pool.map(check, lines):
            print(f"{'same     ' if same else 'DIFFERENT'} {'native' if native else 'brew  '} {line}{'' if native else f'   ({reason})'}") if not same or not native or "VERBOSE" in os.environ else None
            if not same:
                wrong += 1
                for name, a, b in zip(("status", "out", "errors"), mine, theirs):
                    if a != b:
                        a, b = differing(a, b)
                        print(f"    {name}: amybrew {a}\n    {name}: brew    {b}")
    changed = {path for path in before.keys() | tree().keys() if before.get(path) != tree().get(path)} if before != tree() else set()
    print(f"{wrong} different, {len(changed)} changed files {sorted(changed)[:5]}")
    sys.exit(wrong != 0 or bool(changed))
