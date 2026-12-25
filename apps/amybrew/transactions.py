#!/usr/bin/env python3
"""Does the same transaction with brew and with AmyBrew, each from the same state of a disposable Homebrew, and compares what they
say and every file that they leave.

    transactions.py LAB AMYBREW [start of a name ...]

It works in copies of LAB, LAB-1 to LAB-3, at the same time. `lab.sh` makes LAB. Never a real Homebrew: everything that is installed
there is replaced. On a computer that is thrown away, `ALONE=1 LAB_PREFIX=/opt/homebrew` takes that one."""
import difflib, hashlib, json, os, re, shutil, stat, subprocess, sys, tempfile

AT_ONCE = 3
LAB, AMYBREW, WANTED = os.path.realpath(sys.argv[1]), os.path.realpath(sys.argv[2]), sys.argv[3:]
PREFIX, CACHE = os.environ.get("LAB_PREFIX", f"{LAB}/prefix"), f"{LAB}/cache"
FOLDERS = ["Cellar", "Caskroom", "Frameworks", "bin", "etc", "include", "lib", "opt", "sbin", "share", "var"]
# Where casks put things outside of the prefix. `brew-lab` has to say so with HOMEBREW_CASK_OPTS.
OUTSIDE = [f"{LAB}/apps", f"{LAB}/home/Library/Fonts"]
assert LAB.startswith(("/private/tmp/", "/private/var/"))
assert PREFIX.startswith(("/private/tmp/", "/private/var/")) or os.environ.get("GITHUB_ACTIONS") == "true", "this is no disposable Homebrew"

# name: what brew does before, and then what both do
CASES = {
    "uninstall": (["install jq"], ["uninstall jq"]),
    "uninstall, dry": (["install jq"], ["uninstall --dry-run jq"]),
    "uninstall, dependency was asked for": (["install oniguruma", "install jq"], ["uninstall jq"]),
    "uninstall, still needed": (["install jq"], ["uninstall oniguruma"]),
    "uninstall both": (["install jq"], ["uninstall jq oniguruma"]),
    "uninstall, nothing there": ([], ["uninstall jq"]),
    "uninstall, although needed": (["install jq"], ["uninstall --ignore-dependencies oniguruma", "missing", "install jq", "install oniguruma"]),
    "uninstall, several versions": (["install lua", "OLD lua 5.3", "upgrade lua"], ["uninstall lua", "uninstall --force lua"]),
    "uninstall, all versions": (["install lua", "OLD lua 5.3", "upgrade lua"], ["uninstall --force lua nothing-like-this"]),
    "link and unlink": (["install jq"], ["unlink --dry-run jq", "unlink jq", "unlink jq", "link --dry-run jq", "link jq", "link jq"]),
    "link, keg-only": (["install sqlite"], ["link sqlite", "link --force sqlite", "unlink sqlite"]),
    "pin": (["install jq"], ["pin jq lua", "pin jq", "list --pinned --versions", "uninstall jq", "unpin jq", "unpin jq", "uninstall jq"]),
    "cleanup": (["install lua", "OLD lua 5.3", "upgrade lua"], ["cleanup --dry-run lua", "cleanup lua", "cleanup lua"]),
    "autoremove": (["install jq lua", "tab --no-installed-on-request jq"], ["autoremove --dry-run", "autoremove", "autoremove"]),
    "last steps again": (["install ca-certificates jq"], ["postinstall ca-certificates", "postinstall jq"]),
    "install": ([], ["install jq"]),
    "install, dependency is there": (["install oniguruma"], ["install jq"]),
    "install, already there": (["install jq"], ["install jq"]),
    "install and uninstall": ([], ["install jq", "uninstall jq"]),
    "install, several": ([], ["install jq lua"]),
    "install, keg-only": ([], ["install sqlite"]),
    "install, with last steps": ([], ["install ca-certificates"]),
    "install, there in an older version": (["install jq", "OLD jq 1.6"], ["install jq"]),
    "reinstall": (["install jq"], ["reinstall jq"]),
    "upgrade": (["install jq", "OLD jq 1.6"], ["upgrade jq"]),
    "upgrade, dry": (["install jq", "OLD jq 1.6"], ["upgrade --dry-run jq"]),
    "upgrade, everything": (["install jq lua", "OLD jq 1.6", "OLD lua 5.3"], ["outdated", "upgrade"]),
    "upgrade, dependency is too old": (["install jq", "OLD jq 1.6", "OLD oniguruma 6.8"], ["upgrade jq"]),
    # Brew loads jq too, says that it would upgrade it, and then finds out that there is no need to.
    "upgrade, something needs it (says otherwise)": (["install jq", "OLD jq 1.6", "OLD oniguruma 6.8"], ["upgrade oniguruma"]),
    "upgrade, nothing to do": (["install jq"], ["upgrade", "upgrade jq", "upgrade lua"]),
    "upgrade, pinned": (["install lua", "OLD lua 5.3", "pin lua"], ["upgrade lua", "upgrade"]),
    "cask, app in a zip": ([], ["install --cask sloth"]),
    "cask, app and program in an image": ([], ["install --cask hex-fiend"]),
    "cask, fonts": ([], ["install font-fira-code"]),
    "cask, already there": (["install --cask sloth"], ["install --cask sloth"]),
    "cask, uninstall": (["install --cask hex-fiend"], ["uninstall --cask hex-fiend"]),
    "cask, uninstall fonts": (["install --cask font-fira-code"], ["uninstall font-fira-code"]),
    "cask, installed here and removed by brew": ([], ["install --cask hex-fiend", "BREW uninstall --cask hex-fiend"]),
}
if PREFIX == "/opt/homebrew":
    # Eleven packages, and some of them only work there.
    CASES |= {
        "many, install": ([], ["install neovim"]),
        "many, uninstall": (["install neovim"], ["uninstall neovim"]),
        "many, upgrade": (["install neovim", "OLD neovim 0.9", "OLD libuv 1.1", "OLD gettext 0.20"], ["upgrade --dry-run", "upgrade"]),
        "service and settings": ([], ["install redis"]),
        "database": ([], ["install postgresql@18"]),
        "last steps, loaders and caches": ([], ["install gdk-pixbuf python@3.14"]),
        "last steps, php": ([], ["install php"]),
        "many, installed here and removed by brew": ([], ["install neovim", "BREW uninstall neovim"]),
        "many, checked by brew": ([], ["install neovim", "BREW linkage --test neovim", "BREW missing", "BREW list --versions"]),
    }


