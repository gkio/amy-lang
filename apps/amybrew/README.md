<img alt="Amy raises a mug of beer" src="../../assets/mascot/cheers.webp" height="200" align="right">

# AmyBrew

The everyday commands of [Homebrew](https://brew.sh) without waiting for Ruby. It uses the packages, folders and receipts of the
Homebrew that is there, so both can be used in turns. What AmyBrew does not know for certain it leaves to `brew`, with the same
words and before anything is changed.

```sh
amy build apps/amybrew/main.amy -o ~/.local/bin/amybrew
amybrew search sqlite
amybrew install jq
amybrew install --cask hex-fiend
amybrew uninstall jq
```

To go back, delete `amybrew`: there is nothing else to undo. It changes no settings of the shell and puts nothing in the place of `brew`.

**This is a trial.** It was tested on one Mac with Apple silicon and macOS 27, in copies of Homebrew 7.0.22 outside of
`/opt/homebrew`. Nobody has tried it on `/opt/homebrew` itself yet. Intel Macs and Linux are not supported.

## What is done without brew

| Command | Without brew | Left to brew |
| --- | --- | --- |
| `search TEXT` | names, casks and corrections; `--formula`, `--cask` | regular expressions, names in taps, `--desc` and other flags |
| `list` | `--versions`, `--json`, `--formula`, `--cask`; in a terminal also without flags | the files of a package |
| `--prefix`, `--cellar` | alone, or with one formula | several formulae |
| `install NAME` | one formula from a bottle, with all it needs; `--dry-run`, `--formula`, `--no-ask` | several names, source builds, services, caveats, keg-only formulae, taps, upgrades |
| `install --cask NAME` | one cask with apps, fonts or programs, from a zip file or a disk image | `pkg` files, scripts, casks without a SHA-256, upgrades |
| `uninstall NAME …` | formulae and casks, and what nobody needs any more; `--dry-run` | what others still need, services, casks that remove more than themselves |
| `update` | asks whether anything is new | loads what is new |
| all others, such as `info`, `deps`, `outdated`, `upgrade`, `services`, `bundle`, `tap` | | always |

No flag is ignored: one that is not in the table leaves the command to `brew`. `AMYBREW_EXPLAIN=1` says on standard error who did a
command and why. Without `brew`, such a command ends with an error and changes nothing.

In a pipe the output is that of `brew`, to the letter. In a terminal it is a table of its own; `NO_COLOR` takes the colours away.

## What keeps an installation safe

- The packages are only believed with Homebrew's signature, and each download only with its SHA-256.
- Everything is unpacked and made ready in a folder of its own, and then moved into place. If that fails, it is taken away again.
- It takes the same locks as `brew`, so the two cannot change one formula at the same time.

## Tests

All of them work in a disposable copy of Homebrew (`LAB`), and stop if they are given a real one.

| | |
| --- | --- |
| `amy test apps/amybrew` | the look |
| `parity.py LAB AMYBREW` | queries: is the output that of `brew`? |
| `transactions.py LAB AMYBREW` | installs and uninstalls: are all files the same as after `brew`? |
| `screens.py LAB AMYBREW "install jq"` | what is seen in a terminal, also in between with `--frames` |
| `bench.py LAB OUT.json` | the times of both, in turns |
