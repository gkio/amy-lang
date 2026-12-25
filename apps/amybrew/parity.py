#!/usr/bin/env python3
"""Runs commands with brew and with AmyBrew and compares output, errors and status, through a pipe and in a terminal.

parity.py LAB AMYBREW [words of one command]
"""
import concurrent.futures, select, datetime, fcntl, glob, hashlib, json, os, pty, re, struct, subprocess, sys, termios

lab, amybrew = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
prefix = f"{lab}/prefix"
if lab.startswith(("/opt/homebrew", "/usr/local")):
    sys.exit("this is a real Homebrew")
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
""".strip().splitlines()


def piped(program, words):
    done = subprocess.run([program, *words], env=ENVIRONMENT, capture_output=True, stdin=subprocess.DEVNULL, timeout=120)
    return done.returncode, done.stdout.decode(), done.stderr.decode()


def in_terminal(program, words):
    """Standard output and input are a terminal with 100 columns; errors go into a pipe, to compare them on their own."""
    controller, terminal = pty.openpty()
    fcntl.ioctl(terminal, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 100, 0, 0))
    child = subprocess.Popen([program, *words], env=ENVIRONMENT, stdin=terminal, stdout=terminal, stderr=subprocess.PIPE, start_new_session=True)
    with concurrent.futures.ThreadPoolExecutor(1) as pool:
        errors = pool.submit(child.stderr.read)
        out = b""
        # The terminal stays open here until all is read: macOS throws away what is left when the last program closes it.
        while True:
            over = child.poll() is not None
            piece = os.read(controller, 65536) if select.select([controller], [], [], 0 if over else 0.02)[0] else b""
            out += piece
            if over and not piece:
                break
        errors = errors.result()
    os.close(terminal)
    os.close(controller)
    return child.wait(), out.decode().replace("\r\r\n", "\n").replace("\r\n", "\n"), errors.decode()


def reference(line, how):
    """What brew says. For the same command and the same state it is only asked once, unless FRESH=1."""
    path = f"{lab}/reference/{hashlib.sha256(repr((line, how.__name__, STATE)).encode()).hexdigest()}.json"
    if os.path.exists(path) and "FRESH" not in os.environ:
        return tuple(json.load(open(path)))
    found = how(f"{prefix}/bin/brew", line.split())
    os.makedirs(f"{lab}/reference", exist_ok=True)
    json.dump(found, open(path, "w"))
    return found


def differing(a, b):
    """The place where two texts part."""
    a, b = str(a), str(b)
    at = max(0, next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b))) - 60)
    return repr(a[at:at + 200]), repr(b[at:at + 200])


def check(job):
    line, how = job
    words = line.split()
    status, out, errors = how(amybrew, words)
    first, _, rest = errors.partition("\n")
    native = first == "amybrew: done without brew"
    reason = first.removeprefix("amybrew: left to brew: ")
    theirs = reference(line, how)
    same = (status, out, rest) == theirs
    return line, how is in_terminal, native, reason, same, (status, out, rest), theirs


def tree():
    found = subprocess.run(["find", prefix, "-path", f"{prefix}/Library", "-prune", "-o", "-path", f"{prefix}/.git", "-prune", "-o", "-print0", "-type", "l"], capture_output=True).stdout
    return {path: (os.lstat(path).st_mtime_ns, os.lstat(path).st_ino) for path in found.decode().split("\0") if path and os.path.lexists(path)}


if __name__ == "__main__":
    lines = [" ".join(sys.argv[3:])] if len(sys.argv) > 3 else QUERIES
    before = tree()
    STATE = [str(datetime.date.today()), sorted(before.items()), [os.stat(path).st_mtime_ns for path in glob.glob(f"{lab}/cache/api/internal/*.jws.json")], open(f"{prefix}/.git/HEAD").read()]
    wrong = 0
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        for line, terminal, native, reason, same, mine, theirs in pool.map(check, [(line, how) for line in lines for how in (piped, in_terminal)]):
            print(f"{'same     ' if same else 'DIFFERENT'} {'native' if native else 'brew  '} {'terminal' if terminal else 'pipe    '} {line}{'' if native else f'   ({reason})'}") if not same or not native or "VERBOSE" in os.environ else None
            if not same:
                wrong += 1
                for name, a, b in zip(("status", "out", "errors"), mine, theirs):
                    if a != b:
                        a, b = differing(a, b)
                        print(f"    {name}: amybrew {a}\n    {name}: brew    {b}")
    changed = {path for path in before.keys() | tree().keys() if before.get(path) != tree().get(path)} if before != tree() else set()
    print(f"{wrong} different, {len(changed)} changed files {sorted(changed)[:5]}")
    sys.exit(wrong != 0 or bool(changed))
