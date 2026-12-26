<p align="center">
  <img alt="Amy, a Jack Russell with a pink bandana, holds a green shovel as tall as she is" src="../../assets/mascot/shovel.webp" height="230">
</p>

<h1 align="center">amyrm</h1>

<p align="center">
  Deletes folders without the wait: 50,000 files, and you can go on after 9 milliseconds.<br>
  The space follows in the background, and <code>--bury</code> keeps what you may want back.
</p>

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/gkio/amy-lang/main/apps/rm/install.sh | sh
```

You need a Mac with Apple silicon and macOS 15 or later. The [script](install.sh) checks the download and puts one file into `~/.local/bin`, or
into the folder that `AMYRM_BIN` names. It does not change `rm`. To get rid of it, delete that file.

On Linux, or to build it yourself, with this repository and Rust:

```sh
cargo build --release
target/release/amy build apps/rm/main.amy -o ~/.local/bin/amyrm
```

> [!NOTE]
> **This is an early version**, and what it deletes without `--bury` is gone. It is tested on macOS and Linux.

## Use

```sh
amyrm node_modules                   # returns at once, a second process deletes what was in there
amyrm --wait node_modules            # returns when the space is free too, with several threads
amyrm --bury old-project             # keeps it, on the same disk
amyrm --undo                         # brings back what the last --bury took
amyrm --buried                       # lists what is buried
amyrm --empty                        # deletes that for good
```

`-r`, `-R`, `-f` and `-rf` are accepted, so `amyrm -rf node_modules` works too. The exit status is 0 if all is gone or on its way, 1 if
something could not be deleted, and 2 if the command is wrong or a path is refused. Then nothing was touched.

While the background works, the folder is still next to its old place, as `.amyrm-…`. Git can see it there, so wait for a moment before
`git add -A`.

## How fast it is

Milliseconds until you can go on, and until the space is free. The median of 10 rounds in turns on a quiet M1 Max with macOS 27:

| Files | `rm -rf` | `amyrm`: go on | space free | `amyrm --wait` | rip, first time: go on | space free | rip, later: go on | space free |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | **2.8** | 4.1 | 4.2 | 4.1 | 6.3 | 11.9 | 4.8 | 10.5 |
| 100 in 5 folders | 9.1 | 5.9 | 11.6 | 10.6 | 28.1 | 40.5 | **4.8** | 16.8 |
| 1,000 in 50 | 90.3 | 7.8 | **46.1** | 48.9 | 277 | 384 | **6.1** | 95.2 |
| 10,000 in 500 | 948 | 9.4 | 691 | **565** | 2,677 | 3,563 | **7.2** | 891 |
| 50,000 in 2,500 | 4,176 | 8.5 | 3,777 | **3,691** | 14,134 | 18,602 | **6.1** | 4,164 |
| 20,000 in one folder | 1,676 | 14.4 | 1,706 | **1,138** | 5,397 | 7,073 | **11.4** | 1,922 |

`rip` does not free the space by itself: that takes a second command, `rip --decompose`, which is in its second number. `amyrm --bury` does the
same as `rip`, and you can go on after 4 to 12 ms, also the first time.

`python3 benchmarks/rm/run.py --rip PATH` measures this again, and [RESULTS.md](../../benchmarks/rm/RESULTS.md) has all numbers.

- **There are always two numbers.** Only the names are free that fast. If you need the space, the second one counts, or `--wait`.
- **For a file or two, `rm` is faster**, by about a millisecond. `amyrm` looks at more before it deletes.
- **The space is not free much sooner on a Mac.** APFS lets one thread at a time change the folders of a disk for most of the work. With four
  threads `--wait` is 1.8 times as fast as `rm` for 10,000 files, but only 1.1 times for 50,000, and a C program that does nothing else gets
  1.2 there. Eight threads only take more of the processor. `AMY_WORKERS` sets another number.
- **It costs more of the processor**, for that reason: 1.5 to 3 times as much as `rm` from 1,000 files on.
- **`rip` copies the first time.** It keeps what it takes under the same path in its graveyard. If that folder is not there yet, its
  `rename` fails, and it copies every file and deletes the original. From the second time on it renames.

## What it refuses

All paths are checked before the first one is touched. If one is refused, nothing is deleted:

- an empty path, `/`, and a path that ends with `.` or `..`
- your home folder, and every folder that it is in
- the current folder, and every folder that it is in
- a folder where another disk is mounted

The device and the number of a folder decide this, not the text of its path, so no other spelling and no link gets around it. The home
folder is also looked up in the list of users if `HOME` cannot be trusted. A link is deleted itself, never what it leads to, also with
`/` behind its name.

## Not the same as rm

So do not make `rm` an alias for it: scripts may use what it does not have.

- It deletes folders without `-r`, and it never asks.
- Other options, such as `-i` or `-v`, are errors. Nothing is deleted then.
- What the background could not delete is told by the next start, whatever that is for. It is still there, as `.amyrm-…` next to its
  old place. `--wait` says it at once.
- If amyrm's own notes are in a folder that you delete, it works as with `--wait`. Burying such a folder is refused.

## How it stays safe

- **Nobody can lead it out of the tree.** Each folder is opened from the open one above it, never through a link, and what is in it is
  deleted from there. No path is used twice. So swapping a folder for a link meanwhile changes nothing: that was
  [CVE-2022-21658](https://blog.rust-lang.org/2022/01/20/cve-2022-21658/) in Rust's `remove_dir_all`.
- **Other disks stay.** What is mounted in the tree is left alone and reported, on Linux also a folder that `mount --bind` put there.
- **A crash leaves nothing behind.** Before anything is renamed, a record of it is written to `~/.local/state/amyrm`, or below
  `XDG_STATE_HOME`. The next start of amyrm goes on with records that nobody works on. It only deletes what is in one, has the name that
  only this record can have given it, and is still the same folder on the same disk.
- **Nothing is copied or replaced.** `--bury` moves things into the same folder. On another disk they stay next to their old place under
  another name. If something new has the old name by now, `--undo` picks another one and says which.

The tests swap folders for links for a minute, kill both processes at random moments, build random trees, and nest folders 2,000 deep
with only 40 files that may be open. Everything outside has to stay the same to the byte.

| File | |
| --- | --- |
| `main.amy` | the command |
| `options.amy` | reads its words |
| `refusal.amy` | what is refused; it has no effects, so that each rule can be tested without a program that deletes |
| `target.amy` | looks at the paths before anything happens |
| `tree.amy` | deletes folders on several threads |
| `behind.amy` | renames, and leaves the rest to a second process |
| `journal.amy` | the records, and what a crash has left |
| `bury.amy` | `--bury`, `--undo`, `--buried` and `--empty` |
| `system.amy` | the calls of macOS and Linux that Amy's `fs` does not have |

## How it works

1. **A few files are deleted directly.** Giving the work to another process costs about as much as deleting 20 files. So it deletes up to
   24 things itself, and only then hands over. Files from 64 MB on are handed over too: a Mac takes about 7 ms for each GB.
2. **The rest is renamed** in the same folder, which is always the same disk, and needs no right that deleting does not need.
3. **The work is shared by parts of folders**, not by folders: one part is what a single read gives, up to 16 KB of names. While one
   thread deletes these, another can read on, so one huge folder is shared like many small ones. Who ends the last thing in a folder
   removes it and goes on with the one above. Nobody waits.
4. **The system is asked little.** Reading a folder already says what is a folder, so there is no `stat` for each file. Deleting 10,000
   files takes 107 allocations and 0.2 MB of live memory.

## Not known yet

How fast it is on Linux: it was tested there, but not measured. Also network disks, and iCloud folders whose files are not on this Mac.
If Time Machine has a snapshot of the disk, the space is free only when that is gone, as with `rm`.
