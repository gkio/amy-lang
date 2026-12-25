<p align="center">
  <img alt="Amy, a Jack Russell with a pink bandana, raises a mug of beer" src="../../assets/mascot/cheers.webp" height="220">
</p>

<h1 align="center">AmyBrew</h1>

<p align="center">
  The everyday commands of <a href="https://brew.sh">Homebrew</a>, without the wait.<br>
  Your packages, your folders, and <code>brew</code> itself stay as they are.
</p>

<p align="center">
  <a href="#install">Install</a> &nbsp;·&nbsp;
  <a href="#use">Use</a> &nbsp;·&nbsp;
  <a href="#compared-with-homebrew">Compared with Homebrew</a> &nbsp;·&nbsp;
  <a href="#what-brew-still-does">What brew still does</a> &nbsp;·&nbsp;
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

You need a Mac with Apple silicon, macOS 15 or later, and [Homebrew](https://brew.sh). The [script](install.sh) checks the download and
puts one file into `~/.local/bin`. It needs no password and changes no settings. `AMYBREW_BIN` names another folder:

```sh
curl -fsSL https://raw.githubusercontent.com/gkio/amy-lang/main/apps/amybrew/install.sh | AMYBREW_BIN=~/bin sh
```

Run it again for a newer version. To get rid of AmyBrew, `rm ~/.local/bin/amybrew`: what it has installed belongs to Homebrew.

> [!NOTE]
> **This is an early version.** It was tested on macOS 27, in copies of Homebrew outside of `/opt/homebrew`. Try it on a computer where
> you could install your packages again.

## Use

The words are those of `brew`, so there is nothing to learn, and you can use both in turns.

```sh
amybrew search sqlite              # what is there, and what you have already
amybrew install ripgrep            # with everything it needs
amybrew install --cask hex-fiend   # an app, into Applications
amybrew install --dry-run neovim   # only say what would happen
amybrew list                       # what is installed, and which version
amybrew uninstall ripgrep          # and what nobody needs any more
amybrew update                     # is anything new?
```

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/search-dark.svg">
    <img alt="amybrew search sqlite lists nine formulae and six casks, each with what it says about itself. The word sqlite is pink in each name. Beside the names it says that sqlite is installed, and that sqlite-analyzer is deprecated." src="images/search-light.svg">
  </picture>
</p>

A script gets the output of `brew`, to the letter: the tables and colours are only for terminals. `NO_COLOR=1` turns the colours off.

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
| Commands of its own | all | 7 | |

Medians of 5 to 15 runs in turns with Homebrew 7.0.22, on an Apple M1 Max with macOS 27 that was busy with other work too.
**All files were in the cache:** the first time, you also wait for the download, which takes both as long. From a disk image it is
only 4 times faster, since macOS needs 0.9 s to open it, copy the app and put it away.

Where the time goes: `brew` starts Ruby and loads its own code, each time. AmyBrew is one program of 1.4 MB that is
[written in Amy](../../README.md). It looks into the lists of Homebrew without reading all of them, unpacks everything at the same time, and
sets the paths inside of programs itself, instead of starting other tools for each file.

## What brew still does

If AmyBrew does not know something for certain, it hands the command to `brew`, with the same words, before anything is changed. You
wait longer then, and get the same.

| | AmyBrew | `brew` |
| --- | --- | --- |
| `search` | names and corrections; `--formula`, `--cask` | regular expressions, `--desc` |
| `list` | what is installed; `--versions`, `--json`, `--formula`, `--cask` | the files of a package |
| `install` | one package from a bottle; `--dry-run`, `--formula`, `--no-ask` | several at once, builds from source, services, packages with advice or steps after the installation, upgrades |
| `install --cask` | one app, font or program from a zip file or a disk image; `--dry-run` | `pkg` files, scripts, casks without a checksum |
| `uninstall` | packages, casks, and what nobody needs any more; `--dry-run` | what others still need |
| `update` | asks whether anything is new | loads what is new, and all of it if you have taps |
| `--prefix`, `--cellar` | alone, or for one package | for several |
| `info`, `deps`, `outdated`, `upgrade`, `services`, `bundle`, `tap` and all others | | always |

By their descriptions, 55 % of the 8,802 formulae need no `brew` in an empty Homebrew, such as `ripgrep`, `fd`, `bat`, `gh`, `go`, `uv`, `bun`
and `neovim`. For another 26 %, it is something they need that has steps after its installation, mostly `ca-certificates`: once that is
there, more of them work. A few turn out to be unusual only once they are unpacked, and `brew` takes over then. Of the casks, it is 40 %. If the list of packages is older than a day, `brew` loads a new one first, as always.

No flag is ever ignored: one that is not in the table goes to `brew`. `AMYBREW_EXPLAIN=1` says who did a command, and why.

## Is it safe?

- **It believes only what Homebrew signed.** The list of packages needs the signature of Homebrew, and each file its SHA-256.
- **All or nothing.** Packages are unpacked and made ready in a folder of their own and then moved into place. If something fails, they are
  taken away again.
- **It takes the locks of `brew`**, so that the two do not change one package at the same time.
- **It is compared with `brew`,** file by file: 17 kinds of installing and removing leave the same as `brew` does, and 45 queries get the same
  answer.

Not tested yet: two installations at the same time, and one that is interrupted. Intel Macs and Linux are not supported.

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
