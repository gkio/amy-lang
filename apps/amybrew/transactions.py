#!/usr/bin/env python3
"""Does the same transaction with brew and with AmyBrew, each from the same state of a disposable Homebrew, and compares what they
say and every file that they leave.

    transactions.py LAB AMYBREW [start of a name ...]

It works in copies of LAB, LAB-1 and LAB-2, at the same time. LAB has `prefix`, `cache`, and `brew-lab`, which runs its first argument's program with an environment of its own. Never a real
Homebrew: everything that is installed there is replaced."""
import hashlib, json, os, re, shutil, stat, subprocess, sys, tempfile

AT_ONCE = 2
LAB, AMYBREW, WANTED = os.path.realpath(sys.argv[1]), os.path.realpath(sys.argv[2]), sys.argv[3:]
PREFIX, CACHE = f"{LAB}/prefix", f"{LAB}/cache"
FOLDERS = ["Cellar", "Caskroom", "Frameworks", "bin", "etc", "include", "lib", "opt", "sbin", "share", "var"]
APPS = f"{LAB}/home/Applications"
assert LAB.startswith(("/private/tmp/", "/private/var/")), "this is no disposable Homebrew"

# name: what brew does before, and then what both do
CASES = {
    "uninstall": (["install jq"], ["uninstall jq"]),
    "uninstall, dry": (["install jq"], ["uninstall --dry-run jq"]),
    "uninstall, dependency was asked for": (["install oniguruma", "install jq"], ["uninstall jq"]),
    "uninstall, still needed": (["install jq"], ["uninstall oniguruma"]),
    "uninstall both": (["install jq"], ["uninstall jq oniguruma"]),
    "uninstall, nothing there": ([], ["uninstall jq"]),
    "install": ([], ["install jq"]),
    "install, dependency is there": (["install oniguruma"], ["install jq"]),
    "install, already there": (["install jq"], ["install jq"]),
    "install and uninstall": ([], ["install jq", "uninstall jq"]),
}


WANTED = [name for name in CASES if not WANTED or name in WANTED or "ALONE" not in os.environ and any(name.startswith(part) for part in WANTED)]


def share():
    """Starts this program once for each copy, with some of the cases."""
    running = []
    for i in range(min(AT_ONCE, len(WANTED))):
        copy = f"{LAB}-{i + 1}"
        if not os.path.isdir(copy):
            subprocess.run(["/bin/cp", "-cRp", LAB, copy], check=True)
            script = open(f"{copy}/brew-lab").read().replace(f"L={LAB}\n", f"L={copy}\n")
            open(f"{copy}/brew-lab", "w").write(script)
        running.append(subprocess.Popen([sys.executable, __file__, copy, AMYBREW, *WANTED[i::AT_ONCE]], env=dict(os.environ, ALONE="1")))
    sys.exit(max(child.wait() for child in running))


def run(program, command):
    env = dict(os.environ, LAB_BIN=program, LAB_ENV=f"AMYBREW_PREFIX={PREFIX} AMYBREW_EXPLAIN=1")
    done = subprocess.run([f"{LAB}/brew-lab", *command.split()], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL, timeout=60)
    return done.returncode, done.stdout, done.stderr


def clone(source, target):
    subprocess.run(["/bin/cp", "-cRp", source, target], check=True)


class State:
    """What is installed, as copies that share their blocks with the original."""

    def __init__(self):
        self.folder = tempfile.mkdtemp(prefix="state-", dir=LAB)
        for name in FOLDERS:
            if os.path.lexists(f"{PREFIX}/{name}"):
                clone(f"{PREFIX}/{name}", f"{self.folder}/{name}")
        for name in ("linkage.json",):
            if os.path.exists(f"{CACHE}/{name}"):
                shutil.copy2(f"{CACHE}/{name}", f"{self.folder}/{name}")

    def restore(self):
        for name in FOLDERS:
            remove(f"{PREFIX}/{name}")
            if os.path.lexists(f"{self.folder}/{name}"):
                clone(f"{self.folder}/{name}", f"{PREFIX}/{name}")
        remove(f"{CACHE}/linkage.json")
        if os.path.exists(f"{self.folder}/linkage.json"):
            shutil.copy2(f"{self.folder}/linkage.json", f"{CACHE}/linkage.json")

    def drop(self):
        remove(self.folder)


def remove(path):
    if os.path.lexists(path):
        subprocess.run(["/bin/chmod", "-R", "u+w", path], capture_output=True)
        subprocess.run(["/bin/rm", "-rf", path], check=True)