# What brew leaves differently for no reason that anybody could miss: an empty folder, and a second name that it forgets.
ALLOWED = {("uninstall, several versions", "/prefix/opt"), ("uninstall, all versions", "/prefix/opt"), ("link, keg-only", "/prefix/opt/sqlite3")}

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


def make_old(name, version):
    """Lets what is installed look like an older version."""
    rack = f"{PREFIX}/Cellar/{name}"
    [now] = os.listdir(rack)
    os.rename(f"{rack}/{now}", f"{rack}/{version}")
    for root in FOLDERS:
        for folder, folders, files in os.walk(f"{PREFIX}/{root}"):
            for link in [f"{folder}/{one}" for one in folders + files if os.path.islink(f"{folder}/{one}")]:
                target = os.readlink(link)
                if f"/{name}/{now}" in target:
                    os.unlink(link)
                    os.symlink(target.replace(f"/{name}/{now}", f"/{name}/{version}"), link)
    path = f"{rack}/{version}/INSTALL_RECEIPT.json"
    paper = json.load(open(path))
    paper["source"]["versions"]["stable"] = version
    json.dump(paper, open(path, "w"), indent=2)


def run(program, command):
    if command.startswith("OLD "):
        make_old(*command.split()[1:])
        return 0, "", ""
    if command.startswith("BREW "):
        program, command = f"{PREFIX}/bin/brew", command[5:]
    env = dict(os.environ, LAB_BIN=program, LAB_ENV=f"AMYBREW_PREFIX={PREFIX} AMYBREW_EXPLAIN=1")
    done = subprocess.run([f"{LAB}/brew-lab", *command.split()], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL, timeout=300)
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
        for i, path in enumerate(OUTSIDE):
            if os.path.lexists(path):
                clone(path, f"{self.folder}/outside-{i}")
        for name in ("linkage.json",):
            if os.path.exists(f"{CACHE}/{name}"):
                shutil.copy2(f"{CACHE}/{name}", f"{self.folder}/{name}")

    def restore(self):
        for name in FOLDERS:
            remove(f"{PREFIX}/{name}")
            if os.path.lexists(f"{self.folder}/{name}"):
                clone(f"{self.folder}/{name}", f"{PREFIX}/{name}")
        for i, path in enumerate(OUTSIDE):
            remove(path)
            if os.path.lexists(f"{self.folder}/outside-{i}"):
                clone(f"{self.folder}/outside-{i}", path)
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
    if "/var/postgresql@" in path:
        return "own"
    text = data.decode("utf-8", "replace")
    if path.endswith("INSTALL_RECEIPT.json"):
        return re.sub(r'"(time|uninstall_time)": \d+', r'"\1": 0', text)
    if path.endswith("sbom.spdx.json"):
        return re.sub(r'"created": "[^"]*"', '"created": ""', text)
    return hashlib.sha256(data).hexdigest()


def lines(text, other):
    """What only the first has, if there is more than one line."""
    if text is None or other is None or "\n" not in text:
        return str(text)[:400]
    return "\n             ".join(line[2:] for line in difflib.ndiff(other.split("\n"), text.split("\n")) if line[0] == "+")[:1500]


