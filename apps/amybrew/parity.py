#!/usr/bin/env python3
"""Runs commands with brew and with AmyBrew and compares output, errors and status, through a pipe. In a terminal AmyBrew has a look
of its own, see screens.py.

parity.py LAB AMYBREW [words of one command]
"""
import concurrent.futures, datetime, glob, hashlib, json, os, re, subprocess, sys

lab, amybrew = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
PREFIX = prefix = os.environ.get("LAB_PREFIX", f"{lab}/prefix")
assert PREFIX.startswith(("/private/tmp/", "/private/var/")) or os.environ.get("GITHUB_ACTIONS") == "true", "this is no disposable Homebrew"
ENVIRONMENT = {
    "HOME": f"{lab}/home", "USER": os.environ["USER"], "PATH": f"{prefix}/bin:/usr/bin:/bin:/usr/sbin:/sbin", "TERM": "xterm-256color",
    "LANG": "en_US.UTF-8", "HOMEBREW_CACHE": f"{lab}/cache", "HOMEBREW_LOGS": f"{lab}/logs", "HOMEBREW_TEMP": f"{lab}/tmp",
    "HOMEBREW_NO_ANALYTICS": "1", "HOMEBREW_NO_AUTO_UPDATE": "1", "HOMEBREW_NO_INSTALL_CLEANUP": "1", "AMYBREW_PREFIX": prefix, "HOMEBREW_BROWSER": "/bin/echo",
    # Otherwise brew updates itself before it looks into the list of programs.
    "HOMEBREW_API_AUTO_UPDATE_SECS": "100000000",
}
subprocess.run([amybrew, "which-formula", "rg"], env=ENVIRONMENT, capture_output=True)

# Without this folder, `brew list --versions --cask` ends with an error of Ruby.
os.makedirs(f"{PREFIX}/Caskroom", exist_ok=True)

# What package managers and an older state of Homebrew leave in the cache.
for name in ("cargo_cache/registry/a.crate", "npm_cache/b.tgz", "api-source/Homebrew/homebrew-core/0/Formula/j/jq.rb", "api-source/Homebrew/homebrew-core/0/Patches/a.patch"):
    os.makedirs(os.path.dirname(f"{lab}/cache/{name}"), exist_ok=True)
    open(f"{lab}/cache/{name}", "w").write("a" * 5000)

