#!/usr/bin/env python3
"""Does the same transaction with brew and with AmyBrew, each from the same state of a disposable Homebrew, and compares what they
say and every file that they leave.

    transactions.py LAB AMYBREW [start of a name ...]

It works in copies of LAB, LAB-1 to LAB-3, at the same time. `lab.sh` makes LAB. Never a real Homebrew: everything that is installed
there is replaced. On a computer that is thrown away, `ALONE=1 LAB_PREFIX=/opt/homebrew` takes that one.

`KILL=40` does not compare with brew: it kills AmyBrew 40 times in the first of the commands, each time a little later, and what the
next AmyBrew leaves has to be as before or as after it."""
import concurrent.futures, difflib, hashlib, json, os, re, shutil, stat, subprocess, sys, tempfile, time
import pretend

AT_ONCE = 3
LAB, AMYBREW, WANTED = os.path.realpath(sys.argv[1]), os.path.realpath(sys.argv[2]), sys.argv[3:]
PREFIX, CACHE = os.environ.get("LAB_PREFIX", f"{LAB}/prefix"), f"{LAB}/cache"
FOLDERS = ["Cellar", "Caskroom", "Frameworks", "bin", "etc", "include", "lib", "opt", "sbin", "share", "var"]
# Where casks put things outside of the prefix. `brew-lab` has to say so with HOMEBREW_CASK_OPTS.
TAPS = [f"{PREFIX}/Library/Taps", f"{LAB}/home/.homebrew"]
OUTSIDE = [f"{LAB}/apps"] + [f"{LAB}/home/Library/{name}" for name in ["Fonts", "Dictionaries", "Input Methods", "PreferencePanes", "QuickLook", "Screen Savers", "Services"]] + [f"{LAB}/home/Shops", f"{LAB}/home/.krew"] + TAPS
# Brew makes nothing from its source below /private/tmp, so that needs a LAB in `reports`, which Git leaves alone.
assert LAB.startswith(("/private/tmp/", "/private/var/")) or "/reports/lab" in LAB
assert PREFIX.startswith(LAB + "/") or os.environ.get("GITHUB_ACTIONS") == "true", "this is no disposable Homebrew"