def marks(path):
    """The attributes of a file, without the ones that macOS gives each file, and without what is new each time."""
    lines = subprocess.run(["/usr/bin/xattr", "-lsx", path], capture_output=True, text=True).stdout.split("\n")
    names = sorted(line[:-1] for line in lines if line.endswith(":") and "provenance" not in line)
    flags = subprocess.run(["/usr/bin/xattr", "-ps", "com.apple.quarantine", path], capture_output=True, text=True).stdout.split(";")[0]
    return ",".join(names) + " " + flags


def tree():
    found = {}
    for root in [f"{PREFIX}/{name}" for name in FOLDERS] + OUTSIDE:
        for folder, folders, files in os.walk(root):
            for name in [""] + folders + files:
                path = os.path.join(folder, name).rstrip("/")
                info, real = os.lstat(path), path
                # Lock files stay, and which ones there are says nothing. `tmp` is only for the work itself.
                if "/var/homebrew/locks" in path or "/var/homebrew/tmp" in path or name == ".DS_Store":
                    continue
                path = re.sub(r"(/\.metadata/[^/]+)/\d{14}\.\d{3}", r"\1/TIME", path) if "/.metadata/" in path else path
                if stat.S_ISLNK(info.st_mode):
                    found[path] = "link " + os.readlink(path)
                elif stat.S_ISDIR(info.st_mode):
                    found[path] = "folder %o" % stat.S_IMODE(info.st_mode)
                else:
                    found[path] = "file %o %s" % (stat.S_IMODE(info.st_mode), content(real))
                if root in OUTSIDE or "/Caskroom" in path:
                    found[path] += " " + marks(real) + (f" group {info.st_gid}" if root == OUTSIDE[0] and path != root else "")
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
    # Only said by the first of the two, as the second one finds them in the cache.
    text = re.sub(r"==> Downloading bottle manifests\n|✔︎ Bottle Manifest [^\n]*\n", "", text)
    # Brew says this for some of the files that it has already.
    text = re.sub(r"==> Downloading [^\n]*\nAlready downloaded: [^\n]*\n", "", text)
    # Said once in each Homebrew, and with another sign at the end after 7.0.22.
    text = re.sub(r"Warning: linkage is a developer command.*?brew developer off\n\n", "", text, flags=re.S)
    text = re.sub(r"(was successfully installed)[!.]", r"\1.", text)
    # In the order in which the downloads end, or in which the disk names the folders, so it is by chance.
    return re.sub(r"(✔︎ [^\n]*\n)+|(Uninstalling [^\n]*\n)+", lambda lines: "".join(sorted(lines[0].splitlines(True))), text)


if "ALONE" not in os.environ:
    share()
failed = 0
for package in ("jq", "oniguruma"):
    if os.path.isdir(f"{PREFIX}/Cellar/{package}"):
        run(f"{PREFIX}/bin/brew", f"uninstall --force --ignore-dependencies {package}")
empty = State()
for name in WANTED:
    before, commands = CASES[name]
    empty.restore()
    for command in before:
        status, _, errors = run(f"{PREFIX}/bin/brew", command)
        assert status == 0, errors
    state = State()
    # So that both start from a copy.
    state.restore()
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
    alone = all("done without brew" in errors for command, (_, _, errors) in zip(commands, ours) if not command.startswith("BREW "))
    for command, a, b in zip(commands, theirs, ours):
        ours_told = re.sub(r"amybrew: [^\n]*\n", "", told(b[2]))
        for what, x, y in (("status", a[0], b[0]), ("output", told(a[1]), told(b[1])), ("errors", told(a[2]), ours_told)):
            if x != y and not (what != "status" and "says otherwise" in name):
                if what == "status":
                    wrong.append(f"{command}: status\n    brew:    {x}\n    amybrew: {y}")
                    continue
                lines_of = difflib.unified_diff(x.splitlines(), y.splitlines(), "brew", "amybrew", lineterm="", n=0)
                wrong.append(f"{command}: {what}\n    " + "\n    ".join(line for line in list(lines_of)[:60] if not line.startswith("@@")))
    for path in sorted(their_tree.keys() | our_tree.keys()):
        a, b = their_tree.get(path), our_tree.get(path)
        if a != b and not (path.startswith("libraries ") and "wrong" not in (a, b)) and (name, path.replace(LAB, "")) not in ALLOWED:
            wrong.append(f"{path.replace(LAB, '')}\n    brew:    {lines(a, b)}\n    amybrew: {lines(b, a)}")
    left = "" if alone else "  (left to brew: " + "; ".join(re.findall(r"left to brew: ([^\n]*)", "".join(o[2] for o in ours))) + ")"
    print("\n  ".join([f"{'ok  ' if not wrong else 'DIFF'} {name}{left}  {len(our_tree)} paths"] + wrong[:12]), flush=True)
    failed += bool(wrong)
empty.restore()
empty.drop()
sys.exit(failed > 0)