QUERIES = """
info --analytics --category=os-version
info --analytics --days 90 --category build-error
info --analytics --category=cask-install --days=365
info --analytics nothinglikethis
info --analytics --days=31
info --analytics --category=cask-install jq
info --analytics --category=nothing
info --sizes
info --sizes jq hex-fiend
info --sizes --cask
info --github jq hex-fiend
info --days=30 jq
search --open jq
search --debian jq
search --fedora a b
search --desc --pull-request jq
options --command=install
options --eval-all
tap --eval-all
info --fetch-manifest jq
list --installed-as-dependency
search --eval-all jq
uses --eval-all jq
deps --eval-all
list --full-name
list --full-name --formula
list --full-name jq
list --full-name --versions
list --multiple
list --multiple jq
list --multiple --cask
list --cask --installed-on-request
list --pinned jq
list --pinned nothinglikethis
list --installed-on-request jq
list --full-name --installed-on-request
list --poured-from-bottle -r
list --poured-from-bottle -t
--prefix --unbrewed
--prefix --unbrewed jq
--prefix --unbrewed --installed
--prefix --installed
missing --hide=oniguruma
missing --hide oniguruma,lua jq
cleanup --prune-prefix --dry-run
doctor check_homebrew_prefix check_missing_deps check_user_path_1 check_user_path_2 check_user_path_3 check_deprecated_disabled check_deleted_formula check_brew_path
doctor --json check_homebrew_prefix check_for_unlinked_but_not_keg_only check_for_broken_symlinks check_untrusted_taps
doctor check_access_directories check_tmpdir check_xcode_up_to_date check_clt_up_to_date check_for_stray_dylibs check_for_stray_headers check_for_iconv check_for_gettext
doctor check_nothing
link --HEAD jq
trust --command
outdated --vulnerable
outdated --severity=high
outdated --vulnerable --cask
upgrade --vulnerable --severity=worst
vulns
vulns --list-skipped --json jq lua zip
vulns --no-ignore-patches libssh2 jq
vulns --fix-type=patch --max-summary=20 libssh2
vulns --fix-available --no-fix-available
vulns nothing-of-this-name
verify
verify nothing-of-this-name
version-install
version-install jq
extract
extract jq
create
create --go --rust https://example.com/a-1.0.tar.gz
create --cask --HEAD https://example.com/a-1.0.tar.gz
--env
--env jq lua
--env --plain sqlite
--env --shell=fish jq
--env --shell=tcsh
sh -c exit
unpack --git --patch lua
unpack nothing-of-this-name
upgrade --ask
which-formula rg convert
which-formula nothinglikethisatall
exec jq --version
exec --formulae=jq -- jq --version
exec nothinglikethisatall
exec --formulae=jq --deny-network jq
source jq wget
docs
options jq
linkage jq
linkage --reverse jq
linkage --test --strict jq
linkage --test sqlite
linkage lua
linkage nothinglikethisatall
command nothinglikethisatall
completions
alias
unalias nothing
tap-info nothing/there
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
deps --annotate --include-build --include-test abseil
deps --include-test abseil
deps --include-requirements --include-build --annotate --union sourcekitten swiftlint
deps --tree --prune --annotate --include-requirements swiftlint wget
deps --graph --dot --include-build wget
deps --graph jq
deps --HEAD --include-build jq hello
deps --tree --HEAD ballerburg
deps --include-implicit --direct megatools crun --union
deps --os=linux --arch=intel wget --include-build
deps --os sequoia wget
deps --installed --include-requirements --direct
deps --direct --full-name --cask restic-browser
deps --include-requirements --direct --cask agentiloop-agent aptible --union
deps --tree --graph jq
deps --prune jq
deps --installed --missing jq
deps --formula --cask jq
deps --os=all jq
deps --arch=foo jq
deps --missing --include-requirements swiftlint
deps --skip-recommended jq
uses --include-implicit lzip
uses --include-build --installed readline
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
info --json=v2 jq hex-fiend gcc
info --json postgresql@18
info --json=v2 --installed
info --json=v2 --cask libreoffice-language-pack touchosc-editor calhash
info --json=v1 --cask sloth
info --json=v3 jq
info --json=v2 nothing-like-this
info abook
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
cleanup --dry-run -s
cleanup --dry-run --prune=0
cleanup --dry-run --prune=all jq
cleanup --dry-run jq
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
--prefix jq python3 lua5
--prefix --installed jq
--prefix --installed wget
--caskroom
--caskroom sloth hex-fiend
--repository
--repository homebrew/core
--cache
--cache jq lua
--cache --cask sloth firefox zoom
--cache noti
--cache nothing
--cache -s jq lua
--cache --HEAD jq sl
--cache --HEAD wget --formula
--cache --os=linux --arch=arm jq
--cache --os=all --arch=all jq
--cache --os=nothing jq
--cache -s --force-bottle jq
--cache --bottle-tag=arm64_golden_gate --os=linux jq
--taps
tap
formulae
casks
shellenv bash
shellenv zsh
shellenv fish
shellenv tcsh
shellenv pwsh
list --versions python3 jq nothing
list --installed-on-request
list --no-installed-on-request
list --poured-from-bottle --installed-on-request
search
search --formula --cask jq
search /^jq/
search /(?i)^FIRE/
search /a(/
search --desc json processor
search "quoted
desc -s json
desc -n jq
desc -d /^Lightweight.*JSON/
desc -n --cask fire
desc nothing
info lua5
fetch jq
fetch jq lua
fetch --cask sloth
fetch -s tree
fetch -s --HEAD sl
fetch -s --force-bottle jq
fetch --cask --HEAD sloth
fetch --all-platforms --os=linux jq
home jq
home --cask sloth
home
""".strip().splitlines()


def piped(program, words):
    done = subprocess.run([program, *words], env=ENVIRONMENT, capture_output=True, stdin=subprocess.DEVNULL, timeout=120)
    return done.returncode, done.stdout.decode(), done.stderr.decode()


def reference(line):
    """What brew says. For the same command and the same state it is only asked once, unless FRESH=1."""
    path = f"{lab}/reference/{hashlib.sha256(repr((line, 'piped', STATE)).encode()).hexdigest()}.json"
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


