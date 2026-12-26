# amygit

The questions that people and tools ask git all day, answered on all processors. What it cannot answer exactly, it gives to the
real git, so `amygit` can be typed for everything. It only reads: no command of its own changes a repository, not even the index.

```sh
amy build apps/git/main.amy -o ~/.local/bin/amygit
amygit status                 # also --short, --porcelain, -z, -uno, -uall
amygit log --oneline -n 20 | cat
amygit rev-list --count HEAD
amygit push                   # runs git
```

For now only on macOS on ARM. git has to be installed.

Medians in turns with git 2.54 of Apple, on an M1 Max with 10 processors that was **very busy with other work** (load 140 to 190). A program with
one thread suffers more from that than one with ten, so the times flatter `amygit`. The processor time does not depend on it as much.

| | git, ms | amygit, ms | git, CPU ms | amygit, CPU ms | git, MB | amygit, MB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `status`, 50,001 files | 213 | 67 | 466 | 372 | 19 | 11 |
| `status -uno`, the same | 61 | 53 | 334 | 271 | 19 | 9 |
| `log --oneline`, 83,404 commits of git | 3,958 | 112 | 845 | 445 | 71 | 63 |
| `log --oneline -n 10`, the same | 20 | 16 | 9 | 7 | 7 | 5 |
| `rev-list HEAD`, the same | 2,844 | 157 | 747 | 466 | 69 | 59 |
| `rev-list HEAD` with a commit-graph | 251 | 28 | 131 | 18 | 22 | 7 |
| `rev-list --count HEAD` with a commit-graph | 46 | 18 | 36 | 9 | 21 | 5 |

`status -uno` has little to gain: both programs mostly wait for macOS, which has to say something about each file. The two rows of `status`
were measured later than the others, in 120 and 314 rounds, with files in 4,220 folders.

## Why it is faster

- **`status` looks at each folder once.** Git asks about every tracked file, and then one thread walks through all folders to find
  new ones. That walk was 0.97 of 1.05 s. The index already names all folders, so here all threads share them from the start, and
  one call of the system (`getattrlistbulk`) brings names, sizes and times of a folder. That answers what has changed, what is gone
  and what is new. `.gitignore` files are read only where something is new.
- **`log` unpacks ahead.** The order of commits needs the dates of all of them, so one thread has to find it. But packs keep commits
  next to each other, so all threads unpack them first and write their lines, before anybody knows the order.
- **`rev-list` reads git's commit-graph**, if there is one, which `git gc` writes. Then it unpacks nothing.
- **The decoder for zlib's format is its own.** Git's objects are small, whole and of known size. For commits it takes about two
  thirds of the time of the zlib and the libcompression of macOS.

## What goes to git

With `AMYGIT_STRICT=1`, it says why it would run git, and ends with status 3. That is so for:

- all other commands and options, `log` without `--oneline`, and a `log` that a terminal shows, since that has colors, branches and a pager
- `status` with a branch that differs from the one it follows, without a branch, or in a merge or rebase
- a deleted and a new file that are both staged, since git then looks for renames
- submodules, conflicts, sparse checkouts, index version 4, SHA-256, reftable, shallow clones, replaced commits
- attributes with filters, such as Git LFS, and files with `\r` in a repository that converts line ends, once a file has to be read
- variables such as `GIT_DIR`, `includeIf` in the settings, and settings that change the output

Two things differ. Git writes the index again after `status`, so that files with a new date but the same content need not be read
again; this program does not, and reads them each time until git does. And of the settings of the system, it reads those of Apple's git
and of Homebrew, whichever git is installed.

## How it is checked

`python3 benchmarks/git/check.py amygit 45` makes random repositories, with odd names, links, nested rules, merges with four parents,
commits of the same date, packs, loose objects and old commit-graphs, and compares each answer with git's to the byte. It prints a seed.
`python3 benchmarks/git/run.py amygit REPOSITORY` measures both in turns, after it has compared their answers.

| File | |
| --- | --- |
| `main.amy` | the command |
| `status.amy`, `show.amy` | what has changed, and how git writes that |
| `index.amy`, [`../files/ignore.amy`](../files/README.md) | git's index, and the rules of `.gitignore` |
| `log.amy`, `commit.amy`, `graph.amy`, `queue.amy` | the history, from the commits or from the commit-graph |
| `objects.amy`, `inflate.amy` | packs and loose objects, and the decoder |
| `repo.amy`, `system.amy` | settings and branches, and what macOS offers |