def content(path):
    """The bytes without what differs each time, or by who signed them."""
    data = open(path, "rb").read()
    if data[:4] == b"\xcf\xfa\xed\xfe":
        check = subprocess.run(["/usr/bin/codesign", "--verify", "--strict", path], capture_output=True, text=True)
        with tempfile.NamedTemporaryFile() as copy:
            copy.write(data)
            copy.flush()
            subprocess.run(["/usr/bin/codesign", "--remove-signature", copy.name], capture_output=True)
            return hashlib.sha256(open(copy.name, "rb").read()).hexdigest() + (" signed" if check.returncode == 0 else check.stderr)
    text = data.decode("utf-8", "replace")
    if path.endswith("INSTALL_RECEIPT.json"):
        return re.sub(r'"(time|uninstall_time)": \d+', r'"\1": 0', text)
    if path.endswith("sbom.spdx.json"):
        return re.sub(r'"created": "[^"]*"', '"created": ""', text)
    return hashlib.sha256(data).hexdigest()


def tree():
    found = {}
    for root in [f"{PREFIX}/{name}" for name in FOLDERS] + [APPS]:
        for folder, folders, files in os.walk(root):
            for name in [""] + folders + files:
                path = os.path.join(folder, name).rstrip("/")
                info = os.lstat(path)
                # Lock files stay, and which ones there are says nothing. `tmp` is only for the work itself.
                if "/var/homebrew/locks" in path or "/var/homebrew/tmp" in path or name == ".DS_Store":
                    continue
                if stat.S_ISLNK(info.st_mode):
                    found[path] = "link " + os.readlink(path)
                elif stat.S_ISDIR(info.st_mode):
                    found[path] = "folder %o" % stat.S_IMODE(info.st_mode)
                else:
                    found[path] = "file %o %s" % (stat.S_IMODE(info.st_mode), content(path))
    if os.path.exists(f"{CACHE}/linkage.json"):
        for keg, libraries in json.load(open(f"{CACHE}/linkage.json")).items():
            # AmyBrew leaves this to brew, which adds what is missing. Nothing may be there for a keg that is gone.
            found["libraries " + keg] = "there" if os.path.isdir(keg) else "wrong"
    return found


def told(text):
    """Without what brew says about the place of this Homebrew, and without its progress."""
    text = re.sub(r"Warning: Your Homebrew's prefix is not /opt/homebrew\..*?default prefix\.\n\n?", "", text, flags=re.S)
    text = re.sub(r"\nThis is a Tier 3 configuration:.*?discussions\n", "", text, flags=re.S)
    text = re.sub(r"\x1b\[[0-9;]*m", "", text)
    # In the order in which the downloads end, so it is by chance.
    return re.sub(r"(✔︎ [^\n]*\n)+", lambda lines: "".join(sorted(lines[0].splitlines(True))), text)


if "ALONE" not in os.environ:
    share()
failed = 0
for name in WANTED:
    before, commands = CASES[name]
    for package in ("jq", "oniguruma"):
        run(f"{PREFIX}/bin/brew", f"uninstall --force --ignore-dependencies {package}")
    for command in before:
        status, _, errors = run(f"{PREFIX}/bin/brew", command)
        assert status == 0, errors
    state = State()
    try:
        theirs = [run(f"{PREFIX}/bin/brew", command) for command in commands]
        their_tree = tree()
        state.restore()
        ours = [run(AMYBREW, command) for command in commands]
        our_tree = tree()
    finally:
        state.restore()
        state.drop()
    wrong = []
    alone = all("done without brew" in errors for _, _, errors in ours)
    for command, a, b in zip(commands, theirs, ours):
        ours_told = re.sub(r"amybrew: [^\n]*\n", "", told(b[2]))
        for what, x, y in (("status", a[0], b[0]), ("output", told(a[1]), told(b[1])), ("errors", told(a[2]), ours_told)):
            if x != y:
                wrong.append(f"{command}: {what}\n    brew:    {x!r}\n    amybrew: {y!r}")
    for path in sorted(their_tree.keys() | our_tree.keys()):
        a, b = their_tree.get(path), our_tree.get(path)
        if a != b and not (path.startswith("libraries ") and "wrong" not in (a, b)):
            wrong.append(f"{path.replace(LAB, '')}\n    brew:    {str(a)[:1500]}\n    amybrew: {str(b)[:1500]}")
    left = "" if alone else "  (left to brew: " + "; ".join(re.findall(r"left to brew: ([^\n]*)", "".join(o[2] for o in ours))) + ")"
    print("\n  ".join([f"{'ok  ' if not wrong else 'DIFF'} {name}{left}  {len(our_tree)} paths"] + wrong[:12]), flush=True)
    failed += bool(wrong)
sys.exit(failed > 0)
