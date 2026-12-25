<p align="center">
  <img alt="Amy, a Jack Russell with a pink bandana, raises a mug of beer" src="../../assets/mascot/cheers.webp" height="220">
</p>

<h1 align="center">AmyBrew</h1>

<p align="center">
  <a href="https://brew.sh">Homebrew</a> without the wait: the same commands, the same packages, the same folders.<br>
  Use it next to <code>brew</code>, or on a Mac that has never seen it.
</p>

<p align="center">
  <a href="#install">Install</a> &nbsp;·&nbsp;
  <a href="#use">Use</a> &nbsp;·&nbsp;
  <a href="#compared-with-homebrew">Compared with Homebrew</a> &nbsp;·&nbsp;
  <a href="#what-is-not-there">What is not there</a> &nbsp;·&nbsp;
  <a href="#is-it-safe">Is it safe?</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/demo-dark.svg">
    <img alt="A terminal. amybrew install cava lists five packages with their sizes and asks whether to install them. Then their names turn pink letter by letter as they are loaded, and all are installed after 0.7 seconds. Afterwards amybrew uninstall cava removes them in 36 milliseconds." src="images/demo-light.svg">
  </picture>
</p>

<p align="center">
  <i>A real installation, downloads included. The pink in a name is how much of the package is here.</i>