def words(errors):
    return sorted(set(errors.split("\n"))) if "✔︎" in errors else errors


def check(line):
    status, out, errors = piped(amybrew, line.split())
    theirs = reference(line)
    # For a wrong use brew prints its help first.
    if "Error: Invalid usage: " in theirs[2]:
        theirs = (theirs[0], "", "Error: " + theirs[2].split("Error: Invalid usage: ")[1])
    # Said once in each Homebrew.
    theirs = (theirs[0], theirs[1], re.sub(r"Warning: [a-z-]+ is a developer command.*?brew developer off\n\n", "", theirs[2], flags=re.S))
    # brew says this only for files that it does not have yet.
    theirs = (theirs[0], re.sub(r"==> Downloading https://raw\.githubusercontent\.com/Homebrew/.*\n", "", theirs[1]), theirs[2])
    theirs = (theirs[0], theirs[1], re.sub(r"Please do not file Homebrew issues.*?discussions\n", "", theirs[2], flags=re.S))
    # Brew notes this time in UTC, and then reads it as if it were local.
    theirs = (theirs[0], re.sub(r"Please do not file Homebrew issues.*?discussions\n", "", theirs[1], flags=re.S), theirs[2])
    out, said = [re.sub(r'"installed_time": \d+', "", text) for text in (out, theirs[1])]
    if line.startswith("--env"):
        # Each has tools of its own, and AmyBrew says which of them it is.
        out = re.sub(r"(export |set -gx |setenv )?AMYBREW_.*\n", "", out).replace(f"{lab}/cache/amybrew/tools", "TOOLS")
        shims = f"{prefix}/Library/Homebrew/shims/mac/super"
        said = re.sub(r"(HOMEBREW_GIT\W+)/.*?/git\b", r"\1/usr/bin/git", said.replace(f"{shims}/bin", "TOOLS").replace(f"{shims}:", ""))
    # In the order in which the disk has them.
    if line.startswith("cleanup"):
        out, said = ["\n".join(sorted(text.split("\n"))) for text in (out, said)]
    theirs = (theirs[0], said, theirs[2])
    # An old name, which brew only shows if it asks for all.
    theirs = (theirs[0], theirs[1].replace(" openssl openssl@4 ", " openssl@4 "), theirs[2])
    # In the order in which the downloads end.
    if words(errors) == words(theirs[2]):
        errors = theirs[2]
    return line, (status, out, errors) == theirs, (status, out, errors), theirs


def tree():
    found = subprocess.run(["find", prefix, "-path", f"{prefix}/Library", "-prune", "-o", "-path", f"{prefix}/.git", "-prune", "-o", "-print0", "-type", "l"], capture_output=True).stdout
    return {path: (os.lstat(path).st_mtime_ns, os.lstat(path).st_ino) for path in found.decode().split("\0") if path and os.path.lexists(path)}


if __name__ == "__main__":
    lines = [" ".join(sys.argv[3:])] if len(sys.argv) > 3 else QUERIES
    before = tree()
    STATE = [str(datetime.date.today()), sorted(before.items()), [os.stat(path).st_mtime_ns for path in glob.glob(f"{lab}/cache/api/internal/*.jws.json")], sorted(os.listdir(f"{lab}/cache/downloads")), open(f"{prefix}/.git/HEAD").read()]
    wrong = 0
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        for line, same, mine, theirs in pool.map(check, lines):
            print(f"{'same     ' if same else 'DIFFERENT'} {line}") if not same or "VERBOSE" in os.environ else None
            if not same:
                wrong += 1
                for name, a, b in zip(("status", "out", "errors"), mine, theirs):
                    if a != b:
                        a, b = differing(a, b)
                        print(f"    {name}: amybrew {a}\n    {name}: brew    {b}")
    after = tree()
    # Whoever takes a lock makes a file there, and brew takes it away again.
    changed = {path for path in before.keys() | after.keys() if before.get(path) != after.get(path) and not path.startswith(f"{prefix}/var/homebrew/locks")}
    print(f"{wrong} different, {len(changed)} changed files {sorted(changed)[:5]}")
    sys.exit(wrong != 0 or bool(changed))