# name: what brew does before, and then what both do
PLUGINS = "cursorcerer quickjson clocksaver symboliclinker ia-markdown-dictionary openvanilla"
CASES = {
    "uninstall": (["install jq"], ["uninstall jq"]),
    "two at the same time": ([], ["BOTH install jq | install lua", "BOTH uninstall jq | install sqlite"]),
    "two at the same time, one is brew": ([], ["MIXED install jq | install lua", "MIXED install --cask sloth | install sqlite", "MIXED uninstall lua | uninstall jq"]),
    "damaged downloads": ([], ["DAMAGE jq", "install jq", "DAMAGE sloth", "install --cask sloth"]),
    "half a download": ([], ["CUT jq", "install jq", "CUT sloth", "install --cask sloth"]),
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
    "upgrade, only holes": (["install jq tree", "OLD jq 1.6", "OLD tree 2.0"], ["outdated --vulnerable", "outdated --vulnerable --json", "upgrade --vulnerable --severity=critical", "outdated --vulnerable tree", "upgrade --vulnerable --yes", "outdated"]),
    "unpack": (["install jq"], ["unpack --destdir={PREFIX}/var/here lua tree", "unpack --destdir={PREFIX}/var/here --patch breseq", "unpack --destdir={PREFIX}/var/here jq",
                               "unpack --destdir={PREFIX}/var/here jq", "unpack --cask --destdir={PREFIX}/var/here sloth"]),
    "cleanup, once a month": (["install lua jq", "OLD lua 5.3"], ["TIDY install --dry-run sqlite", "TIDY install sqlite", "install tree"]),
    "cleanup": (["install lua", "OLD lua 5.3", "upgrade lua"], ["cleanup --dry-run lua", "cleanup lua", "cleanup lua"]),
    "autoremove": (["install jq lua", "tab --no-installed-on-request jq"], ["autoremove --dry-run", "autoremove", "autoremove"]),
    "last steps again": (["install ca-certificates jq"], ["postinstall ca-certificates", "postinstall jq"]),
    "install": ([], ["install jq"]),
    "install, dependency is there": (["install oniguruma"], ["install jq"]),
    "install, already there": (["install jq"], ["install jq"]),
    "install and uninstall": ([], ["install jq", "uninstall jq"]),
    "install, several": ([], ["install jq lua"]),
    "install, keg-only": ([], ["install sqlite"]),
    # Bottles that say more about themselves, with programs for two processors, and without their own names for libraries.
    "install, unusual bottles": ([], ["install aom", "install --dry-run jq aom xz"]),
    "install, with last steps": ([], ["install ca-certificates"]),
    "install, there in an older version": (["install jq", "OLD jq 1.6"], ["install jq"]),
    "reinstall": (["install jq"], ["reinstall jq"]),
    "flags, parts of an installation": ([], ["install --skip-link --skip-post-install --display-times jq", "link jq", "install --as-dependency sqlite", "install sqlite"]),
    "flags, only what it needs": ([], ["install --only-dependencies jq", "install --only-dependencies jq", "install --only-dependencies oniguruma", "autoremove"]),
    "flags, without what it needs": ([], ["install --ignore-dependencies jq", "missing", "install --force-bottle lua"]),
    # With --overwrite, brew puts the new keg into the old one here.
    "flags, there but not linked": (["install jq", "unlink jq"], ["install --force jq", "install --as-dependency jq", "reinstall --force-bottle --display-times jq"]),
    "flags, in the way": (["FILE bin/jq"], ["install --overwrite jq"]),
    "flags, versions": (["install jq lua", "OLD jq 1.6"], ["outdated --minimum-version=1.5 jq", "outdated --verbose --minimum-version=1.7 jq", "outdated --json --minimum-version 1.7 jq", "upgrade --minimum-version=1.5 jq",
        "upgrade --min-version=9 lua", "upgrade --minimum-version=1.7 jq", "upgrade --minimum-version=1.7"]),
    "flags, casks": ([], ["install --cask --as-dependency --display-times sloth", "install --cask --as-dependency sloth", "outdated --cask --minimum-version=9 sloth", "outdated --cask -v --minimum-version=9 sloth", "upgrade --cask --minimum-version=1 sloth", "reinstall --zap --cask sloth"]),
    "flags, casks without a version": (["install --cask font-abel"], ["outdated --greedy-latest", "outdated --greedy-auto-updates", "outdated -g --verbose", "upgrade --greedy-latest", "upgrade --cask font-abel"]),
    "flags, against each other": ([], ["install --cask --skip-link sloth", "install --adopt --force sloth", "install --ignore-dependencies --only-dependencies jq", "install --formula --adopt jq", "install --ask jq", "upgrade --ask"]),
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
    "cask, plug-ins of six kinds": ([], [f"install --cask {PLUGINS}"]),
    "cask, uninstall plug-ins": ([f"install --cask {PLUGINS}"], [f"uninstall --cask {PLUGINS}"]),
    "cask, archives in archives, renamed, and no archive": ([], ["install --cask zoom-m3-edit-and-play gearboy simpledemviewer p4"]),
    "cask, completions and steps": ([], ["install --cask sprites ngrok foks"]),
    "cask, uninstall completions": (["install --cask sprites"], ["uninstall --cask sprites"]),
    "cask, folders and steps for apps": ([], ["install --cask digital litecoin libcblite", "uninstall --cask digital litecoin libcblite"]),
    "cask, fonts of a repository": ([], ["install --cask font-bentham font-edu-sa-beginner"]),
    "cask, manual pages": ([], ["install --cask mkvtoolnix-app"]),
    "cask, needs a formula": ([], ["install --cask --dry-run restic-browser", "install --cask restic-browser"]),
    "cask, needs a cask": ([], ["install --cask --dry-run vimy", "install --cask vimy", "uninstall --cask viable"]),
    "cask, deprecated and with advice": ([], ["install --cask aws-vault-binary subgit"]),
    "cask, conflict": (["install --cask libcblite"], ["install --cask libcblite-community"]),
    "cask, something is there": (["APP Sloth"], ["install --cask sloth", "install --cask --force sloth"]),
    "cask, adopt something else": (["APP Sloth"], ["install --cask --adopt sloth"]),
    "cask, updates itself, and has another name": ([], ["install --cask oka-unarchiver"]),
    "cask, upgrade one": (["install --cask gearboy", "OLDCASK gearboy 3.0"], ["upgrade --cask gearboy"]),
    "cask, has updated itself": (["install --cask sloth hex-fiend", "OLDCASK sloth 3.0", "OLDCASK hex-fiend 2.0"], ["upgrade --cask sloth", "upgrade --cask"]),
    "cask, upgrade two": (["install --cask jumpcut p4", "OLDCASK jumpcut 0.8", "OLDCASK p4 2020.1,1"], ["upgrade --cask jumpcut p4"]),
    "upgrade formulae and casks": (["install lua", "install --cask jumpcut", "OLD lua 5.3", "OLDCASK jumpcut 0.8"], ["upgrade --dry-run", "upgrade"]),
    "cask, upgrade everything": (["install --cask jumpcut sprites font-fira-code", "OLDCASK jumpcut 0.8", "OLDCASK sprites 2025-01-01", "OLDCASK font-fira-code 5.0"], ["upgrade --cask --dry-run", "upgrade --cask"]),
    "cask, reinstall": (["install --cask hex-fiend"], ["reinstall --cask hex-fiend", "reinstall --adopt hex-fiend"]),
    "cask, zap": (["install --cask sloth"], ["uninstall --cask --zap sloth"]),
    "renamed": (["install ksh93", "pin ksh93", "RENAMED Cellar ksh93 ksh"], ["migrate --dry-run ksh", "migrate ksh", "migrate ksh", "list --versions", "unpin ksh93", "uninstall ksh93"]),
    "renamed, upgrade says otherwise": (["install ksh93", "OLD ksh93 1.0", "RENAMED Cellar ksh93 ksh"], ["upgrade"]),
    "cask, renamed says otherwise": (["install --cask font-rounded-mplus", "RENAMED Caskroom font-rounded-mplus font-rounded-m+"], ["migrate --cask --dry-run font-rounded-m+", "migrate --cask font-rounded-m+", "list --versions", "uninstall --cask font-rounded-mplus"]),
    "bundle, install": ([], ['BREWFILE brew "jq"; cask "sloth"; brew "sqlite", link: true; brew "lua", link: false, pin: true', "bundle --global", "bundle check --global --verbose", "bundle --global", "bundle dump --file=-"]),
    "bundle, install what is old": (["install lua jq", "OLD lua 5.3", "OLD jq 1.6", "unlink jq", "install --cask sloth", "OLDCASK sloth 3.0"], ['BREWFILE brew "lua"; brew "jq"; cask "sloth"; cask "hex-fiend", args: { require_sha: true }', "bundle check --global --verbose", "bundle check --global --verbose --no-upgrade", "bundle install --global"]),
    "bundle, something is not there": ([], ['BREWFILE brew "jq"; brew "nothing-like-this"; cask "nothing-like-this"', "bundle install --global"]),
    "bundle, cleanup": (["install jq lua", "install --cask sloth hex-fiend"], ['BREWFILE brew "jq"; cask "hex-fiend"', "bundle cleanup --global", "bundle cleanup --global --cask", "bundle cleanup --global --force", "bundle cleanup --global"]),
    "bundle, change the list": ([], ['BREWFILE # The most important; brew "jq"; brew "lua" # for scripts; cask "sloth"', "bundle add --global wget", "bundle add --global --cask hex-fiend --no-describe", "bundle remove --global lua sloth", "bundle remove --global --formula wget", "SHOW"]),
    "upgrade, one is disabled": (["KEG icu4c@77 77.1"], ["outdated", "upgrade --dry-run", "upgrade", "upgrade icu4c@77"]),
    "upgrade, one cannot be installed here (says otherwise)": (["install jq", "OLD jq 1.6", "KEG python@3.11 3.11.0"], ["upgrade --dry-run"]),
    "alias, led to an older one": (["KEG icu4c@78 78.3", "LINK opt/icu4c ../Cellar/icu4c@78/78.3"], ["install icu4c@79", "uninstall icu4c@79"]),
    "alias, led somewhere else": (["LINK opt/icu4c /usr/share"], ["install icu4c@79"]),
    "cask, its old name is a link": (["install --cask sloth", "LINK Caskroom/sloth-old sloth"], ["list", "list --cask", "list --versions", "doctor check_cask_corrupt_dirs"]),
    "tap, whole names": (["tap charmbracelet/tap", "trust charmbracelet/tap", "KEG lua 5.5.1", "KEG charmbracelet/tap/freeze 0.0.1 lua"], ["leaves", "uses --installed lua", "outdated", "outdated --verbose", "outdated --json=v2"]),
    "bundle, other package managers": (["SHOPS"], ['BREWFILE mas "Xcode", id: 497799835; mas "New", id: 123; mas "Never Bought", id: 1; vscode "golang.go"; vscode "new.one"; npm "prettier"; npm "old-tool"; npm "new-tool"; go "golang.org/x/tools/gopls"; go "example.com/old/cmd/thing"; go "example.com/new"; cargo "ripgrep"; cargo "old-crate"; cargo "from-git", source: "https://github.com/some/tool?rev=1a2b3c4d"; uv "black"; uv "ruff"; uv "mkdocs", with: ["rich>=13, <14", "mkdocs-material"]; krew "ctx"; krew "ns"; krew "new"',
        "bundle check --global", "bundle check --global --verbose", "bundle check --global --verbose --no-upgrade", "bundle --global", "bundle check --global --verbose", "bundle list --global --npm --go", "bundle dump --file=-", "bundle dump --file=- --no-vscode --no-mas"]),
    "bundle, programs": (["install jq"], ['BREWFILE brew "jq"; brew "lua"', "bundle env --global", "bundle exec --global -- printenv PATH", "bundle exec --global nothing-like-this", "bundle exec --global --check -- jq --version", "bundle exec --global --sandbox /private/tmp --deny-network -- true", "bundle sh --global", "bundle edit --global"]),
    "bundle, other package managers, one does not work": (["SHOPS"], ['BREWFILE npm "prettier"; npm "broken"; npm "new"; vscode "broken.one"; vscode "new.one"; go "broken"; uv "broken"; flatpak "org.some.app"', "bundle --global --no-upgrade"]),
    "bundle, other package managers, cleanup": (["SHOPS"], ['BREWFILE mas "Xcode", id: 497799835; vscode "golang.go"; npm "prettier"; go "golang.org/x/tools/gopls"; cargo "ripgrep"; uv "black"', "bundle cleanup --global", "bundle cleanup --global --npm", "bundle cleanup --global --force", "bundle cleanup --global"]),
    "tap, cask": ([], ["install --cask goreleaser/tap/chglog", "list --versions", "info --cask goreleaser/tap/chglog", "reinstall --cask chglog", "uninstall --cask chglog", "untap goreleaser/tap"]),
    "tap, bundle": ([], ['BREWFILE tap "goreleaser/tap", trusted: { formulae: ["nfpm"] }; cask "goreleaser/tap/chglog"; brew "jq"', "bundle check --global --verbose", "bundle --global", "bundle dump --file=-", "bundle check --global", "bundle cleanup --global"]),
    "tap, trust": ([], ["tap", "tap goreleaser/tap", "tap goreleaser/tap", "tap nobody", "untrust", "trust goreleaser/tap", "trust goreleaser/tap", "trust", "trust --json=v1", "untrust goreleaser/tap", "untrust goreleaser/tap",
        "trust goreleaser/tap/nfpm goreleaser/tap/mcp", "untrust", "trust nfpm", "trust homebrew/core", "untap goreleaser/tap", "untap goreleaser/tap", "untrust"]),
    "tap, info": (["tap charmbracelet/tap", "tap goreleaser/tap", "trust goreleaser/tap"], ["tap-info", "tap-info charmbracelet/tap", "tap-info goreleaser/tap nothing/there", "tap-info --json charmbracelet/tap", "tap-info --json=v1 --installed", "formula goreleaser/tap/nfpm", "cat goreleaser/tap/nfpm", "log --oneline goreleaser/tap/nfpm"]),
    "alias": ([], ["alias lv=leaves", "alias hey=!echo", "alias", "alias lv", "hey you", "lv", "unalias hey", "alias", "unalias lv"]),
    "tap, search": (["tap charmbracelet/tap", "tap goreleaser/tap"], ["search chrome", "search gum", "search glow", "search mcp", "search /^gore/", "search --formula freeze", "search --cask freeze", "search charmbracelet/tap/gum", "search charmbracelet/tap/nothing"]),
    "tap, not trusted": (["tap goreleaser/tap"], ["info goreleaser/tap/nfpm", "deps goreleaser/tap/nfpm"]),
    # Only what looks: starting something would reach the services of whoever runs this.
    "services, files and list": ([], ["install beanstalkd asimov automysqlbackup", "services", "services list --json", "services info --all --json", "services info beanstalkd asimov --verbose", "services info jq"]),
}
if PREFIX.startswith("/private/tmp/") is False:
    CASES |= {
        "tap, make a formula": ([], ["install charmbracelet/tap/gum", "list --versions", "tap", "trust", "info charmbracelet/tap/gum", "untap charmbracelet/tap", "uninstall gum", "untap charmbracelet/tap", "trust"]),
        "source, plain": ([], ["install -s tree", "install -s tree", "reinstall -s tree", "list --versions", "info tree", "uninstall tree"]),
        "source, patched": ([], ["install --build-from-source lua"]),
        "source, newest": ([], ["install --HEAD sl", "list --versions", "outdated --fetch-HEAD", "upgrade --fetch-HEAD sl", "info sl", "uninstall sl", "install --HEAD lua"]),
        "source, by cmake": ([], ["install -s argtable3"]),
        "source, by go": ([], ["install -s ahoy"]),
        "source, by autoconf": ([], ["install -s cmatrix"]),
        "source, by swift": ([], ["install -s macos-trash"]),
        "source, scripts": ([], ["install -s httpstat"]),
        "source, for a bottle": ([], ["install --build-bottle tree", "postinstall tree", "uninstall tree"]),
        "source, for a debugger": ([], ["install -s --debug-symbols tree"]),
        "tap, several formulae": (["tap charmbracelet/tap", "trust charmbracelet/tap"], ["install skate charmbracelet/tap/sequin melt", "outdated", "reinstall skate", "uninstall melt sequin skate"]),
        }