</p>

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/gkio/amy-lang/main/apps/amybrew/install.sh | sh
```

You need a Mac with Apple silicon and macOS 15 or later. The [script](install.sh) checks the download and puts one file into
`~/.local/bin`. It changes no settings.

- **With Homebrew:** nothing else happens. AmyBrew uses what is there, and needs no password.
- **Without Homebrew:** the script makes the folder `/opt/homebrew`, for which macOS asks for your password once, and lets `brew` lead to
  AmyBrew, so that scripts find it. If you install Homebrew later, it takes over that name again.

`AMYBREW_BIN` names another folder:

```sh
curl -fsSL https://raw.githubusercontent.com/gkio/amy-lang/main/apps/amybrew/install.sh | AMYBREW_BIN=~/bin sh
```

Run it again for a newer version. To get rid of AmyBrew, `rm ~/.local/bin/amybrew`: what it has installed is what Homebrew would have
installed, so `brew` goes on with it.

> [!NOTE]
> **This is an early version.** It is tested on macOS 27, and by GitHub on macOS 15 and 26 in a new `/opt/homebrew`. Try it on a computer
> where you could install your packages again.

## Use

The words are those of `brew`, so there is nothing to learn, and you can use both in turns.

```sh
amybrew search sqlite              # what is there, and what you have already
amybrew install ripgrep neovim     # with everything they need
amybrew install --cask hex-fiend   # an app, into Applications
amybrew install --dry-run neovim   # only say what would happen
amybrew upgrade                    # everything that has a newer version
amybrew uninstall ripgrep          # and what nobody needs any more
amybrew services start redis       # in the background, also after a restart
amybrew bundle                     # everything that a Brewfile lists
amybrew vulns                      # which packages have known holes
amybrew doctor                     # what often goes wrong
amybrew help install               # all about one command
```

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/search-dark.svg">
    <img alt="amybrew search sqlite lists nine formulae and six casks, each with what it says about itself. The word sqlite is pink in each name. Beside the names it says that sqlite is installed, and that sqlite-analyzer is deprecated." src="images/search-light.svg">
  </picture>
</p>

A script gets what `brew` would print: the tables and colours are only for terminals. `NO_COLOR=1` turns the colours off.

## Compared with Homebrew

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/speed-dark.svg">
    <img alt="Bar charts. Searching for wget: AmyBrew 11 ms, Homebrew 501 ms. Installing jq: AmyBrew 80 ms, Homebrew 4.8 s. Installing an app, Sloth: AmyBrew 81 ms, Homebrew 2.1 s." src="images/speed-light.svg">
  </picture>
</p>

| | Homebrew | AmyBrew | |
| --- | ---: | ---: | ---: |
| `search wget` | 501 ms | **11 ms** | 46× |
| `install jq` | 4,840 ms | **80 ms** | 60× |
| `uninstall jq` | 835 ms | **21 ms** | 40× |
| `update`, nothing new | 1,600 ms | **215 ms** | 7× |
| `install --cask sloth`, from a zip file | 2,089 ms | **81 ms** | 26× |
| `install --cask hex-fiend`, from a disk image | 3,616 ms | **940 ms** | 4× |
| Most memory while installing | 98 to 110 MB | **7 to 10 MB** | |

Medians of 5 to 15 runs of an earlier AmyBrew in turns with Homebrew 7.0.22, on an Apple M1 Max with macOS 27 that was busy with other work
too. **All files were in the cache:** the first time, you also wait for the download, which takes both as long. From a disk image it is
only 4 times faster, since macOS needs 0.9 s to open it, copy the app and put it away.

Where the time goes: `brew` starts Ruby and loads its own code, each time. AmyBrew is one program of 8 MB that is
[written in Amy](../../README.md). It looks into the lists of Homebrew without reading all of them, unpacks everything at the same time, and
sets the paths inside of programs itself, instead of starting other tools for each file.

## What is not there

AmyBrew never calls `brew`. Of the 76 commands that `brew` has for its users, AmyBrew has 69: packages from bottles and from source, casks
with `pkg` files and scripts, taps, services, Brewfiles, and also `vulns`, `verify`, `which-formula`, `mcp-server` and `version-install`.
Of the other seven, five are inner parts of `brew`, such as `setup-ruby`, `readall` checks all files of a tap, and `gist-logs` puts the
logs of a failed build on the web.

| | What AmyBrew does |
| --- | --- |
| For people who look after formulae: `audit`, `style`, `test`, `livecheck`, `bump-formula-pr`, `bottle` ... | says that it does not have them. It has `create`, `extract`, `edit`, `cat`, `log`, `linkage`, `tap-new` and `unpack` |
| Formulae and casks of taps | reads their Ruby itself, without running it. If one does something that AmyBrew does not know, it names the line, and nothing is changed |
| `verify`, `HOMEBREW_VERIFY_ATTESTATIONS` | checks with GitHub's program `gh`, and says how to get it if it is not there |
| `bundle` | installs taps, formulae and casks. It says so for each line about the App Store, VS Code, npm, Cargo and so on, and does not install those |
| `HOMEBREW_NO_INSTALL_FROM_API` | refused: AmyBrew always starts from the signed list of packages |
| Intel Macs and Linux | not supported. AmyBrew can `fetch` for them |

**No flag is ever ignored.** One that AmyBrew does not know is an error, before anything is changed. Its messages, and what it
prints into a pipe, are those of `brew`, so that your scripts go on working.

## Is it safe?

- **It believes only what Homebrew signed.** The list of packages needs the signature of Homebrew, and each file its SHA-256.
- **Taps need your trust,** as with `brew`: a formula or cask from somewhere else does nothing until you say so.
- **Builds are locked in.** What makes a package from source can only write into its own folders, and has no network once everything is loaded.
- **All or nothing.** Packages are unpacked and made ready in a folder of their own and then moved into place. If something fails, they are
  taken away again. If AmyBrew is killed in the middle, the next command puts everything back first: GitHub kills it 60 times in each of six
  commands, each time a little later, and then compares all files.
- **It takes the locks of `brew`**, so that the two do not change one package at the same time.
- **It is compared with `brew`,** file by file: 141 kinds of installing, upgrading, removing and building leave the same as `brew` does, and 306
  questions get the same answer.

Not tested: a Mac that loses its power in the middle of an installation.

## Build it yourself

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo build --release
target/release/amy build apps/amybrew/main.amy -o ~/.local/bin/amybrew
```

The tests install and remove packages, so they need a Homebrew of their own. `lab.sh` makes one, and none of them starts with a real one.
On each change, [GitHub](../../.github/workflows/amybrew.yml) runs them in a new `/opt/homebrew` as well.

```sh
apps/amybrew/lab.sh /private/tmp/lab
apps/amybrew/transactions.py /private/tmp/lab ~/.local/bin/amybrew              # the same files as after brew?
apps/amybrew/parity.py /private/tmp/lab ~/.local/bin/amybrew                    # the same answers?
apps/amybrew/screens.py /private/tmp/lab ~/.local/bin/amybrew "install jq"      # what is seen in a terminal
apps/amybrew/bench.py /private/tmp/lab times.json --amybrew ~/.local/bin/amybrew
```

`draw.py` draws the pictures above from what `screens.py --save` has recorded.