if PREFIX == "/opt/homebrew":
    # Eleven packages, and some of them only work there.
    CASES |= {
        "services, start and stop": (["install beanstalkd"], ["services start beanstalkd", "services start beanstalkd", "services list", "services info beanstalkd", "services restart beanstalkd", "services kill beanstalkd", "services stop beanstalkd", "services stop beanstalkd"]),
        "services, run once": (["install beanstalkd"], ["services run beanstalkd", "services list --json", "services stop --all", "services cleanup"]),
        "services, uninstalled": (["install beanstalkd"], ["services start beanstalkd", "uninstall beanstalkd", "services cleanup", "BREW services stop beanstalkd"]),
        "services, of the computer": (["install beanstalkd"], ["services start --file=/nothing beanstalkd", "services stop beanstalkd"]),
        # They change the system itself, and take it all away again.
        "system, package": ([], ["install --cask low-profile", "reinstall --cask low-profile", "uninstall --cask low-profile"]),
        "system, upgrade a package": (["install --cask low-profile", "OLDCASK low-profile 1.0"], ["upgrade --cask low-profile", "uninstall --cask low-profile"]),
        "system, package with a driver": ([], ["install --cask background-music", "uninstall --cask background-music"]),
        "system, steps and rights": ([], ["install --cask hummingbird taskexplorer", "uninstall --cask hummingbird taskexplorer"]),
        "system, keyboards": ([], ["install --cask programmer-dvorak qwerty-fr", "uninstall --cask programmer-dvorak qwerty-fr"]),
        "system, installer script": ([], ["install --cask do-not-disturb", "uninstall --cask do-not-disturb"]),
        "system, services and scripts": ([], ["install --cask setshot dnsmonitor", "uninstall --cask --zap setshot dnsmonitor"]),
        "system, kernel extensions": ([], ["install --cask radio-silence", "uninstall --cask radio-silence"]),
        "system, packages by name": ([], ["install --cask jgrasp trezor-bridge-app", "uninstall --cask jgrasp trezor-bridge-app"]),
        "tap, an older version": (["tap charmbracelet/tap", "trust charmbracelet/tap", "tap-new --no-git test/old"], ["extract charmbracelet/tap/gum test/old --version=0.11", "extract charmbracelet/tap/gum test/old --version=0.11", "extract -f charmbracelet/tap/gum test/old --version 0.11", "extract charmbracelet/tap/gum test/old --version=77", "extract charmbracelet/tap/gum homebrew/core"]),
        # Brew makes its folders also when it only says what it would do. So they are there before.
        "tap, dependencies": (["tap charmbracelet/tap", "trust charmbracelet/tap", "install --dry-run jq"], ["install --dry-run charmbracelet/tap/vhs", "deps charmbracelet/tap/vhs"]),
        # What these are made with only works there.
        "source, by cargo": ([], ["install -s pfetch-rs"]),
        "source, by pip": ([], ["install -s ydiff"]),
        "source, by npm": ([], ["install -s semver"]),
        "source, by meson": ([], ["install -s tllist"]),
        "source, by zig": ([], ["install -s minizign"]),
        "source, java": ([], ["install -s ditaa"]),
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
ALLOWED = {("bundle, other package managers, cleanup", "/prefix/var"), ("bundle, other package managers, cleanup", "/prefix/var/homebrew"), ("uninstall, several versions", "/prefix/opt"), ("uninstall, all versions", "/prefix/opt"), ("link, keg-only", "/prefix/opt/sqlite3"),
    # These say when they were made, or are different every time.
    ("source, by swift", "/prefix/Cellar/macos-trash/3.1.0/bin/trash"),
    ("source, for a debugger", "/prefix/Cellar/tree/2.3.2/bin/tree"), ("source, for a debugger", "/prefix/Cellar/tree/2.3.2/bin/tree.dSYM/Contents/Resources/DWARF/tree")}

# Formulae and casks are told apart here, each with its own headings.
TOLD_APART = {"upgrade formulae and casks", "bundle, something is not there"}

WANTED = [name for name in CASES if not WANTED or name in WANTED or "EXACT" not in os.environ and any(name.startswith(part) for part in WANTED)]


def share():
    """Starts this program once for each copy, with some of the cases."""
    running = []
    for i in range(min(AT_ONCE, len(WANTED))):
        copy = f"{LAB}-{i + 1}"
        if not os.path.isdir(copy):
            subprocess.run(["/bin/cp", "-cRp", LAB, copy], check=True)
            script = open(f"{copy}/brew-lab").read().replace(f"L={LAB}\n", f"L={copy}\n")
            open(f"{copy}/brew-lab", "w").write(script)
        running.append(subprocess.Popen([sys.executable, __file__, copy, AMYBREW, *WANTED[i::AT_ONCE]], env=dict(os.environ, ALONE="1", EXACT="1")))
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


def make_keg(name, version, *needs):
    """An installed formula without files: for one that brew does not install any more, or cannot build here."""
    tap, name = name.rsplit("/", 1) if "/" in name else ("homebrew/core", name)
    os.makedirs(f"{PREFIX}/Cellar/{name}/{version}")
    json.dump({"homebrew_version": "7.0.22", "installed_on_request": True, "runtime_dependencies": [{"full_name": need, "version": "1.0", "declared_directly": True} for need in needs], "source": {"spec": "stable", "tap": tap, "versions": {"stable": version, "version_scheme": 0}}}, open(f"{PREFIX}/Cellar/{name}/{version}/INSTALL_RECEIPT.json", "w"))
    os.makedirs(f"{PREFIX}/opt", exist_ok=True)
    os.symlink(f"../Cellar/{name}/{version}", f"{PREFIX}/opt/{name}")


def make_link(path, target):
    """A link in the prefix, in place of what is there."""
    path = f"{PREFIX}/{path}"
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if os.path.islink(path):
        os.unlink(path)
    os.symlink(target, path)


def make_old_cask(token, version):
    """The same for a cask."""
    root = f"{PREFIX}/Caskroom/{token}"
    [now] = [name for name in os.listdir(root) if name != ".metadata"]
    for folder in [PREFIX + "/bin", root + "/" + now]:
        for link in [f"{folder}/{one}" for one in os.listdir(folder)]:
            if os.path.islink(link) and f"/{token}/{now}" in os.readlink(link):
                target = os.readlink(link)
                os.unlink(link)
                os.symlink(target.replace(f"/{token}/{now}", f"/{token}/{version}"), link)
    os.rename(f"{root}/{now}", f"{root}/{version}")
    os.rename(f"{root}/.metadata/{now}", f"{root}/.metadata/{version}")
    path = f"{root}/.metadata/INSTALL_RECEIPT.json"
    paper = open(path).read()
    open(path, "w").write(paper.replace(now, version))


def make_renamed(folder, name, old):
    """As if it had been installed before it got its new name."""
    os.rename(f"{PREFIX}/{folder}/{name}", f"{PREFIX}/{folder}/{old}")
    for path in [f"{top}/{one}" for top, folders, files in os.walk(PREFIX) for one in folders + files]:
        if os.path.islink(path) and f"{folder}/{name}/" in os.readlink(path) + "/":
            target = os.readlink(path)
            os.unlink(path)
            os.symlink(target.replace(f"{folder}/{name}", f"{folder}/{old}"), re.sub(rf"/(opt|linked|pinned|pinned_casks)/{re.escape(name)}$", rf"/\1/{old}", path))
    for top, folders, files in os.walk(f"{PREFIX}/{folder}/{old}/.metadata"):
        for one in files:
            if one == name + ".json":
                text = open(f"{top}/{one}").read()
                os.unlink(f"{top}/{one}")
                open(f"{top}/{old}.json", "w").write(text.replace(f'"token":"{name}"', f'"token":"{old}"').replace(f'"token": "{name}"', f'"token": "{old}"'))


def run(program, command):
    if command.startswith("RENAMED "):
        make_renamed(*command.split()[1:])
        return 0, "", ""
    if command.startswith("KEG "):
        make_keg(*command.split()[1:])
        return 0, "", ""
    if command.startswith("LINK "):
        make_link(*command.split()[1:])
        return 0, "", ""
    if command.startswith("OLDCASK "):
        make_old_cask(*command.split()[1:])
        return 0, "", ""
    if command.startswith("APP "):
        os.makedirs(f"{LAB}/apps/{command[4:]}.app/Contents")
        open(f"{LAB}/apps/{command[4:]}.app/Contents/mine", "w").write("Something of the user\n")
        return 0, "", ""
    if command.startswith("FILE "):
        open(f"{PREFIX}/{command[5:]}", "w").write("Something of the user\n")
        return 0, "", ""
    if command.startswith("OLD "):
        make_old(*command.split()[1:])
        return 0, "", ""
    if command.startswith("BREWFILE "):
        open(f"{LAB}/home/.Brewfile", "w").write(command[9:].replace("; ", "\n") + "\n")
        return 0, "", ""
    if command.startswith(("DAMAGE ", "CUT ")):
        # A file in the cache that is not what it should be, or one of which only the first half has come.
        for name in os.listdir(f"{CACHE}/downloads"):
            if f"--{command.split()[1]}" in name and not name.endswith((".json", ".incomplete")):
                path = f"{CACHE}/downloads/{name}"
                data = open(path, "rb").read()
                if command.startswith("CUT "):
                    os.remove(path)
                    path, data = path + ".incomplete", data[:len(data) // 2]
                else:
                    data = data[:-9] + b"something"
                open(path, "wb").write(data)
        return 0, "", ""
    if command.startswith(("BOTH ", "MIXED ")):
        # Two at the same time. With MIXED, the first one is always brew.
        first, second = command.split(" ", 1)[1].split(" | ")
        with concurrent.futures.ThreadPoolExecutor() as pool:
            one = pool.submit(run, f"{PREFIX}/bin/brew" if command.startswith("MIXED ") else program, first)
            other = pool.submit(run, program, second)
            one.result(), other.result()
        # Whether one had to give up as the other was at work is by chance. What is there in the end is not.
        return 0, "", ""
    if command == "SHOPS":
        pretend.set_up(f"{LAB}/home/Shops")
        return 0, "", ""
    if command == "SHOW":
        return 0, open(f"{LAB}/home/.Brewfile").read(), ""
    if command.startswith("BREW "):
        program, command = f"{PREFIX}/bin/brew", command[5:]
    command = command.replace("{PREFIX}", PREFIX)
    env = dict(os.environ, LAB_BIN=program, LAB_ENV=f"AMYBREW_PREFIX={PREFIX}")
    if os.path.isdir(f"{LAB}/home/Shops"):
        env["LAB_ENV"] += f" PATH={LAB}/home/Shops/bin:{PREFIX}/bin:/usr/bin:/bin:/usr/sbin:/sbin"
    # Without it, GitHub soon stops to answer, and then brew takes every tap for a private one.
    if os.environ.get("HOMEBREW_GITHUB_API_TOKEN"):
        env["LAB_ENV"] += f" HOMEBREW_GITHUB_API_TOKEN={os.environ['HOMEBREW_GITHUB_API_TOKEN']}"
    if command.startswith("TIDY "):
        # With the cleanup that the lab switches off, and as if the last one had been long ago.
        command = command[5:]
        env["LAB_ENV"] += " HOMEBREW_NO_INSTALL_CLEANUP="
        open(f"{CACHE}/.cleaned", "a").close()
        os.utime(f"{CACHE}/.cleaned", (time.time() - 40 * 86400,) * 2)
    done = subprocess.run([f"{LAB}/brew-lab", *command.split()], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL, timeout=300)
    more = "\n" + system() if PREFIX == "/opt/homebrew" and "--cask" in command else ""
    return done.returncode, done.stdout + more, done.stderr


def system():
    """What casks can leave in the system: packages, and what is in the folders that all users share."""
    packages = subprocess.run(["/usr/sbin/pkgutil", "--pkgs"], capture_output=True, text=True).stdout.split()
    found = ["package " + name for name in packages if not name.startswith("com.apple.")]
    for folder in ["/Applications", "/Library/LaunchDaemons", "/Library/LaunchAgents", "/Library/Keyboard Layouts", "/Library/Audio/Plug-Ins/HAL", "/Library/Extensions",
                   "/Library/PrivilegedHelperTools", "/Library/Application Support", "/Library/PreferencePanes", "/usr/local/bin", f"{LAB}/home/Library/LaunchAgents"]:
        if os.path.isdir(folder):
            found += [f"{folder}/{name} {os.lstat(f'{folder}/{name}').st_uid}" for name in os.listdir(folder)]
    return "\n".join(sorted(found))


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
                if "/var/homebrew/locks" in path or "/var/homebrew/tmp" in path or name == ".DS_Store" or "/.git/" in path or path.endswith(("trust.json.lock", "/Library/Taps", "/home/.homebrew")):
                    continue
                path = re.sub(r"(/\.metadata/[^/]+)/\d{14}\.\d{3}", r"\1/TIME", path) if "/.metadata/" in path else path
                if stat.S_ISLNK(info.st_mode):
                    found[path] = "link " + os.readlink(path)
                elif stat.S_ISDIR(info.st_mode):
                    found[path] = "folder %o" % stat.S_IMODE(info.st_mode)
                else:
                    found[path] = "file %o %s" % (stat.S_IMODE(info.st_mode), content(real))
                if root in OUTSIDE and root not in TAPS or "/Caskroom" in path:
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
    text = re.sub(r"\nPlease do not file Homebrew issues.*?discussions\n", "\n", text, flags=re.S)
    text = re.sub(r"\x1b\[[0-9;]*m", "", text)
    text = text.replace("`amybrew trust", "`brew trust").replace("  amybrew extract ", "  brew extract ")
    text = re.sub(r"Run brew tap-new [^\n]*\n|Cloning into '[^\n]*\n", "", text)
    # Git packs a repository a little differently each time.
    text = re.sub(r"(apped [^\n]*files, )[\d.]+KB", r"\1", text)
    text = re.sub(r" +\d+\.\d+ s\n", " some time\n", text)
    text = re.sub(r"[\d.]+KB, built in [^\n]*", "built in a moment", text)
    text = re.sub(r"built in [^\n]*", "built in a moment", text)
    text = re.sub(r"(Uninstalling [^\n]*files, )[\d.]+KB", r"\1", text)
    # Brew says that it does not support what it then does, and which patches it takes. It keeps a second folder without the source.
    text = re.sub(r"Warning: building from source is not supported\.\n(You're on your own[^\n]*\n)?|✔︎ API Source [^\n]*\n|==> Patching\n|==> Applying [^\n]*\n", "", text)
    text = re.sub(r"==> Temporary files retained at:\n[^\n]*/s-\w+\n", "", text)
    # What nobody needs any more in the cache is there only for the first of the two.
    text = re.sub(rf"(Would remove: |Removing: ){CACHE}/[^\n]*\n", "", text).replace("Would `brew cleanup`:\nRun", "Run")
    # Only said by the first of the two, as the second one finds them in the cache.
    text = re.sub(r"==> Downloading bottle manifests\n|✔︎ Bottle Manifest [^\n]*\n", "", text)
    # Brew says this for some of the files that it has already.
    text = re.sub(r"==> Downloading [^\n]*\nAlready downloaded: [^\n]*\n", "", text)
    if "==> Unpacking " in text:
        text = re.sub(r"==> Downloading [^\n]*\n", "", text)
    text = re.sub(r"mv [^\n]*/homebrew-unpack-[^\n]*\n", "", text)
    # Said once in each Homebrew, and with another sign at the end after 7.0.22.
    text = re.sub(r"Warning: [a-z-]+ is a developer command.*?brew developer off\n\n", "", text, flags=re.S)
    text = re.sub(r"(was successfully installed)[!.]", r"\1.", text)
    # Brew explains the whole command before it says what is wrong.
    text = re.sub(r"Usage: (\[sudo\] )?brew .*?\nError: Invalid usage: ", "Error: ", text, flags=re.S)
    # Brew lets `codesign` write a new signature with other pages, and what a database says comes at any time.
    text = re.sub(r"(/lpeg/[^\n]*files, )[\d.]+KB", r"\1", text)
    # What the tool of macOS tells about itself.
    text = re.sub(r"Executing: /usr/bin/kmutil [^\n]*\n|No variant specified, falling back to release\n|[^\n]*\.kext has no Info\.plist file\.\n", "", text)
    text = re.sub(r"initdb: (warning|hint): [^\n]*\n", "", text)
    text = re.sub(r'(PID: |"pid": )\d+', r"\g<1>1", text)
    # In the order in which the downloads end, or in which the disk names the folders, so it is by chance.
    return re.sub(r"(✔︎ [^\n]*\n)+|(Uninstalling [^\n]*\n)+", lambda lines: "".join(sorted(set(lines[0].splitlines(True)))), text)


def interrupted(command, times):
    """How often each of the two states came out, and what was different if it was neither."""
    remove(f"{CACHE}/linkage.json")
    state = State()
    state.restore()
    before = tree()
    start = time.time()
    status, _, errors = run(AMYBREW, command)
    took, after = time.time() - start, tree()
    assert status == 0, errors
    fixed = [f"{PREFIX}/{name}" for name in ["opt", "var", "var/homebrew", "var/homebrew/linked", "bin", "etc", "include", "lib", "sbin", "share", "Frameworks", "Caskroom"]]
    after = {path: what for path, what in after.items() if path in before or path not in fixed}
    counts, wrong = {"as before": 0, "as after": 0, "put back": 0}, []
    env = dict(os.environ, LAB_BIN=AMYBREW, LAB_ENV=f"AMYBREW_PREFIX={PREFIX}")
    for i in range(times):
        state.restore()
        program = subprocess.Popen([f"{LAB}/brew-lab", *command.split()], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        # Every second one near the end, where the changes are.
        wait = took * (i / times if i % 2 else 0.75 + 0.45 * i / times)
        time.sleep(wait)
        program.kill()
        program.wait()
        said = run(AMYBREW, "unlink nothing-like-this")[2]
        counts["put back"] += "It is as it was before" in said
        now = tree()
        # Brew notes again which libraries are used if that is not there.
        now = {path: what for path, what in now.items() if not path.startswith("libraries ") or what == "wrong"}
        # Folders that every Homebrew has are made first, and stay.
        now = {path: what for path, what in now.items() if path in before or path not in fixed}
        if now in (before, after):
            counts["as before" if now == before else "as after"] += 1
            continue
        wanted = min(before, after, key=lambda other: sum(now.get(path) != other.get(path) for path in now | other))
        wrong += [f"after {wait:.3f} s: {said}"] + [f"{path}  has to be {wanted.get(path)}, is {now.get(path)}" for path in sorted(now | wanted) if now.get(path) != wanted.get(path)][:4]
    state.restore()
    state.drop()
    return counts, wrong


if "ALONE" not in os.environ:
    share()
failed = 0
if PREFIX.startswith("/private/tmp/"):
    # A run that somebody stopped can have left something.
    for path in [f"{PREFIX}/{name}" for name in FOLDERS] + OUTSIDE + [f"{CACHE}/linkage.json"]:
        remove(path)
    # Some of it belongs to brew itself.
    subprocess.run(["/usr/bin/git", "-C", PREFIX, "checkout", "-q", "--", "."], check=True)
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
    if "KILL" in os.environ:
        counts, wrong = interrupted(commands[0], int(os.environ["KILL"]))
        print("\n  ".join([f"{'ok  ' if not wrong else 'DIFF'} {name}  {counts}"] + wrong[:12]), flush=True)
        failed += bool(wrong)
        continue
    state = State()
    # So that both start from a copy.
    state.restore()
    try:
        theirs = [run(f"{PREFIX}/bin/brew", command) for command in commands]
        their_tree = tree()
        state.restore()
        # What macOS knows about packages is not in the copies.
        for command in before if name.startswith("system,") else []:
            run(f"{PREFIX}/bin/brew", command)
        ours = [run(AMYBREW, command) for command in commands]
        our_tree = tree()
    finally:
        state.restore()
        state.drop()
    wrong = []
    for command, a, b in zip(commands, theirs, ours):
        for what, x, y in (("status", a[0], b[0]), ("output", told(a[1]), told(b[1])), ("errors", told(a[2]), told(b[2]))):
            if x != y and not (what != "status" and (name in TOLD_APART or "says otherwise" in name)):
                if what == "status":
                    wrong.append(f"{command}: status\n    brew:    {x}\n    amybrew: {y}")
                    continue
                lines_of = difflib.unified_diff(x.splitlines(), y.splitlines(), "brew", "amybrew", lineterm="", n=0)
                wrong.append(f"{command}: {what}\n    " + "\n    ".join(line for line in list(lines_of)[:60] if not line.startswith("@@")))
    for path in sorted(their_tree.keys() | our_tree.keys()):
        a, b = their_tree.get(path), our_tree.get(path)
        if a != b and not (path.startswith("libraries ") and b != "wrong") and (name, path.replace(PREFIX, "/prefix")) not in ALLOWED and path != f"{PREFIX}/var/homebrew/sandbox" and "/.brew_home" not in path:
            wrong.append(f"{path.replace(LAB, '')}\n    brew:    {lines(a, b)}\n    amybrew: {lines(b, a)}")
    print("\n  ".join([f"{'ok  ' if not wrong else 'DIFF'} {name}  {len(our_tree)} paths"] + wrong[:12]), flush=True)
    failed += bool(wrong)
empty.restore()
empty.drop()
sys.exit(failed > 0)
