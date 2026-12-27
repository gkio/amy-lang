# Performance: what was found, what helped, what is left

What was learned about the speed and memory of Amy when ten areas of it were searched for costs of ten times or more, on 25 December 2026:
texts, memory, network, data structures, generated code, windows, files, threads, start and compiler, and whole programs. Read it before you
make something faster, so that you do not search where others have searched, or build what was tried and dropped.

- [In short](#in-short)
- [How to find a large cost](#how-to-find-a-large-cost), and [what misled us](#what-misled-us)
- [The causes behind the findings](#the-causes-behind-the-findings)
- [Decisions](#decisions): what was changed, what was rejected, what it costs
- [Open](#open): found, not fixed, each with a program that shows it
- [Tried and dropped](#tried-and-dropped)
- [Measured and fine](#measured-and-fine)
- [Never checked](#never-checked)

Other places: [speed.md](research/speed.md) has earlier work on JSON, floats and sound. [BENCHMARKS.md](../BENCHMARKS.md) compares with other languages.
[ARCHITECTURE.md](../ARCHITECTURE.md) says how things work now. The [skill](../.agents/skills/amy-lang/references/tools.md) has the commands of the profiler and a
table of habits that cost time in Amy programs.

**Numbers** come from an M1 Max with macOS 27 or a shared Linux server (x86-64), both in use by others. Trust how a cost grows and large ratios. Differences below 20 % mean
nothing unless the text says how they were confirmed. "M cycles" is for the whole program, of which 5 to 6 are its start.

## In short

- **The loops were fine. The growth was not.** 46 array kernels are within 1.1 times of C with the same checks, except indirect reads (1.36), and later [loops over pixels](#llvm-knows-that-a-length-is-never-negative). All large costs were work that was
  repeated for each step: a copy of a whole text, a walk over all tasks, a layout of all children.
- **Such a cost hides at small sizes.** 4 levels of boxes were fast and 12 took 285 ms. Measure at three sizes, each four times the last. Four times the input and sixteen times the work is a
  finding, however small the numbers are.
- **The profiler names the line that suffers, not always the cause.** For nested boxes it blamed a comparison. The cause was a cache with 6 places for 18 questions.
- **Searching for speed finds wrong results too:** eight bugs came up on the way, see [below](#wrong-results-that-came-up).

## How to find a large cost

1. **Find a floor first:** the same work in C, Go, Rust or Bun, or in Amy written around the library. "Slow" means slow against a floor.
2. **Run three sizes**, n, 4n and 16n. `amy profile grow app.amy -- small -- large` finds loops that grow faster than the input.
3. **Try bad inputs:** all equal, sorted, reversed, one line of 10 MB, keys that somebody chose, a client that never reads, 10,000 idle connections, one processor.
4. **Prove the cause** before you fix it: write the fast version by hand, or change one constant in the library, and see the cost go away. Reading the code is no proof.
5. **Measure the ceiling:** how much is gained if this cost is gone altogether? A compiler without any bounds checks was at most 5 % faster, so no analysis that removes them can be worth more.
   But look at a ceiling again with other programs: in those, LLVM knew how long the arrays are. Where it does not, [one check](#llvm-knows-that-a-length-is-never-negative) can stop it from handling many items at once.
6. **Fix one thing.** Then try what the fix could make slower: empty, one item, eleven bytes, nothing that fits.
7. **Keep it so** with a count, not a time: allocations, copies, boxes laid out (`screen.boxes()`), calls of the system.

### What misled us

| Trap | What to do |
| --- | --- |
| Times on a busy computer or in a container | Count instead: allocations, bytes, system calls, `sched_yield`, rounds of loops (`--collect counts`). Counts are the same on each run |
| A busy Mac moves programs to its slow cores, which need more cycles for the same work | Compare in turns, take the least, look at instructions too |
| The same machine code, 15 to 20 % slower on x86-64, because loops moved in memory | Compare `amy ir` first. `amy profile compare` says `layout` then |
| The length of the environment moves the stack: 143 to 208 M cycles for one program | Run with several lengths. `amy profile compare` gives each round another one |
| Fewer instructions, and yet slower, or the other way round: one that waits for memory counts as much as any other | `benchmarks/instructions.py` also estimates cycles, with what misses a cache |
| Two measurements at once | One at a time on a computer, with a lock if several people or agents work there |
| `--collect waste` said 1 needless copy where 6.2 GB were copied: a slice is not a "whole copy" | Look at `allocated_bytes` and `copied_bytes` in `--collect memory` too |
| A map with whole numbers in a row as keys takes at least 1.3 times as many instructions in 2.5 to 9 % of the runs, at worst 31 times, with the same build: the random numbers of its hashes are others in each run | Put the same fixed numbers into `findSecrets` of both builds |
| Peak memory looked the same with one thread, and was 25 MB more with ten | Compare with ten threads and a large input before you believe a gain |
| All tests were green and the first version was wrong or slower for constant and very short texts | Try worst cases by hand after each gain, before you push |
| Three editors "scrolled" with 60 of 60 answers, and none had moved: a cursor that blinks makes new pictures too | Look at the last picture of each program. Count only pictures whose text changed |
| The median of typing was the same, 20 ms, while 35 of 80 letters came too late | Count the answers that are late or missing, not only the middle |
| A fix that is fast on ARM and 30 to 55 % slower on x86-64 | Check both. No branch is not always better than a branch |
| A text of 150 KB, written again and again, was 7 times faster. One of 8 MB only twice: the processor had learned the first one by heart | Measure code with branches on an input that is large and real, too |

## The causes behind the findings

Ten causes explain nearly all findings. Look for them first.

| Cause | Where it was | How to notice it | What helps |
| --- | --- | --- | --- |
| **A whole text is copied for each step**, and nothing says so | `` t = `${t}${x}` ``, `const text = this.text`, `rest = rest.slice(...)`, `return this.text` | `copied_bytes` grows with the square of the input | borrow, or append in place |
| **The cost depends on all there is**, not on what was asked | cancelling a group looked at all tasks, a grid cell at all cells, `throw` at all frames | one operation gets slower while something unrelated grows | a list of only what matters, or a limit |
| **What is gone is passed again and again** | deleted entries at the start of a `Map`, workers of tasks that are over | slower the longer a program runs | remember where the living begins, take out what is over |
| **A cache that is a little too small** | 6 answers for a box that is asked 18 questions | exponential in the depth | first ask fewer different questions, then keep all answers of a pass |
| **A value is worked out at each use** | constants made of constants | twice the time for one line more | work it out once for each type |
| **One lock for different things, or a lock that spins** | maps took the lock of the output, which spun while somebody wrote | processor time with nothing to do, 8 threads as slow as 1 | look before you lock, sleep after some tries |
| **The other side waits for an answer** | `curl` waited a second for `100 Continue` | a round number of milliseconds, whatever the size | read what the protocol asks for |
| **Asking again although nothing changed** | the equalizer listed all programs once per second until the first sound came | work at a steady pace while nothing happens, and changes that are seen late | `changed` of `"ui"`, or the event of the system, and sleep until one moment if there is a limit |
| **A buffer stays as large as it ever was** | idle connections, empty files | memory for each item far above its size | let go above a limit, ask for the exact size |
| **LLVM cannot see that something is allowed** | one bit in memory for a `bool`, a read behind a condition | the same loop with `u8` is ten times faster | write it in the form that Clang and rustc use |

## Decisions

Each says why, what was decided, what was not taken, and what it costs. The pull request has all measurements.

### The space between two tags is a mark, and no node

- **Why:** a list of 1,000 rows with tags took 1.27 ms for each pass, and 0.95 with functions. The body had 6,000 nodes instead of 4,000: each line end between two tags is a space in HTML, and was a text of its own.
- **Decision:** the element before it notes that a space follows, and only a layout with lines looks at that. Lines also end only where there is a space now, so a full stop stays with its word.
- **Not taken:** to leave out spaces with a line end, as JSX does. Two buttons below each other in the source would touch.
- **Numbers:** 300 passes, in turns, on an M1 Max: 3.31 G instructions with tags and 3.52 G with functions, 0.27 and 0.29 s, 14.8 MB each.
- **What it costs:** programs without tags need 3 % more instructions than before, in the same time and memory, and compiling a program with a window 5 % more. Others compile to the same code.


### AmyGit looks at each folder once, and unpacks commits before it knows their order

- **Why:** of 1.05 s for `git status` with 50,000 files, 0.97 were one thread that walked through all folders for new files, after others had asked about each tracked file. `git log --oneline` unpacks one commit after the other.
- **Decision:** the index names all folders, so they are the list of work, with nothing to find out level by level and no lock. One `getattrlistbulk` for a folder answers what is changed, gone and new. For the history, only the order
  needs one thread. Packs keep commits next to each other, so all threads unpack them and write their lines first. A wrong guess costs time only.
- **Floor:** a C program that only walks over these folders takes as long as `amygit status`.
- **What a fair comparison found:** with a commit-graph, `git rev-list --count` needed a tenth of the processor time of our first version. It never unpacks a commit. Now neither do we.
- **Not taken:** to stop unpacking behind the subject of a commit. About a quarter less, but the checksum is at the end, and a damaged commit would look whole. Also listing folders for `-uno`: with nothing new to find, a question for each file costs less.
- **No gain:** in the decoder, tables of 9 or 11 bits instead of 10, no index checks while making them, and sorting codes without a branch. Making tables is 40 % of the time for texts of 700 bytes, and stays that.
- **Numbers:** in the [README of the app](../apps/git/README.md).

### `amygit status -uno` asks from the current folder, not from an open one

- **Why:** it took 12 % longer than git and 15 % more time in the kernel, for the same 50,001 questions on half as many threads. All threads named the files from one open folder (`fstatat(root, path)`). For that,
  macOS looks up the descriptor and takes and gives back a reference to that folder, each time under its lock ([`nameiat`](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/vfs/vfs_syscalls.c)), so ten
  threads wait for one another. An open folder for each thread does not help, since the lock belongs to the folder and not to the descriptor. Git goes to the worktree and uses `lstat`.
- **Decision:** go to the worktree as git does, and back at the end, since the real git may have to run from where we were. The rest of `status` names its files the same way.
- **Floor:** a C program with nothing but these questions, 10 threads, medians in turns: from an open folder 62.8 ms (311 in the kernel), the same with one for each thread 61.2 (303), from the current folder 49.5 (236).
- **Not taken:** `pthread_fchdir_np`, a current folder for each thread: 49.6, and it is no public function. 6, 8 or 20 threads: 54.9, 50.3 and 49.9 ms. As many parts as threads, as git has them, instead of 384 files each: 52.9. Opening each
  folder and asking for bare names, or `getattrlistbulk`: 76 and 48 % more time in the kernel than `lstat`.
- **Also fixed:** a relative `core.excludesfile` starts at the worktree, also when `status` runs in a folder of it.
- **Numbers:** 180 rounds in turns, git 67.1 ms: 79.9 → 61.4 ms, in the kernel 292 → 229 ms. Plain `status` opens only folders, of which there are few: the same.
- **Also for `-uno`:** folders are only put together for those who look for new files. 408 rounds in turns: 1.2 ms less of 56.6, and the peak of live memory 7.4 → 6.4 MB. And a path goes to macOS
  as it is in the index, where git writes a zero behind it: 58,200 → 8,204 allocations and 2 ms less processor time outside of the kernel, which is too little to see in the time.
- **No gain that repeats:** parts of 48 or 120 files instead of 384: 0.8 ms more and 0.9 less in 322 rounds.
- **All together** in 314 rounds: git 60.6 ms, before 69.9, now 53.0. In the kernel 314, 344 and 257 ms. About 4 ms are left to the C program.

### AmyBuild plans its chunks with one bit for each module ([#45](https://github.com/gkio/amy-lang/issues/45))

- **Why:** for each `import()`, two tables say which modules it needs and which are there already. With a byte for each module they were the largest memory of a build with thousands of `import()`s, and
  comparing them the largest part of its time.
- **Decision:** rows of `u64`. `there & (reach | there)` handles 64 modules at once, as LLVM's `BitVector` does.
- **Numbers:** 8,000 `import()`s 1,856 → 977 ms and 195 → 84 MiB, 4,000: 485 → 219 ms and 66 → 47 MiB, medians in turns. Below 1,000, and for a real app with 60 chunks, nothing changes. Same files.
- **Still open:** each `import()` is compared with all others, so the time still grows with the square.

### AmyBuild leaves out what nobody uses, in smaller pieces ([#45](https://github.com/gkio/amy-lang/issues/45))

- **Why:** the largest gap to Vite was not how names are shortened but what was kept at all: three real apps had 22 to 34 % more JavaScript and up to 2.5 times the CSS. Comparing bytes per package through the source
  maps of both builds named the causes: one `const a = 1, b = 2, …` with hundreds of names, kept for one of them, modules sent on with `import * as z` and `export { z }`, and CSS modules whose names nobody used.
- **Decision:** each variable of a declaration at the top is a part of its own, `z.a` follows `a` through any number of modules, and a CSS module comes with the first name that is used.
- **Numbers:** JavaScript 3.6 % smaller to 2.0 % larger than Vite's, CSS 4 % smaller. Time and memory of the builds stay the same, and so do the files of the generated projects.
- **Still open:** with gzip up to 5 % larger than Vite's.

### AmyBuild finds the names of a CSS module by a map

- **Why:** for each class in a sheet, `Reader.local` compared all names before it, `composes` went through all classes again, and each word of an `animation` through all `@keyframes`.
- **Decision:** a map from the name to its place in the list, which keeps the order. `composes` goes from the classes of its rule straight to their places.
- **Cost:** two maps for each sheet. 2,000 sheets with two classes each take 3 % more instructions and no more time.
- **Numbers:** M instructions of a whole build with one sheet, before and after: 5,000 classes 1,374 → 179, 20,000: 17,698 → 652, 80,000: 326,387 → 2,591 (22.5 → 0.2 s of processor time). With `composes` in each of 20,000: 124,453 → 798. The files are the same.

### AmyBuild looks into a large `export *` file once

- **Why:** for each import from a file with an `export *` for each component or icon, `lookup` asked every one of these modules whether it has the name.
- **Decision:** a file with more than eight `export *` gets a map: each name behind them, and the only module that has it. A name that several modules have, or that competes with a module for Node, is still looked up one by one, so the rules for
  ambiguous names are as before, which are also those of Rollup. esbuild collects the names of all such files too.
- **Not taken:** a map for every `export *`. In a chain of files that send each other on, each would list all names behind it.
- **Cost:** 1 MB more at the peak for 5,000 modules, of 57.
- **Numbers:** M instructions of a whole build, before and after: 2,500 modules 2,747 → 1,595, 5,000: 8,333 → 3,881, 10,000: 28,227 → 11,752 (4.7 → 2.5 s of processor time). 10,000 with their names written out take 10,400. The files are the same.
- **Still open:** the development server does the same search in `find` of `link.amy`. A circle of `export *` with more than one way round takes exponential time, as before: six small files 7 s.

### Sass is compiled without a tree of the result ([#45](https://github.com/gkio/amy-lang/issues/45))

- **Why:** compilers for Sass run a sheet into a tree of CSS and print that, since `@media` and nested rules move out of the rule around them. That is one object for each rule and property.
- **Decision:** the result only needs to know which blocks are open. Each property asks for its place, and the difference to what is open is closed and opened. Values without Sass in them, nearly all,
  are found while parsing and copied as text. A file that many sheets share is parsed once and only read afterwards.
- **Not taken:** `@extend`, which changes rules that were written before and would need the tree. It is an error.
- **Cost:** nested queries are not joined into one, which browsers read just as well.
- **Numbers:** 550 sheets on one thread, with reading them: 14 ms, grass (Rust) 60, native Dart Sass 262. Without reading 3.2 ms, so that is where any further gain would be.
- **No gain in time:** exact room for the list of nodes. It saved 5 % of the allocated bytes.

### AmyBuild copies `public` without having it in memory

- **Why:** `amybuild build` read all files of `public` before it wrote the first one. So 500 MB of videos took 508 MB of memory, and each byte went through the program twice.
- **Decision:** `copyFile` in `"fs"`. On the disk of a Mac, a new file shares the content of the old one (`clonefile`), and nothing is read or written. Everywhere else it reads and writes a megabyte at a time. AmyBuild remembers where a
  file is, and copies it when it writes the result.
- **The old way in every doubt:** a clone also takes over rights, dates, flags and notes of macOS. So only a file with the usual rights and without flags is cloned, the notes are removed and the date is now. If there is a file already, if it
  is on another disk, or if the disk cannot do it, the content is written.
- **Not taken:** clones of small files. One takes 0.2 ms at any size, which is as much as writing half a megabyte, and with 3,000 small files on many threads the build took twice as long. So they begin at a megabyte, and AmyBuild
  still reads files below 64 KB at once. Pieces of 64 KB, as `File.read` gives them, took up to 1.4 times as long to write as the whole file. `FICLONE` on Linux: only btrfs, XFS and few others have it.
- **Numbers** (M1 Max at load 200, old and new in turns, the least of 4 runs, `public` with 500 MB in 100 files): into a new folder 0.15 → 0.02 s and 508 → 5 MB, over the last result 0.14 → 0.06 s and 508 → 32 MB. 300 files of 400 KB:
  0.10 → 0.05 s and 128 → 16 MB. 3,000 files of 2 KB: the same. All files are the same, and so are their rights.

### Sass CLI indexes discovered import paths

- **Why:** Looking up an import scanned the list of every source file seen so far.
- **Decision:** Keep the ordered file list and index exact paths by file ID. Resolution and evaluation order are unchanged.
- **Measured:** For a full 4,000-import CLI run, Linux x86-64 took 38.8 to 20.2 ms and Apple Silicon took 198 to 169 ms. Ten alternating samples after two warm-ups. Small controls were noisy; CSS and error output were identical.

### Sass looks at a map where it is

- **Why:** each `map.get($theme, key)` copied the whole map twice: when the variable was read, and when the arguments became the list for the built-in function. So a use cost as much as the theme is large.
- **Decision:** `map.get`, `map.has-key`, `map.keys`, `map.values`, `nth`, `length` and `index` look at their first argument where it stands, if that is a variable. All built-in functions get their arguments moved, not copied.
  If a later argument calls a function of the sheet, that could assign the variable, so then it is copied as before.
- **Not taken:** a table of the keys. The search for a key still passes all before it, since `1in` and `96px` are the same key, and a copy of the map would have to copy the table too.
- **Still copied:** a map that is given to a mixin or a function of a sheet, or that `@each` goes through, and the inner map of `map.get(map.get($theme, colors), primary)`, once.
- **Numbers:** M instructions, M1 Max, with the same CSS. The least time of runs in turns fell from 55 to 8.7 ms for the first row, and from 15.1 to 0.43 s for the third.

| | Before | After |
| --- | ---: | ---: |
| 300 keys, 5,000 uses | 630 | 91 |
| 1,000 keys, 5,000 uses | 1,947 | 191 |
| 16,000 keys, 16,000 uses | 98,497 | 6,571 |
| 300 keys in an inner map, 5,000 uses | 1,204 | 377 |
| `nth` in a list of 300, 5,000 uses | 313 | 45 |
| 3 keys, 20,000 uses among other functions | 511 | 459 |

### `calls` reads a value in brackets once, also if it could have been an arrow function

- **Why:** `(a = b` can start parameters or a value. The parser tried parameters first and then read the same again as a value, also inside of that try, so each level of brackets doubled the work: 22 of them, in 90 bytes, took 12 billion instructions.
- **Decision:** names with and without `= value` are read once and noted as both. What follows the `)` decides which of the two is taken back, as in acorn and esbuild. All other tries (types, patterns, `async`, `a ? (b) : c => d`) remember
  where there was no arrow function, as TypeScript does. Types in templates are passed by without looking at what they are, since a look ahead doubled there too.
- **Not taken:** only remembering. It is a few lines, but still reads each level once for each level around it: 789 M instructions for 1,000 levels and 12,716 M for 4,000.
- **Cost:** a small map for each file that has such brackets, 1 % more allocated bytes. Ordinary code takes the same time.
- **Numbers**, instructions of the whole program, of which about 12 M are its start: 18 levels 755 → 13 M, 22 levels 11,892 → 12 M, 1,000 levels 14 M, 4,000 levels 21 M.

### Equal parts of a key do not cancel each other out ([#81](https://github.com/gkio/amy-lang/pull/81))

- **Why:** the hash of a key `[i, i]` was `mix(hash ^ next, ...)`, a product with 0 for equal parts. All such keys had one place in the map. Who can choose the keys of a server could use
  that without knowing the random numbers that should prevent it.
- **Decision:** each part gets a random number of its own first: `mix(hash ^ secrets[1], next ^ secrets[0])`, as in foldhash and wyhash.
- **Not taken:** one random number instead of two. `null` has the hash 0, so `[null, i]` or `[i, null]` would all be the same.
- **Cost:** one more `eor` for each part.

| 64,000 keys, M cycles | Before | After | `[i, i + 1]` |
| --- | ---: | ---: | ---: |
| `[i, i]` | 12,245 | 12.3 | 12.2 |
| two equal texts | 29,295 | 25.0 | 23.5 |

### Unlucky random numbers for hashes are drawn again ([#200](https://github.com/gkio/amy-lang/pull/200))

- **Why:** a whole number is hashed with one multiplication by a random number, so from one key to the next with the same distance, the place moves by a fixed step. If that is close to 0, a
  half or a third of all places, for example, the keys crowd in a few parts of the map. With keys in a row this was so in 3 to 10 % of the runs, chosen by chance at the start. foldhash and wyhash
  multiply in the same way. foldhash forces three bits, wyhash takes primes of which each byte has four bits. Neither looks at this step.
- **Decision:** `spreads` calculates with Euclid's algorithm after how many keys a place comes back to less than two from the first, for 8 usual distances (1, 2, 4, 8, 10, 16, 100, 1000) and maps
  with 128 to 4 million places. If these are too few, `findSecrets` draws again. The web version does the same.
- **Not taken:** the lowest or highest bits as the place, which are unlucky as often. Going on somewhere else after 8 or 16 places that are taken: that cures all distances, but usual lookups took 5
  to 20 % more cycles, and maps with a million keys in a row up to 57 %. Stricter limits: they keep 2 to 3 % of the numbers and take 50 µs.
- **Cost:** about 10 µs, once in each program that has a map. Lookups are the same code. 3 of 4 numbers are thrown away, so 61 of the 63 random bits of this one are left, and the other number keeps all.
- **Still open:** other distances, such as 24 or 3,600. Calculated for 17 of them and 2,040 keys: more than 3 places for each key with 2.2 instead of 3.2 % of the numbers, more than 20 with 0.1 instead of 0.3 %, but the worst are still hundreds.
- **Numbers:** 400 runs each, those that needed more than 1.3 times the usual instructions, and the worst: lookups 10 % and 49.5 times → 0.2 % and 1.3 times, a cache 4 % and 3.2 → 0 and 1.3, a queue
  3.5 % and 3.3 → 0 and 1.2.

### A map remembers how many of its first entries are gone ([#97](https://github.com/gkio/amy-lang/pull/97))

- **Why:** a `Map` keeps its order, so a cache drops its oldest entry with `for (const [k, _] of m) { oldest = k; break }` and `m.delete(oldest)`. Each such loop passed all entries that were deleted before.
- **Decision:** `_gone` counts the deleted entries at the start. `delete` moves it on, `_rebuild` and `clear` set it back.
- **Not taken:** choosing the next entry without a branch. It cost 30 to 55 % on x86-64 for maps with holes everywhere.
- **Cost:** no memory, since `_used` gave half of its 8 bytes. `delete` takes 1.5 to 4 % more instructions.
- **Numbers:** a cache of 256,000 entries 15.9 → 0.54 s. Taking all of 320,000 out, one after the other, 20.0 → 0.08 s. Bun has the same trap.

### A loop over a map passes deleted entries in one step ([#187](https://github.com/gkio/amy-lang/pull/187))

- **Why:** `_gone` (above) only helps until the first entry that is left. With one old entry that stays, such as one in use in a cache or a stuck job in a queue, each short loop passed all
  deleted ones behind it again.
- **Decision:** `_deleted` has a number for each entry instead of a `bool`. The first and the last of some deleted ones in a row say how many these are. `delete` joins a new one with its
  neighbours, which takes the same time however long the row is.
- **Not taken:** leaving out `_gone`, since the first row says the same: no gain. Making `_deleted` with its whole size at once: 10 to 20 % more instructions. Adding the length of the row to
  `_gone` without a loop: up to 20 % more cycles for a cache, since the processor waits for the number. Calling `_next` there: `delete` got too large to be put in line, 15 % more instructions.
- **Cost:** 3 more bytes for each entry of a map that lost one: 29.4 instead of 26.2 MB at the peak for 1 million `i64` with `i64`. Queues and caches that go on for long allocate 1.5 times the bytes, as often as before.
- **Numbers:** a cache with one entry in use, cycles for each step with 1,000, 4,000, 16,000 and 64,000 entries: 854, 3,301, 13,249, 42,982 → 48, 64, 85, 97. Loops over maps with
  2 % and 50 % holes take 29 and 46 % fewer cycles, those without holes the same. `delete` and `set` stay within 3 % in instructions.

### `sort` merges what is in order already

- **Why:** `sortBy` counted how many items at the start are in order, and used that only if it was all of them. So "newest first" for data in the order of time, and sorting again after a `push`, cost as much as random order.
- **Decision:** as long as the next part rises or falls for long enough, it is kept, or turned round, and merged with those before it. Once one is too short, all the rest is sorted as before and merged. "Long enough" depends on the number of items, so
  there are never more merges than a sort has rounds.
- **Not taken:** finding such parts anywhere, as driftsort of Rust does. It takes three times as much code, and each `compare` has a copy of its own. So a few items in the wrong place in the middle still cost a whole sort.
- **Cost:** about 700 bytes of machine code for each `sort`, 0.5 % of AmyBuild. Random order takes the same calls of `compare`, and the same time within 3 %.
- **Numbers:** 100,000 items, M1 Max in use, the least of 30 rounds in turns. The calls are exact.

| | Calls of `compare` for an item | ns for an `i64` | ns for a struct |
| --- | ---: | ---: | ---: |
| falls | 18.7 → 1.0 | 14.5 → 0.8 | 29.0 → 1.7 |
| two sorted halves | 26.7 → 2.0 | 22.3 → 0.8 | 43.7 → 1.9 |
| in order, 1 % more behind | 16.6 → 2.1 | 13.8 → 0.8 | 25.8 → 1.6 |
| random | 17.7 → 17.7 | 17.8 → 18.0 | 33.6 → 33.7 |
| in order, 1 % anywhere else | 15.6 → 15.6 | 13.5 → 13.5 | 25.5 → 25.6 |

### `sort` compares instead of subtracting

- **Why:** numbers took 1.4 to 1.5 times as long as in Rust. Up to 64 items there was no difference, so it was the loop that splits a part in two. It counts the items that are less, and with `(a, b) => a - b` LLVM takes that bit from the sign of the
  difference: `add x, x, d, lsr #63`. This takes two cycles on Apple's processors, and each item waits for the one before. After a comparison it is `cinc`, which takes one. The loop alone: 0.63 ns for an item, and 0.39.
- **Decision:** in an arrow function that is written as the argument of `sort`, the checker makes a comparison of `a - b` if that is the result (`compare_differences`). This also corrects the order: `[2147483647, -5, 3, -2147483648, 0]` was not sorted at all,
  since the differences did not fit into an `i32`. And the item to compare with is read once for each part, not for each item: LLVM cannot know that writing to `spare` leaves it as it is.
- **Not taken:** five other ways to write the loop with a difference, such as two pointers or writing to both ends. All took 0.66 to 0.80 ns. Declaring that the difference never overflows (`nsw`) gives the fast loop too, but if it does overflow, anything may happen.
- **Cost:** a function that is passed by its name, as in `xs.sort(byAge)`, still subtracts.
- **Numbers:** `i64` in random order, ns for an item, M1 Max in use, the least of 3 in turns.

| Items | Before | Now | Rust, `sort_by` |
| ---: | ---: | ---: | ---: |
| 20 | 2.8 | 2.8 | 2.5 |
| 64 | 4.7 | 4.1 | 6.1 |
| 1,000 | 8.9 | 6.6 | 6.3 |
| 100,000 | 16.2 | 12.3 | 12.0 |
| 1,000,000 | 20.2 | 15.2 | 14.1 |

### Deleting from a small map asks for no memory again and again

- **Why:** a map with ten texts took 13.9 ns for each entry that was deleted, more than Bun. The numbers that say which entries are gone grew in steps, and at a quarter of its entries the map was built again, for a handful of them.
- **Decision:** these numbers get their room at once (`_coverAll`), and a map that never held more than 16 entries is not built again for being too empty. A loop passes deleted entries in one step anyway.
  `_coverAll` is a function of its own, so that `_mark`, which each `delete` runs, stays short.
- **Numbers:** M1 Max in use, the least of several in turns, ns for an entry. Ten texts, deleted from 10,000 maps: 13.7 → 11.0 with the first change, and 7.6 with both. In `benchmarks/collections`, ten numbers: 9.5 → 4.8.
- **Cost:** in the same benchmark, deleting 10,000 numbers looked 4 to 10 % slower in most rounds, but no slower in a program of its own, and with the same number of instructions. Two other ways to
  reserve the room did not change that, not even one that does nothing for large maps, so it probably is where the code lies in memory. That is not proven.
- **Not a gap:** finding texts. Bun was ahead by up to a fifth only because it keeps the hash in the text object and the benchmark looked up the same objects again. With texts that were just made, it takes 5 to 11 times as long as Amy.

### Maps do not wait for the output (5ad7c9e, tests in [#91](https://github.com/gkio/amy-lang/pull/91))

- **Why:** each map that grew took the lock of the output, only to see whether the random numbers of the hashes were there. 8 threads that made maps were as slow as one.
- **Decision:** an atomic load first. The lock is only taken by who makes the numbers.
- **Numbers:** 400,000 small maps with 8 threads 1.18 → 0.42 s. `sched_yield` was called 1.6 million times, now never.

### Small maps take their memory from Amy's own pages ([#179](https://github.com/gkio/amy-lang/pull/179))

- **Why:** each map asked the system for its entries and its places, and gave both back, while arrays and texts up to 1 KiB have long had boxes from the pages of their thread. For a map with one entry that was more than half of the time.
- **Decision:** `_rebuild` and `drop` use `takeBox` and `freeBox`, as arrays do, so another thread can free a map too. Blocks over 1 KiB still grow with `realloc`. If the number of places stays the same, a map only empties them and takes no memory at all.
- **Emptied maps:** `clear()` on an empty map does nothing now. A map whose entries need at most 1 KiB keeps its memory when it becomes empty, since often as many come next. Larger ones still give it back.
- **Cost:** a million entries take the same time, and a million live maps the same memory. An emptied map can keep up to 1 KiB for entries, and its places.
- **Numbers:** one map for each round, M cycles: 3 million with 1 number 308 → 144, 1 million with 10 numbers 530 → 224, 3 million with 1 text 361 → 181, 1 million with 10 texts 715 → 369. For each round, cycles: `clear()` of an empty map 96 → 2, add one and delete it 130 → 28, `clear()` and add 10 568 → 71.

### Texts are extended in place, however it is written ([#83](https://github.com/gkio/amy-lang/pull/83))

- **Why:** `t += x` and `t = t + x` appended in place. `` t = `${t}${x}` `` and `a[i] = a[i] + x` copied the whole text at each step, and ESLint's `prefer-template` rewrites the first form into the second.
- **Decision:** a template that starts with the place it is assigned to appends too, also through arrays. While the parts are worked out, the checker holds a borrow of the text. If a part changes the text, that
  borrow becomes a copy by the usual rules, so nothing new decides what is safe.
- **Cost:** some code that changes a text while it extends it is right now, and slower. One rare form of it no longer compiles.
- **Numbers:** 64,000 steps 1,490 → 5.7 M cycles, 4 allocations instead of one for each step.
- **Still copies:** `t = (t ?? "") + x`, `xs.reduce((out, x) => out + x, "")`, `t = x + t`. The skill says what to write instead.

### `m.set(k, (m.get(k) ?? d) + x)` looks once and extends the value ([#214](https://github.com/gkio/amy-lang/issues/214))

- **Why:** it is how people who know JavaScript count and collect. It looked for the key twice, and copied the whole text at each step.
- **Decision:** the checker (`update.rs`) makes `m.getOrInsert(k, d) += x` of it, if both maps and both keys are written the same and call nothing, and `d` is a text or a number as
  it stands. `x` comes first, so that nothing is added if it fails. The map is borrowed until then: if `x` changes it, the ownership checker says so and the line stays as it was. So
  nothing new decides what is safe, as for `t = t + x`, and the same programs are refused, with the same messages.
- **Checked with** 400 random programs, compared with the compiler before: 7,553 places used it, and all printed the same. Without the borrow, 20 of 40 did not. Trying it by hand had missed
  a line that compiled and should not have.
- **Not taken:** `/` and `%`, which can fail after `x` has its value, as in Go. Keys that are put together, as in `` `${a}-${b}` ``, since a function that writes a part could do more, and
  keys written as `{ x, y }`. `const old = m.get(k) ?? d` in the line before: one has to know that nothing uses `old` later, and no program here has exactly that.
- **Cost:** a text that grows has up to twice the room it needs, as after `+=`.
- **Not faster:** a key that is a variable with a struct or an array whose parts have the type of the value, as in `Map<Point, i64>` with whole numbers in `Point`. `getOrInsert` could return a
  part of such a key as far as the types say.
- **Same as by hand:** all numbers below are those of `getOrInsert(k, d) += x`. Instructions are the least of five runs, bytes come from `--collect memory`.

| | Before | After |
| --- | ---: | ---: |
| a million times `+ 1` for 1,000 whole numbers as keys, M instructions | 73.1 | 47.5 |
| the same with words as keys | 197.3 | 96.5 |
| 1,000 pieces into 4 texts, KB allocated | 3,657 | 25 |
| 4,000 | 62,985 | 99 |
| 16,000 | 1,056,288 | 394 |
- **Still copies:** `m.set(k, (m.get(k) ?? "") + x)`, `t = x + t`. The skill says what to write instead.

### A text that is returned longer keeps its memory ([#215](https://github.com/gkio/amy-lang/issues/215))

- **Why:** `words.reduce((out, w) => out + w + " ", "")`, `t = (t ?? "") + x` and `out = add(out, x)` with `own text` copied all that was there, in each step.
- **Decision:** where a function returns `a + b` or a template, and `a` belongs to it, `a` is moved and `b` goes behind it. `b` must not use `a`, no borrow of `a` may be in use, and an error in `b` must not lead to a `catch` of this
  function. For the ownership pass this is a move like any other, so a mistake there is refused or copies. `reduce` gives its function the result so far to keep. If that is the name of a function that only borrows it, it still does.
- **`t = (t ?? "") + x`** goes the way of #83: the parts are worked out while `t` is borrowed, then `t` becomes the text after `??` if it is `null`, and the parts go behind it. So it works for fields, items and outer variables too.
- **Still copies:** `xs.values().reduce(...)`, where the function can be a part of a loop that runs again, `add(text, x)` without `own`, and `const s = a + b` at the last use of `a`, which is one copy and not one for each step.
- **Cost:** a text that is taken over keeps its spare room, as in any move.
- **Numbers:** 16,000 words, each of the three lines, bytes allocated: 3,028 → 0.78 MB, the same as `all += w + " "`; copied: 1,009 MB → 23 bytes. 50,000 words: 2,050 → 18 million instructions, 0.3 s → less than 0.01 s.

### A `throw` looks at 128 calls at most ([#89](https://github.com/gkio/amy-lang/pull/89))

- **Why:** a trace keeps 16 calls, but `addCalls` followed every frame to say how many it left out. An error that is caught at once in a deep recursion took time with the square of the depth, which nested input to a server can bring about.
- **Decision:** 128 frames, then "and at least 1 more call". A panic happens once and still follows all.
- **Cost:** the exact count in reports deeper than 128 calls. A shallow `throw` has 2 to 10 % more instructions.
- **Numbers:** 10,240 levels 57,950 → 386 ns for each. `null` instead of an error takes 12, so an error in deep recursion is still expensive.

### Type completion remembers visited types by identity

- **Why:** The completion pass searched an ever-growing list on each revisit.
- **Decision:** Reuse an interned-type set for membership, clearing it between containment queries. The field traversal and diagnostic order are unchanged.
- **Measured:** Full `amy ir` on 512 layered types: 3,370 to 408 ms on Linux x86-64 and 1,648 to 273 ms on Apple Silicon. Six alternating measured runs after two warm-ups. Recursive-type diagnostics were identical.

### What a program leaves unsaid is looked for in its own functions first

- **Why:** whether a function changes a parameter, or a text needs a copy, only shows while the code is checked. Then all of it was checked again, with the library: 9,304 functions for a program of AmyRepo that needs 146, in four rounds.
  A small program with one text to copy checked its 381 functions twice, nearly all of them from the library, where nothing ever shows.
- **Decision:** each round checks the functions of the program first, also those that only turn up while the library is checked, and ends there if something new came up. If that is nothing but texts to copy, only the functions around these
  are checked again right away. The last round still checks everything with all that is known, so nothing depends on the shortcuts being complete.
- **Not taken:** keeping the results of the last round for functions that nothing changed for. It would save up to another two thirds, but each question of the checker about something unsaid would have to be noted, also those behind its caches.
- **Cost:** none found. What is spared and what a function changes is only decided after a complete round, or texts would be copied for functions that nobody looked into yet.
- **Numbers**, million instructions of `amy ir`: `affected.amy` of AmyRepo 3,494 → 2,281, AmyKanban 802 → 643, AmyGit 938 → 803, `light.amy` 575 → 463, `log.amy` 275 → 212, `hello` the same. Of 1,308 programs in this repository, 1,307 get the same
  code. The other one copies one text less.

### One walk finds all types that contain themselves

- **Why:** a struct that holds a box of its own type, and a type without end, are found by going through what a type stores. The compiler did that once for each type, so types in layers (`struct S2 { a: S1[], b: S1 | null }`) cost the
  square of their number, or worse.
- **Decision:** one walk finds all circles, as Tarjan did it, without recursion. It does not go into types that were finished before, since those store only finished ones. After a mistake that need not be so, and it goes into all of them.
- **Not taken:** the one walk without leaving out what is finished. 512 layers then needed 832 million instructions, twice as many as now, and it still grew with the square, since each struct of a file is finished on its own, and real programs took 0.3 to 1.2 % more
  instructions.
- **Bugs that came up:** 3,000 random programs with types that hold each other, given to both compilers, found that the old one overflowed its stack for types without end if another mistake came first, or if two were found at once. Both are
  noted now, and all are named.
- **Numbers:** 512 layers 2,274 → 424 million instructions for `amy ir`. 2,048 layers 30,856 → 1,220 million, 16 → 0.15 s. Real programs are the same (3,502 million for AmyRepo), and so is the code for all that are valid.

### What only frees memory at the end of the program is left out

- **Why:** a program that builds data and ends freed each text and each box one after the other, right before the system takes all of it back at once. With 2 million structs that was 10 to 20 % of the cycles.
- **Decision:** the frees that come last at the top level are left out, up to the first thing from the end that somebody could notice: a `drop` of the program that does more than to free, a file, a group that waits for its tasks, or a
  function that was kept, since nobody knows what it took along. What comes before that is freed as before, or tasks that still run would have less memory. `crates/amy_checker/src/end.rs` does it on the finished program.
- **Only for ordinary programs:** not with `--sanitize`, which looks for leaks, not for `amy profile run`, which counts what is freed, and not for tests, libraries and pages, which go on after that.
- **Not taken:** the same for a function that is called last. Only one of our programs is written like that.
- **Cost:** none found. Rust and C++ free all of it, unless somebody writes `mem::forget`.
- **Numbers**, in turns on a busy M1 Max: 2 million structs with two texts each and a map, 2,991 → 2,624 million instructions and 1,625 → 1,462 million cycles (median of 7), as few as with `quit` in front of the end (1,471). Median of 11: `text` 230 → 218, `strings`
  128 → 124, `sort` 1,189 → 1,188.

### A long line is measured once, not for each check in it

- **Why:** an optimized program carries the piece of source that it shows when an index is out of bounds. For each check and each of the widths, the compiler looked whether all of the line is plain ASCII. If it was not, it made a text for
  each character. So a line with many checks, such as a generated table, cost the square of its length.
- **Decision:** the last line is kept with where each of its characters starts. The start and the end of a piece are found by halving, and only what is shown is made.
- **Cost:** 16 bytes for each character of one line, if it has anything but plain ASCII.
- **Numbers**, `amy ir` with the same result: 8,000 checks in one line 28,209 → 1,508 million instructions, 1.9 → 0.12 s. 2,000 with a few letters of other scripts 132,508 → 683 million, 6.9 → 0.05 s. AmyRepo 0.3 % fewer.

### A constant is worked out once for each type ([#93](https://github.com/gkio/amy-lang/pull/93))

- **Why:** the value of a constant was put together again at each use, with all constants in it. 32 lines like `const c3 = c2 + c1` took 48 s and 2.3 GB.
- **Decision:** inside of a constant, another one stays a name (`K::Constant`) until the types are known. Then its number is worked out once for each constant **and type**, since `c5 as u8` wraps elsewhere than `c5` as `i64`.
- **Not taken:** one number for each constant. It is wrong for constants without a written type.
- **Cost:** two maps in the checker. The IR of 457 programs is the same to the byte. Two others have such constants, and `clang` makes the same machine code of them.
- **Numbers:** the 32 lines take 0.1 s and 10 MB, as much as a program of one line.

### A list of constants is a part of the program, also inside of a function

- **Why:** `const xs = [...]` in a function was filled at each call. Up to 1,024 bytes of such lists lay on the stack, a longer one or one with lists in it was allocated.
- **Decision:** `stack.rs` already knows which arrays are only read. If all items are constants too, the array becomes a table in the program, as a `const` outside of functions is, whatever its size.
- **What changes a list** can have another name for it: `const row = rows[0]`, `for (const row of rows)`, or an arrow function that has the list from around it and writes to an address. The first version did not follow
  these, and such a write was lost. All tests of the language passed. Only the one of the race detector did not, which writes like that on purpose.
- **Not taken:** keeping track of functions that write through the address of what they only got for reading. That is not allowed, and for a constant outside of functions it never worked: `amy test` crashes, and an ordinary build leaves the write out.
- **Cost:** none found. A list that changes in any way, or whose items have a `drop`, is made at each call as before.
- **Numbers** (M1 Max in use, the least of 10 rounds in turns, ns for a call):

| | Before | After |
| --- | ---: | ---: |
| one of 200 numbers | 62.8 | 0.16 |
| `for (const d of [[0, 1], [1, 0], [0, -1], [-1, 0]])` | 18.9 | 0 |
| one of 12 numbers | 1.20 | 0.16 |
| one of 4 texts | 1.13 | 0.54 |
| one of 2 structs | 1.12 | 0.68 |

### A grid keeps what is taken, not who took it ([#84](https://github.com/gkio/amy-lang/pull/84))

- **Why:** to place a cell, `wayEnd` looked at all cells: quadratic, and cubic with `dense`.
- **Decision:** the first 8 cells in the way are a list, all others are bits, 64 tracks in one number. A grid without wide cells and without `dense` keeps nothing. With `dense`, a search goes on where the last cell of the same size ended.
- **Cost:** none measured for small grids. A line of a grid counts up to 10,000, as in Firefox.
- **Numbers:** a hover over 4,000 cards 175 → 8.6 ms. A grid now costs about twice a plain list, at each size.

### A box is asked few questions, and answers are kept for a pass ([#96](https://github.com/gkio/amy-lang/pull/96))

- **Why:** a box in rows and columns got up to 18 different questions, with room for 6 answers. Each forgotten answer meant asking all children again, a multiple for each level.
- **Decision:** take out of a question what does not matter for this box, which leaves 2 to 6. Then keep all answers of the pass, in one list for all boxes.
- **Not taken:** only more room. 8 answers still grew, 12 to 16 did not in the case at hand, but that would have hidden the cause and cost memory for each box.
- **Numbers:** 12 boxes in each other: 95,052 → 115 boxes laid out for one resize. Flat windows do a third less.
- [ARCHITECTURE.md](../ARCHITECTURE.md#decisions) has the details.

### Answers of the layout stay with their box ([#180](https://github.com/gkio/amy-lang/pull/180))

- **Why:** answers are kept from pass to pass, for the number that a node has in the window. One new node in front, such as a menu or a message, gave all behind it other numbers, so all of them were laid out again.
- **Decision:** if there are more or fewer nodes than before, compare them from the end as well, and move what is known to the new numbers. A box is kept only if all that is in it was in it before. In every other case it is laid out again,
  so a wrong guess about who is who only costs time.
- **Not taken:** looking up each node by its key in a map. That also finds several places that changed, but costs a map for each such pass. With two places, what is between them is still laid out again.
- **Texts keep their numbers too:** every 120 passes, texts that nobody uses are forgotten, and with more than 20,000 new letters every second pass. The others got new numbers, and that made all answers void. Now they keep them, and
  new texts get the numbers that are free. The price: about 100 bytes for each free number, as many as there were texts at once. An answer is kept only if the last pass said that its text is in use, so its number cannot stand for another one.
- **A machine compares:** with `AMY_UI_CHECK=1`, a `Screen` lays out each pass a second time without any old answer, and stops if a place or a text differs. `tests/ui.rs` sets it for all tests of windows. Use it for each change of
  what the layout keeps. Random windows with it found a mistake that was there before, see [below](#wrong-results-that-came-up).
- **Numbers:** a menu that opens or closes in front of 1,605 nodes 17.7 → 4.2 million instructions and 6,409 → 10 boxes laid out, with 6,405 nodes 70.4 → 16.5 million.
  The worst of 260 passes in which nothing changes 18.2 → 4.2 million. A letter in a text of 23,000 letters, with 1,606 nodes around it, 29.3 → 15.1 million, and 6,421 → 5 boxes.

### A text is shaped once for all widths

- **Why:** each new width of a window shaped every text that wraps from the start. Core Text takes about 1.1 M instructions for 60 words, nearly all to find the glyphs (`CTTypesetterCreateWithAttributedString`)
  and little to end the lines. The first picture did it three times for each text: in one line, one word on each line only to learn how narrow it can get, and at its width.
- **Decision:** the paragraph without a limit keeps the typesetter, and all widths of the same text take their lines from it. It is freed with that paragraph (`Breaker` in `std/ui/text.amy`). A box that is only asked how wide it is
  answers with what the paragraph in one line knows, without lines.
- **Cost:** 1.5 KB for each text and 24 bytes for each letter, for up to 1,000,000 letters (24 MB) in a window. Texts after that are shaped for each width, as before. `nowrap`, canvases and single words keep nothing. The window below
  still needs less memory than before, since the paragraphs with one word on each line are gone.
- **Never one that is gone or of another text:** only the paragraph owns it, and its `drop` frees it. One that is not as long as the text is not used, so a doubt only costs time. The test `a_text_is_shaped_once_for_all_widths`
  counts between the program and Core Text: 1,000 widths make 12 typesetters instead of 2,444, all are freed, and none is asked after that.
- **Not taken:** cutting lines out of the glyphs of the long line ourselves. It only holds for plain Latin text, since kerning, ligatures and the order of glyphs can change at the end of a line.
- **Left:** `fonts.web.amy` still shapes for each width, but not for the one that is only asked. `fonts.linux.amy` has no real letters yet.
- **Numbers** (400 cards with 60 words each, the letters of the system, no window, median of 5 in turns on a busy M1 Max): one step of a resize 564 → 119 M instructions, 116 → 15 ms. The first picture 2,690 → 598 M,
  369 → 66 ms. Memory 58 → 52 MB. The layout is the same in 1,500 random windows at three widths each, also with Hebrew, Japanese and emoji. With 1.4 million letters, more than are kept: 5,978 → 3,110 M, and 409 → 382 MB.
  One key in an input with 46 KB in a single line that wraps: 27.8 → 2.4 G instructions. That still grows with the square, inside of Core Text, which looks for the end of each line. See [14](#14-one-key-in-a-long-text-shapes-all-of-it).

### What a sheet turns, moves, fades or colors goes on alone ([#241](https://github.com/gkio/amy-lang/pull/241))

- **Why:** one small thing that spins asks for 120 pictures a second. Each of them ran the body, asked the rules about all nodes and placed all of them, though all of that came out the same.
- **Decision:** the body still runs. If it said the same as last time, to the byte, and nothing else is new, rules and places stay, and only what moves gets its new look. All that has to be the same is in `goOn` in `std/ui/state.amy`:
  the size of the window, its scale and themes, each event, the focus, what is scrolled, the sheets, and what is under the pointer. Only the properties in `ALONE` in `std/ui/css/engine.amy` count, which nothing but painting asks for.
  Whatever is not named there is worked out in full, as is the picture in which something begins, ends, or becomes a layer of its own.
- **Not taken: not to run the body either.** That took 6.5 times fewer instructions instead of 2.4. But a body may show the time or how far a download is, and nobody has to tell the window about that. Such a text would have stopped,
  and nothing in the library could have noticed. A middle way came later, see [below](#a-picture-is-the-last-one-with-a-few-new-numbers).
- **A mistake does not stay:** once a second, one picture is worked out in full, and so is the last one before the window rests. If something is forgotten in `goOn`, old places can stay for a second, and not until the next event.
  Tried with an input that was left out on purpose: right again after at most 0.96 s. This costs 1 %.
- **A machine compares:** with `AMY_UI_CHECK=1`, each such picture is worked out in full as well, and the program stops if a node, the order or anything painted differs.
- **What misled us:** at first all tests passed with this check, and none of them had taken the short way even once. So the test also counts `screen.layouts()`. That showed that `background: red` sets the picture behind a box too.
  And the rules are thrown away once 4 MB of sheets came together. Then nothing moved any more, so nobody asked for the next picture. Only reading showed that.
- **The price:** while something moves, a copy of all nodes, which is 400 bytes for each. Two nodes can only be compared by their bytes if none is left over at the end, so `Node.rest` fills it.
- **Numbers:** a spinner of 16 points, for each picture: with 106 nodes 0.40 → 0.23 million instructions, 1,606 nodes 4.65 → 1.99, 6,406 nodes 18.2 → 7.5. With 1,606 nodes 5.1 → 2.2 % of a processor. Half of what is left
  is the body, and most of the rest is painting.

### A picture is the last one with a few new numbers

- **Why:** a video editor with 3,866 elements and about 150 that move ([benchmarks/editor](../benchmarks/editor)) took 2,351 M instructions a second. The profiler led to four causes, one behind the other:
  1. **Nothing was ever "the same".** What only moves goes on alone if the nodes are the same to the byte. But a new `bool` at the end of `Node` left seven bytes that belong to no field, and `Mark` always had some. So 480 of 480 pictures were laid out.
     Now all bytes are still compared at once, and only where they differ, the fields decide (`begin` in `std/ui/state.amy`). No new field can bring this back.
  2. **The body ran for each picture.** While only sheets move things, it runs 20 times a second now, so the time in a text does not stop. Each picture has it if anything called `animate` or `spring`, or if there is an event (`carryOn`).
  3. **All quads were made again.** A quad knows its turn by a place in the numbers of the painter, so if only turns change, ten numbers for each are new and all quads stay. What fades or changes its color is drawn again into its old place (`redraw` in `std/ui/css/draw.amy`).
     If that does not fit, or something comes into sight, all of it is drawn.
  4. **Turns were worked out once for each thing around them, by walking all nodes**, and what had come to its end long ago was still asked each time.
- **Checked:** points of pictures made in this way and from nothing are the same, in `photo.test.amy` and for the editor. `AMY_UI_CHECK=1` compares as before.
- **The price:** 56 bytes for each node in the painter. A body that shows something new without saying so, while a sheet moves something else, is up to 50 ms late.
- **Numbers** (real window, 120 pictures a second, busy M1 Max): 2,351 → 331 M instructions and 336 → 137 ms of processor time in each second. 480 pictures now take 3 layouts.
- **Left:** the graphics processor, 225 to 370 ms a second. A window that shows nothing but moves takes 92, shadows about 50, glows 23. Most of the rest is one large shader for all kinds of quads, on large areas above each other.

### The server says "go on" ([#82](https://github.com/gkio/amy-lang/pull/82))

- **Why:** `curl` asks before a body over 1 MiB (`Expect: 100-continue`), older versions from 1 KiB, and waits up to a second for the answer. Amy gave none.
- **Decision:** `100 Continue` once, if nothing of the body has arrived. Not for HTTP/1.0 and not for a body that is too large, which gets 413 at once.
- **Numbers:** 1.1 MB 1,006 → 2.3 ms.

### Routes, headers and answers in pieces cost nothing to those who do not use them ([#171](https://github.com/gkio/amy-lang/issues/171))

- **Decision:** the routes run for each request and compare without allocating. Only `request.param` goes through the path again, for the name it wants. The path is found once for all of them, which took a route from 235 to 185 instructions.
  So 42 routes instead of 2 cost 7,500 more for each request, 20 %. A tree of routes, as Bun has it, would need functions that are kept. These cannot fail or go to another thread. Each piece of a body in chunks looks only at what is new: with one-byte chunks,
  reading from the start each time would have been quadratic. The chunks are moved together in the buffer they came in.
- **Files** are read 64 KiB at a time into the buffer of the connection, and up to 4 KiB of the end go out with the next answer. `sendfile` was not tried.
- **Headers behind the last chunk** are read once too: 48 KB of them and then 10,000 packets of one byte took 3.4 s of processor time, now 0.46, and with `Server` 2.6 → 0.11.
- **Cost:** 18 KB more code in a program with a server, and 64 KiB more memory in all, with 1 connection as with 240.
- **`app.get` instead of `request.match` in one handler:** 1 to 2 % more instructions with `serve` and with `Server`, and the same memory.
- **Numbers:** against the version before, in turns on a busy M1 Max: `Server` 31,962 → 31,894 instructions for each request with 64 connections, `serve` 38,369 → 39,120 (+2 %), and 3 to 5 % more with 240, with the same number of answers per second. Our own code is about 2 % of the
  samples in both, the rest is the system.

### A server reads a head once, not for each piece of the body ([#177](https://github.com/gkio/amy-lang/pull/177))

- **Why:** a body arrives in pieces, over a slow connection in many small ones. Both kinds of server read the head again for each, to know whether the request is complete. A head with cookies or tokens is often longer than a piece.
- **Decision:** a connection remembers how long its request is, and forgets it with the end of the request. Until all of that is there, nobody looks at it. `next` reads the head once more at the end, since it only keeps the length.
- **What is left:** a head that arrives in pieces itself is still searched from its start for each. It has 64 KiB at most.
- **Numbers:** instructions of the process for each piece of 1 KB, system included, with a head of 1 and 16 KB: `next` 37,000 and 351,000 → 14,000 and 17,000. `answer` 37,000 and 315,000 → 18,000 and 19,000.

### The client for HTTP keeps connections, and little else ([#171](https://github.com/gkio/amy-lang/issues/171))

- **Decision:** connections rest in a list for each server, with a lock of its own, and the last one used goes first, so the others can get old and go. A body is read straight into the text of whoever asks, and chunks
  are moved together there. The head stays as it came, and a header is looked for when somebody wants it. A request takes 5 allocations, and its body is copied once.
- **What blocks goes to another thread:** the system looks names up only in calls that wait, so each one has a thread of its own for that long, and tasks that want the same name wait for one answer, which is good for 30 s. macOS takes
  5.5 to 10.7 ms to check a certificate. On a thread for light tasks, that would stop all others there. Connections that follow resume the session and need no check.
- **TLS is rustls** with `aws-lc-rs`, linked in only where a program uses it. `ring` would save 1.4 MB for each such program, but has no key exchange that is safe from quantum computers. With X25519 for both, `aws-lc-rs` made 6,800 instead of 6,300 full
  handshakes and received 2,570 instead of 2,360 MB/s. With the hybrid key exchange it is 4,500 handshakes, once for each server.
- **Cost:** a program with HTTPS has 3.1 MB. `amy` itself grew from 9.2 to 16.6 MB, since it contains that library. The code of 345 programs without tasks and connections is the same as before, and a server takes the same cycles for a request.
- **Numbers:** `benchmarks/client/run.py`, median of 5 runs in turns, client and server on the same M1 Max. Time, processor time for each request, most memory:

| | Amy | Rust (reqwest) | Bun 1.5 | Node 26 |
| --- | --- | --- | --- | --- |
| 10,000 small, one after the other | 0.41 s, 30 µs, 2.1 MB | 0.33 s, 15 µs, 2.0 MB | 0.51 s, 30 µs, 26 MB | 0.92 s, 113 µs, 122 MB |
| 50,000 small, 64 at once | 0.33 s, 20 µs, 5.6 MB | 0.49 s, 48 µs, 29 MB | 0.63 s, 18 µs, 29 MB | 2.30 s, 65 µs, 140 MB |
| the same, encrypted | 0.38 s, 24 µs, 11 MB | 0.41 s, 44 µs, 16 MB | 0.71 s, 20 µs, 31 MB | 3.06 s, 89 µs, 151 MB |
| 1 GB in 1,000 answers, 16 at once | 0.14 s, 210 µs, 5.5 MB | 0.12 s, 310 µs, 6.6 MB | 0.14 s, 330 µs, 50 MB | 0.64 s, 1,160 µs, 73 MB |
| the same, encrypted | 0.29 s, 1,060 µs, 8.2 MB | 0.30 s, 1,220 µs, 10 MB | 0.35 s, 540 µs, 49 MB | 1.39 s, 1,990 µs, 79 MB |

- **What is left:** one request after the other costs twice the processor time of Rust, because other threads look for work each time before they sleep again. With `AMY_WORKERS=1` it is 8 µs and faster than Rust. Bun decrypts with half the processor
  time, which was not looked into. HTTP/2 was not tried.

### Threads sleep while another one writes the output ([#86](https://github.com/gkio/amy-lang/pull/86))

- **Why:** whoever has the lock of the output can be in the middle of `write`, which lasts until somebody reads. All threads that print, or that write what was printed before they wait, called `sched_yield` in a loop until then.
- **Decision:** after 100 tries they sleep in the system (`futex`, on macOS `os_sync_wait_on_address`), and whoever lets go wakes one. One that was woken too late is given the output the next time. Otherwise it waited up to 1.9 s next to threads that print all the time.
- **Before macOS 14.4** they go on trying, since the system has no such function. It is looked up with `dlsym` before the first thread starts. A weak import does not link with an older Xcode.
- **Not taken:** see "output" in [Tried and dropped](#tried-and-dropped).
- **Cost:** one line next to threads that print all the time can take 5 times as long in the median, since the thread has to wake up first.
- **Numbers:** 8 threads and nobody reading for 4 s, Linux: 23 → 0.3 s of processor time, 7.7 million → 8,216 calls of `sched_yield`. 16 M lines from 8 threads that nothing holds up, least of 9 runs on a busy server: 9.7 → 3.8 s.

### Every task wakes a thread, not every second one

- **Why:** after a thread took the last task of another one, `top` is one ahead of `end`. `put` corrected it for the next task, but still compared the old value with how many threads look for work. So for that task nobody was
  woken: two tasks of 10 ms ran one after the other each second time, while all other threads slept.
- **On the web it was worse:** there, a task that nobody takes runs on top of the one that waits. If the two talk to each other, both wait for ever. It looked like a test that fails by chance on a busy computer.
- **How it was found:** a loop of 40 rounds failed always in its second one. What fails now and then in one round can be certain in the next, so repeat it in one program before you blame the computer.
- **Numbers** (M1 Max, two tasks of 10 ms after a pause, eight times): 11, 20, 11, 19, 11, 19, 10, 20 → 10 to 14 ms each. A million tasks that do nothing cost the same instructions as before.

### Threads for light tasks leave their pages before they sleep too

- **Why:** a thread keeps pages for small values. The other threads leave them to the next one before they sleep, but those for light tasks did not. If a task makes much and another thread drops it, all of that memory
  waited until its thread had something to do again, and each thread could keep as much.
- **Decision:** `restShelves` before they sleep, as the others do.
- **Cost:** about 600 instructions for a sleep, of 36,800. A server with one or 50 connections takes as many for each request as before.
- **Numbers** (busy M1 Max, resident): a task makes a million small arrays, and then the main thread as many: 147 → 86 MB. One task that builds trees of 64 MB one after the other and waits for others meanwhile:
  131 to 195 → 66 MB.

### Quiet C functions do not write the output first ([#88](https://github.com/gkio/amy-lang/pull/88))

- **Why:** what is printed is collected, and written before any call of C, since that could print too. One `snprintf` for each line meant one `write` for each line.
- **Decision:** a list of 197 more functions of the C library that neither print, wait, end the program nor call back. All others write first, as before.
- **Cost:** if such a function crashes because of a wrong pointer, up to 64 KiB of collected output are lost.
- **Numbers:** 400,000 lines with `labs` 400,000 → 71 calls of `write`.

### Threads do not wait for one another to get stacks ([#170](https://github.com/gkio/amy-lang/issues/170), P10)

- **Why:** the system locks the addresses of the whole program while it opens a stack (`mprotect`) or puts new memory in its place (`mmap`), and also needs them to give a page that is used for the first time. One stack costs one thread 4 µs.
  With eight threads that each opened their own stacks one by one, it was 40: they waited for one another in the kernel.
- **Decided:** a thread opens 16 stacks at once, and only one thread does that at a time. Memory of a stack goes back with `MADV_FREE_REUSABLE` on macOS, which does not lock the addresses, as `MADV_DONTNEED` on Linux.
  macOS has to hear of it before such a stack is used again (`MADV_FREE_REUSE`), otherwise it never counts that memory again and all numbers look too good.
- **Not taken:** *64 at once*: no faster than 16, and a program with one task pays for all. *Copying 64 stacks with guards in one call* (`mach_vm_remap`): their memory cannot be given back. *Stacks without guards*: fastest, but a full stack
  would write into the next one. *Not freeing the stacks at the end*: the system then takes as long for it.
- **Numbers** (M1 Max, eight threads, in turns, processor time per task): 100,000 tasks that wait at once 20 to 29 → 14 to 16 µs. 5,000 tasks that wait 5 ms, 60 times: 15.2 to 18.8 → 9.2 to 9.6 ms a round (one busy round of 15.4), 30 % fewer instructions.
- **What it costs:** pages that were given back are freed at the end of the program, by one thread. After 100,000 tasks at once, it takes 0.2 s longer to end. Linux was not measured: there only the opening changed.

### `round` on the web is no call of JavaScript

- **Why:** WebAssembly has no instruction for it, so each `round` left the program and came back. A window rounds about 850 times for a picture of a list, since all edges lie on whole points.
- **Decision:** add the largest number below a half, with the sign of `x`, and cut off what is behind the point. A half itself would make 1 of 0.49999999999999994.
- **It was a bug, too:** for `round(x as f64) as f32`, LLVM calls `roundf`, which a page does not have, so the program did not start.
- **Checked:** 22 million numbers have the same bits as on macOS: halves and their neighbours, whole numbers, 1 to 2^56, 2^50 to 2^54, any 64 bits, 32 bits, zeros, infinite and no number.
- **Cost:** 45 bytes for an app with a window, with brotli.
- **Numbers** (M1 Max in use, least of 30 rounds, ns for each in a loop): V8 16.3 → 1.2, JavaScriptCore 6.1 → 1.1. `floor(x + 0.5)` takes as long.

### Programs for the web are small where it does not cost time ([#54](https://github.com/gkio/amy-lang/issues/54))

- **Why:** a page has to be loaded before it shows anything. The todo app was 220 KB with brotli, and 145 of them were `std/ui`.
- **Decision:** there, functions of `std/ui` get `minsize optsize`, and the program's own code stays as fast as elsewhere. The table of the powers of ten, 10 KB that nothing makes smaller, is
  worked out when the first fraction is printed.
- **Not taken:** `-Oz` for all of it, which is no smaller than this but makes loops of the program slow; `String(x)` of the browser for fractions, since every engine would need a check that it writes them as Amy does.
- **Numbers:** 220 to 170 KB. Scrolling through 10,000 tasks takes 2.3 to 2.6 ms of work for each picture before and after, in turns, at 60 pictures a second.

### A long word is measured in parts in a page

- **Why:** a browser only says how wide a text is, so `wordOf` in `std/web/window.js` measured for each letter of a word all that is before it, too. A word ends at a space. So a paragraph in Chinese or Japanese, a long address, base64
  or JSON without spaces is one word, and each key in it measured the square of its length.
- **Decision:** from 32 letters on, go on with the last four, wherever both sides are ASCII, Chinese, Japanese, Korean or an emoji. Four letters are enough for `ffi` and for letters that move closer together. Words of up to 32 letters get the same bytes as before.
- **More precise than before:** browsers add up widths with 32 bits, so 4,000 Chinese letters together are 1.4 points off from what each says alone. In parts it is 0.005.
- **The known words have two generations.** At 20,000 all were forgotten, so a text with more different ones measured all of them again at each key. Now a new map begins after 10,000, and what is still used moves over.
- **Not taken:** two generations of 20,000, which take 41 instead of 20 MiB at the peak. With 10,000 it is 22, and as fast.
- **Checked:** 3,168 texts in twelve kinds of writing and twelve fonts with ligatures or without: the same letters, and each as wide as before to 0.0012 points and at the same place to 0.05.
- **Still open:** scripts whose letters are joined, such as Arabic and Thai, and long words in Greek or Cyrillic are measured as before. A key in a Chinese paragraph still asks the browser once for each letter, only for short texts.
- **Numbers** (WebKit without a window on an M1 Max in use, median of six keys):

| One key in an input with | Before, ms | After, ms | Letters measured |
| --- | ---: | ---: | ---: |
| 250 Chinese letters | 9 | 4 | 32,525 → 4,669 |
| 1,000 | 65 | 13 | 505,192 → 18,760 |
| 4,000 | 856 | 18 | 8,020,039 → 74,570 |
| base64, 1,000 | 251 | 12 | 505,012 → 18,582 |
| 160,000 letters with more than 20,000 different words | 165 | 16 | 1,520,816 → 73 |
| 4,000 letters of usual words | 2 to 5 | 2 to 9 | 60 → 60 |

### An unchanged program starts without being parsed ([#92](https://github.com/gkio/amy-lang/pull/92))

- **Why:** the kept program is named after a hash of its LLVM IR. So `amy run` had to read, parse, check and generate everything, only to find out that nothing had changed.
- **Decision:** a note next to the program has a hash of the text of each file it was made of. The next start reads these files again and compares. If all are the same, it starts the program.
  An import names exactly one path, so no new file can take the place of another. The compiler, the folder and the home folder are in the name of the note. Options, `AMY_CLANG`, `LIBRARY_PATH` and libraries of one's own are looked at on each start.
- **Never an old program:** each doubt ends in compiling as before. Whoever adds a way to find or read files while compiling has to put it into the note, or prevent the note, as `embedText` does.
- **Not taken:** the times and sizes of source files. It would save reading them, but an edit can keep both.
- **Cost:** after an edit, the files are read twice. Without `clang`, that is 0.4 % for AmyBuild and 24 % at worst, for 2,000 files with the change in the last one. Programs with embedded files start as slowly as before.
- **Not noticed, as before:** another `clang` under the same name, and what it finds through `PATH`, `SDKROOT` or `CPATH`.
- **Numbers:** the second run on an M1 Max, least of 9 to 15 in turns: one line 39.6 → 9.3 M cycles, AmyBuild 345 → 13, 2,000 imports 465 → 136, of which 104 are to open, read and close the files. Allocations of the compiler for AmyBuild,
  on Linux: 2.5 million → 178.

### A name for a text in a struct is no copy while methods leave the text alone ([#95](https://github.com/gkio/amy-lang/pull/95))

- **Why:** after `const text = this.text`, a call of `this.skip()` borrows all of `this` for changing. That counted as a change of `text` too, so it was copied, in a lexer once for each token.
- **Decision:** the ownership pass notes such a text as spared and goes on. When all functions are checked, `change.rs` looks in the code of the called ones, and of those that they pass it on to, for something that changes it.
  Only then is it copied, in the next round of checking. What cannot be looked into (C, functions that are kept, interfaces, methods of arrays) counts as a change.
- **Only for texts.** An array in the same place is an error either way, so what a function does inside never decides whether its callers compile.
- **Found in review:** a `mut` method that changes a text through `__address` of a `const` that borrows it. Now such an address counts as a change of everything that the function got as `mut`. A function that writes through the
  address of what it only got for reading breaks a rule of unsafe code (SPEC).
- **Numbers:** a lexer over 1 MB, bytes copied: 199.9 GB → 1.05 MB, 190,655 → 4 allocations, the same as without the name.

### A `let` text that only gets shorter borrows ([#101](https://github.com/gkio/amy-lang/pull/101))

- **Why:** a `let` owned its text, so `rest = rest.slice(end, rest.length)` copied all that was left in each round.
- **Decision:** if a `let` text only ever becomes a part of itself or a literal, it borrows as a `const` does. What it borrows at first has all that it will ever be, so the rules for a `const` are enough. A new text, as in `let rest = read()`, stays
  whole in a hidden variable until `rest` ends, but only if it gets shorter in a loop and nobody gets it to keep.
- **Not taken:** fields (`this.rest = this.rest.slice(...)`), and a `rest` that is also extended, passed as `mut` or used in an arrow function. They copy as before. So does what is seen through a raw pointer (`__text`), since
  nobody can tell how long that lasts.
- **Cost:** `let rest = read()` of which little is needed for long keeps the whole text until `rest` ends: 524 → 787 KB at the peak for 256 KB. A block around `rest` ends it earlier.
- **Numbers:** the words of a text of 1 MB, bytes copied: 99.96 GB → 1.05 MB, 190,650 → 4 allocations, the same as with an index.

### The layout does not get to see what is only painted ([#181](https://github.com/gkio/amy-lang/pull/181))

- **Why:** the answers of a layout are kept as long as the key of a box is the same, and the number of its style was a part of that. Another color is another style, so a hover laid out the box, all that is around it, and
  because styles depend on the one around them, all that is in it.
- **Decision:** the layout gets a copy of each style in which all that is only painted is taken out (`formOf` in `std/ui/css/engine.amy`), and the key is a hash of that copy. So a style cannot make a kept answer wrong unnoticed:
  what is not in the key, the layout does not know. `PAINTED` in `motion.amy` says what is taken out, for animations too. A new field stays in, and a wrong entry in the list shows at once, since that property then does nothing.
  What `min()` makes is found again instead of added, else an equal style would have another hash.
- **Not taken:** only a hash without these fields, while the layout reads the whole style. It costs no memory, but whoever reads one of the fields later gets a window that sometimes shows an old layout. And finding the styles of
  what is inside by what they can inherit, instead of by the style around them: that has to know which rules say `inherit` or `var()`, and saved less than 1 %.
- **Cost:** a second copy of each style that is kept, of which there are at most 256 and two for each node. Usual windows need up to 1 MB more, and one in which 400 cards get a new size in each picture 29 instead of 21 MB.
  A resize takes 0.6 % more instructions, 400 cards that all turn or move 1 %.
- **Numbers:** instructions for one picture of 400 cards with 1,605 nodes: hover of a card 6.87 → 4.43 M, of the box around all of them 17.9 → 4.44 M, with 6,407 → 0 boxes laid out. With 6,405 nodes 27.3 → 17.7 and 71.5 → 17.7 M.
- **Needs** the fix for rows on one baseline from [#180](https://github.com/gkio/amy-lang/pull/180): the more answers are kept, the more often that bug showed.
- **Still open:** the rest is the body that runs again, and the walk over all nodes for their styles and places.

### The language server keeps the imports of a file

- **Why:** what a program leaves unsaid, such as that a function changes its parameter, turns out while it is checked. If that is about an import, the imports are checked once more, and if it is about the library, which is kept,
  the whole program is checked from nothing. The place of the first module in the list told the two apart. But a file has its place before those that it imports and comes after them in the list, so nearly all that turned out about
  imports counted as the library's. Then each key checked all files.
- **Decision:** the smallest place of all imports is where they begin (`settled` in `keep.rs`). And what turned out about them is forgotten when one of them changes, which hardly mattered before: a function that no longer changes its
  parameter would still count as if it did, and each key would start from nothing again.
- **Numbers:** a key in all 264 files of `apps/` 142.9 → 19.7 G instructions, 47 → 11 files with more than 250 M. `amybrew/install.amy` (5 KB) 8,006 → 12 M and 1,106 → 2 ms, `amybuild/css.amy` 1,828 → 29 M and 148 → 3 ms,
  `amybrew/recipe.amy` 2,409 → 346 M and 376 → 30 ms (M1 Max, least of 7 in turns on a busy computer). Same mistakes in all of them.
- **Still open:** nine of the 11 others start from nothing at each key as before, `amybuild/project.amy` with 3 G instructions. A generic function, or one that takes a function, is only checked for those who call it, so what it leaves
  unsaid only turns out with the file that is edited. If no import calls it, nothing that is kept depends on it, and only that file would have to be checked again.

### A method that returns a text lends it to who only looks at it

- **Why:** `source(): string { return this.text }` gave each caller a text of its own, so `lexer.source().length` copied all of it. 4,096 calls on 64 KB copied 269 MB, and it grew with the square of the input.
- **Decision:** if all that a function returns is a part of what it only reads, `lend.rs` makes a second version of it, which returns a borrow as if it said `: ref string`. Calls that only look at the result, or give it a name, get that one, also through interfaces, `?:`, `??`, `switch`
  and other such functions.
- **Never a new mistake:** this is a step of its own after the whole program was found to be right. Functions with such calls go through the ownership pass once more, now with the calls that lend. Where the owner of the text changes, moves or ends while the text
  is in use, that call goes to the version that copies.
- **The step decides nothing about safety:** it only turns `return x` into `return &x` and a call into `*call`, which is what the check of the types makes of `: ref string`, and the ownership pass decides, as for a program that somebody wrote like that. If the
  new code changes more than the old one, or an arrow function uses other parts of what is around it, the old one stays.
- **Not taken:** only one version, which always lends, with a copy where a caller keeps the text. It is shorter, but the program is then checked as if it said `ref string`, and one of the cases was refused. Making the second version while the program is checked was
  no good either: that checks functions in another order, and two that call each other then needed a type that they had not needed before.
- **Copies as before:** functions with a `mut` parameter, with a literal of more than 23 bytes among the results (it needs no memory now, and a copy of it would), with raw pointers, or that can fail, all calls in a function that starts tasks or handles errors, `string | null`, arrow functions, functions that call each other in a circle, and the library, which says
  `ref string` itself. So does `const text = this.source()` if anything in `this` changes while `text` is in use, where `const text = this.text` needs no copy.
- **Cost:** 0.3 to 1.5 % more instructions for the compiler (AmyBrew 11.66 → 11.84 G, AmyShrink 953 → 959 M), and the same memory.
- **Numbers:** the 4,096 calls: 268.5 MB → 65.5 KB copied, 4,101 → 5 allocations, the same as with `ref string`. Of all programs here, AmyBrew, AmyShrink, Amy Edit and `stats` have such calls, most of them AmyBrew: 387. AmyBuild has none: of its 1,501 hidden copies for 1,500 modules, 1,500 are in a `mut` method that returns `string | null` and new texts too.

### A loop over large items without an owner borrows them

- **Why:** the variable of `for (const m of monsters)` is a copy unless the item has an owner. With items of 488 bytes of which a round reads one number, the copy was nearly all of the work.
- **Decision:** from 64 bytes on, the round borrows the item (`rows.rs`), but only if its body reads places of it that are known when the program runs, and lends it to nobody who could keep it. The loop borrows the array already, so nothing can change the item meanwhile.
- **Not taken:** a body with a loop through the item, since LLVM then reads some of it again, which can cost more than the copy, and one that reads the same places each round, where LLVM leaves out the copy by itself.
- **Numbers:** 40 million rounds over items of 488 bytes: 1,216 → 219 M cycles, 5,052 → 531 M instructions. AmyBuild, AmyShrink, Amy Edit, AmyBrew and Stats have no such loop: the same `amy ir`.

### Going through the parts of a text makes no array ([#220](https://github.com/gkio/amy-lang/issues/220))

- **Why:** `for (const line of text.split("\n"))` copied each part into an array that ended with the loop, and `text.split(",")[1]` made all parts for one of them. The apps of this repository do the first 60 times, the second 83 times.
- **Decision:** the checker takes such a call apart (`split_apart`): the loop goes through the text itself, and each part borrows from it. An index and `length` call `partAt` and `countParts`. If the body changes the text, the usual rules copy the text
  once. If a task still uses a part then, `changeable` asks for that copy.
- **Looking anew for each part was slower than copying it.** With `indexOf` for each part, a text with parts of two bytes took 85 instead of 30 M cycles, without a single allocation. `Parts` remembers the matches of 64 bytes at once, as `splitAt` does.
- **Copies are known by their place in the source.** The compiler's own uses of a text need another place than the text, or each of them becomes a copy.
- **Not taken:** `text.split(x).map(f)`, `filter` and the like, which still start with the array. `const parts = text.split(x)` keeps it as well, since anything can happen to `parts`.
- **Cost:** an empty separator is reported from `startParts`, and an index outside from `partAt`, so the trace has one line more.
- **Numbers:** 500 times through 4,000 parts, in cycles: 29.6 → 13.5 M for parts of 2 bytes, 56.4 → 17.7 M for 18, 197 → 41.8 M for 85, where 4,000,503 allocations became 3. `name.split("/")[2]` and `name.split("@")[0]`, 200,000 times: 56.0 → 5.9 M,
  800,002 → 2 allocations. Parts that are all kept: 77.9 → 47.4 M, half the allocations. A separator of four bytes: 53.9 → 49.3 M. Least of 5 runs each on a busy M1 Max.

### A thread tells a group once of all its light tasks that are over

- **Why:** the thread that starts tasks counts them in the group, and those that run them counted there which are over. So the processors took the same memory from each other for every task. How often depended on where the group was on the stack: the same
  program took 77 or 114 ns for a task, with a pattern of 64 bytes, by the length of its own name.
- **Decision:** as long as the next task of a thread belongs to the same group, that group cannot be over, so the thread only notes that one more is. It tells the group before it goes on with something else. If that next task waits, the note goes along with it. `finishTask`
  reads the group only if somebody waits.
- **Rejected:** space between the two numbers, since each group would take 128 to 256 bytes more, also in every request and light task that has one. Getting the memory of the next tasks early (`prefetch`, 2 to 16 tasks ahead): it seemed to be 29 % faster, but so was a
  copy of the old program with a longer name.
- **Cost:** 8 bytes for each light task without a stack. A group hears that it is over after its thread has looked for the next task, not before.
- **Numbers**, median of 25 runs in random order, each with the stack somewhere else, on a busy M1 Max: starting a task and waiting for it 93.7 → 77.7 ns with one thread, 148 → 112 with four, 136 → 118 with eight. Skynet with eight threads 38.0 → 27.7 ms, with one
  the same. `ping`, `many` with one thread and `echo` the same. Bun takes 59 ns to start one.
- **To measure this again,** give each run an environment variable of another length. Otherwise the length of a path decides.

### A light task that waits has no stack

- **Why:** each light task had a stack, of which at least a page is used: 16 KB on a Mac. So 10,000 waiting tasks took 178 MB, and getting the page, protecting the end of the stack and giving the memory back took most of the
  14 to 16 µs of a processor that such a task needed. Tokio takes about 0.3 KB and Go 2.8.
- **Decision:** the compiler generates each function between a task and its wait once more, as one that returns when it has to wait and goes on there when it is called again (`tasks.rs` and `steps.rs` of `amy_codegen`). What it needs is in a
  block of exactly the size that this task can need. That is what `async` is in Rust, but nobody writes it. A task that calls itself while it can wait, waits in something that is only known by its address, or gives work away by `run` or
  `parallelMap` keeps its stack. Groups, time limits, `join`, channels, sockets and `Mutex` need none. `onStack` lends a task a stack for one call.
- **Not taken:**
  - *Tasks that share a few stacks and copy what they used* (libco). Two tasks with the same addresses never run at the same time. If one waits in C, or for the other one, both stand still, and only sometimes.
  - *Coroutines of LLVM as C++ has them.* Fast, and 86 KB more for a program with eleven tasks. But LLVM can move the address of a variable out of a loop with a wait, and then it points into a stack that is gone:
    [llvm#236815](https://github.com/llvm/llvm-project/issues/236815). A reduced program printed wrong results with Apple's clang 21. No test of ours had noticed.
  - *Those of Swift* (`retcon`) are right, but copy the whole task for each wait: 420 KB more for the same program. Each version of clang wants them declared in another way.
  - *Building all functions of a task into one,* which both of these need. Now each is there once for all tasks: 18 KB more.
- **Cost:** a task goes back into the function that waited through all that called it, a few instructions for each. Programs with light tasks are a few percent larger. A block has room for every variable that somebody has the address of, also those that
  are not needed at the wait.
- **Numbers** (busy M1 Max, median of 7 runs in turns, `benchmarks/light`): 10,000 waiting tasks 178 → 17 MB, 0.13 → 0.01 s of a processor, 410 → 53 million instructions. Two tasks that answer each other, for each round, 102 → 75 ns with one thread and
  103 → 76 with 8. Tasks that wait before they are joined 103 → 75 ns, and with 8 threads 106 → 77. Skynet, a million tasks that start others: 158 → 119 ms with one thread, 32 → 18.5 with 8.
- **What it must not cost:** tasks that end without a wait gain nothing from this. In the first version they went this way too, each through the loop of its thread, and starting 300,000 took 28 → 37 ms with 8 threads. Now
  a task that cannot wait shares a stack with others of its kind as before, and a fiber whose task is over takes the next one itself. What is left is 6 % more instructions: 24.5 → 25.8 ms with one thread and 39.0 → 41.0 with 8,
  where the quartiles overlap (31 rounds).
- **Smaller since then: 1.7 → 0.86 KB for each waiting task.** 10,000 of them take 17.5 → 8.6 MB and 54 → 46 million instructions (busy M1 Max, 3 runs in turns for each step).
  - *Variables that no wait can follow* are not kept any more (13.3 → 9.3 MB). Three errors of 88 bytes were most of what a task kept: a `catch` at its end needs its variable only until the function returns, whoever
    has its address. So a variable stays on the ordinary stack if none of the blocks that mention it leads to a wait. What a task keeps went from 464 to 112 bytes.
  - *The `Shelf`* (17.5 → 13.4 MB, and 8.9 → 8.6 with the condition variable): where others find the tasks of a worker, with 384 bytes that keep threads apart, and the condition variable of a thread are now in a block of their own. Only a worker that has offered a task gets one. An idle connection of
    `serve` takes 2.7 → 1.8 KB with both.
  - *Cost:* one more load for each `run`: 1.7 % more instructions and 0.6 % more cycles for Fibonacci of 35 with a task for each call, median of 21 rounds.
- **Still open:** variables that are used at different times could share their room. A task has 368 bytes that are its own, and 184 for its result and what it was given.

### Light tasks share their work, and leave no trace while they wait

- **Why:** the first `parallelMap` of a light task ran on one thread, since a task had no place where others could take something. Later ones were as fast as elsewhere: the end of the first one made the task offer
  work early. This file said before that all of them were slow. And once a task had such a place, it stayed in the list that threads without work go through, also if it only waited from then on.
- **Decision:** the list has stands now, each with a worker or empty. A task takes one with its first work for others, and gives it back when it leaves its thread with nothing left to take. The worker itself stays until
  the program ends, so whoever comes too late finds nothing or a new task, and no memory is lent to somebody else.
- **Not taken:** lending the places themselves, which others read without a lock. And `none: 0` with `top: -1`, which was tried before: a thread that has just taken a task can set `top` back, and then the next task is
  written where nobody looks. A place that says `NOWHERE` counts as taken for a new task and as empty for whoever looks, without another question on the fast way.
- **Cost:** a lock when a task takes a stand and when it gives it back. `group.run` in light tasks: 0.6 to 1.1 % more instructions. A list never gets shorter: if 16,000 tasks have work to take at the same time, that many
  stands stay, but empty ones cost only one read.
- **Numbers** on a busy M1 Max: the first `parallelMap` of a task, 3,200 items of 40 µs: 123 to 158 → 27 to 34 ms. 16,000 waiting tasks that each used `group.run` once, then 3 s of nothing: 0.33 to 0.52 → 0.08 to 0.11 s of
  processor time, and 325 → 287 MB, because a task begins with 32 places instead of 256.

### `sleep` of `"clock"` lets other light tasks go on ([#211](https://github.com/gkio/amy-lang/issues/211))

- **Why:** there are two functions with that name. The one of `"clock"` held up the system thread and all light tasks on it, and is the easier one to end up with, since it needs no `try`. With ten threads, ten requests that
  slept stopped a server.
- **Decision:** in a light task it waits as the one of `"tasks"` does, but without a group meanwhile, as a `Mutex` does it, so nobody ends it early. `"clock"` calls a function of the compiler, which is empty unless the
  program has light tasks, so all others have the same machine code as before.
- **It still keeps the thread** in functions that C calls and in what `atEnd` does. A lock that C holds belongs to the thread, and so does the list of what is left to do. Only functions for C that lead to `sleep` note that. A
  note in each made `qsort` with a short comparison take 1.75 times the cycles.
- **Not taken:** the same for the web, where a task that waits runs others on top of itself, and might have to wait for them.
- **Cost:** 1.8 KB of code in programs with both. On macOS a light task wakes up about a tenth of the time too late, 1.0 instead of 0.05 ms for 10 ms, as with `sleep` of `"tasks"`: the exact timer costs an open file for each wait.
- **Numbers** on a busy M1 Max: 1,000 tasks that sleep 100 ms 10.07 → 0.26 s. A server with 40 requests that sleep 500 ms each: the last one is done after 2,015 → 521 ms, and other requests meanwhile take
  488 → 1.3 ms (median), and 13 ms at most.

### The end of a block with `atEnd` takes the lock twice, not three times

- **Why:** in a program with threads, one `atEnd` took 23 ns, and in one without 4. Its list has one lock, and each use took it three times: to get into the list, to begin with the action, and to leave. On an M1, a swap that
  follows the store which gave the lock back waits for that store, so each time costs 3 to 7 ns, although nobody else wants the lock. Half of that was an order for all memory (`seq_cst`) that a lock does not need.
- **Decision:** taking the lock is `acquire` (`amy_hold`). Who begins with an action is decided without it, by one `cmpxchg` on the node, which costs 1.3 ns. `run` claims the node and then looks whether the program ends. The thread that ends
  it says so first and then claims. All four are `seq_cst`, so one of them always sees the other: a claim from before the end is waited for, and one from after it is given back before anything was done. Whoever lost its claim to the end
  does not return, since its caller would free the node. `disarm` claims too, or it could take out a node that somebody has begun with.
- **Not taken:** looking for the end first and claiming then. It has one store less, and the node is freed under the thread that uses it (`ending.amy` finds that in 11 of 48 runs). A list for each thread: the newest comes first in all
  of the program, and a light task can end its block on another thread. Leaving a node that is done to the next `atEnd` would save the second lock too, about 3 ns, but nodes below one that stays would pile up.
- **Cost:** none found. Without threads there is one check less, and the time is the same.
- **Numbers** on a busy M1 Max, in turns: one `atEnd` with threads 28.0 → 14.4 ns (least 23.9 → 12.3, of which 2 are the action), four 110 → 60. Eight threads that do nothing else: 89 → 50 ns each. Without threads 4.2, Rust's `Drop` 2.1.
  Not measured on x86-64. Little may be gained there: a swap is the same instruction for every order, and `cmpxchg` takes as long.

### Four small ones: bytes at once, lines in sight, and open files

- **`replaceAll` of one byte by one byte** looked for each match and extended the result twice for each. The length stays the same, so it is one loop over all bytes now, which LLVM vectorizes. 400 KB with a match in every
  second byte: 0.072 → 0.002 s for 20 times. Longer parts are as before, there Amy is ahead of Go and Bun already.
- **`u8[]` as the key of a map** added the hash of each byte. Now texts and `u8[]` share one function, which takes 16 bytes at a time. Keys of 16 bytes 3.5 times faster, of 1,024 bytes 16 times. Texts as keys cost the same as before. Not
  done: the other types of numbers, where the gain is about 2 for `i64`. Fractions and structs with gaps must not be hashed like this, since equal values can have other bytes.
- **Drawing a selection** asked for the last line in each round, with a search from the first one, and drew a box also for lines out of sight. Now it asks once and leaves those out. `letters` leaves out what is left or right
  of what can be seen, as it did above and below. A picture of 10,000 selected lines 81 → 22 ms, of which nearly all is [14](#14-one-key-in-a-long-text-shapes-all-of-it), and of one line with 100,000 letters 17 → 9 ms.
  The pictures are the same to the point.
- **A server raises the limit of open files** when it begins to listen, as Go and Bun do: up to 10,240 on macOS, where more can be refused, and up to what the system allows on Linux. Before, it stopped at about 250 connections on a Mac with its usual limit of 256.
  Cost: programs that are started from it inherit the limit, and old ones that use `select` can only have 1,024 files.

### An edit in an editor looks for lines only in what it changes ([#124](https://github.com/gkio/amy-lang/issues/124))

- **Why:** the language server looked for the lines of the whole file again after each key.
- **Decision:** whether a line starts somewhere depends only on the bytes before and after that place. So the starts before an edit stay, those behind it move, and only what was inserted is read. That is the same for all
  edits, also for those over several lines and those that put `\r` and `\n` together, so there is no second way. A test compares it with a new text for all short texts and edits.
- **Numbers:** the edits of `benchmarks/lsp/document`, least of 120 on an M1 Max in turns: 11.9 → 1.2 ms for the large file and 3.3 → 0.5 for the small one, with characters of other scripts 14.4 → 1.3 and 4.5 → 0.6.
  That is only the text. Nobody sees it in one key: checking the program takes far longer. The text itself is still copied for each edit.

### The cursor in a line from right to left goes over it once

- **Why:** glyphs are kept in the order in which they are seen. Where a letter ends was asked for each glyph of the line, and for each one from right to left that went over the whole line again. This happens each time a
  field with the cursor is painted, so also when it only blinks.
- **Decision:** one loop finds the glyph that has the letter, and the next one that is read.
- **Came up:** in `abc שלום 12 `, the number is seen between `abc` and the word. The short cut for letters from left to right took the space before the number for all of the word, so the cursor stayed there for four letters.
- **Numbers** (instructions for one picture of a field with the fonts of macOS): 200 letters in Hebrew 316,000 → 18,000 and in Arabic the same, 3,200 letters 72.3 M → 0.10 M. With 3,200 letters from left to right 204,000 → 124,000.
- **Cost:** the loop does not stop early any more. With the cursor at the start of those 3,200, 47,000 → 83,000.
- **Left:** a new letter in a long text costs far more than this, see [14](#14-one-key-in-a-long-text-shapes-all-of-it): 58 M for 3,200 letters in Hebrew, 9 times as much as in Latin. Why is not known.

### The thread that draws does not write files ([#37](https://github.com/gkio/amy-lang/issues/37))

- **Why:** Amy Edit writes down what is not saved every two seconds. With 10 MB, that was JSON, two files and two `fsync` between two pictures: 35, 6 and 1 of 80 letters came later than 95 ms, depending on the disk.
  The processor worked 2.9 ms for a letter, so a profile of processor time shows nothing. A `sample` of the waiting thread did.
- **Decision:** the window sends what is open through a `Channel` to a thread that writes it. At its end, the program waits for that thread before it writes the same file itself.
- **Numbers:** 80 of 80 letters in time in three runs, the slowest 5 % after 26 to 34 ms. Cost: up to three more copies of that text in memory while the disk is busy.

### A picture is unpacked when it is drawn ([#37](https://github.com/gkio/amy-lang/issues/37))

- **Why:** the editor has 491 icons, and a window shows about 30. All of them in one image cost 40 M instructions and 8 MB at each start.
- **Decision:** the image begins with room for 32 and doubles when it is full. The start costs the same as without icons, 876 and 872 M instructions.
- **Floor:** the smallest window of macOS takes 724 M, with Metal 748 M, and one with a word in Amy 816 M. So a start has little left to gain. Of its memory, 46 MB are the three pictures that `CAMetalLayer` takes turns with.
  Two would save 15 MB. Not done: nobody has checked whether a screen with 120 pictures a second would miss some then.

### A sandbox asks once where a folder is ([#55](https://github.com/gkio/amy-lang/issues/55))

- **Why:** AmyBrew starts each program of a package in a sandbox. Its rules name the real path of about 17 folders, and the same list stood in them twice, for reading and for writing. Each time the system was asked again and the texts were made again.
- **Decision:** the list is made once and put into both rules. The rules are the same to the byte. That pays for the home folder of their own that these programs now get.
- **Not taken:** `/usr/bin/env HOME=...` in front of each program, as brew does it. One more program to start took 1.3 ms for each step, 14 % of a short one. `start` gives the variables to `posix_spawn` instead.
- **Numbers:** 200 steps, before the home folder and after both: 47,663 → 35,663 allocations, 7.4 → 7.8 MB allocated, a peak of 11.4 → 13.6 KB, and the same time (1.83 and 1.85 s, ordinary builds in turns).

### A download goes on where its connection broke ([#55](https://github.com/gkio/amy-lang/issues/55))

- **Why:** AmyBrew deleted what it had when a connection broke, tried once more from zero, and then gave up. A file that is longer than a connection lasts never came.
- **Decision:** the first request is the same as before. Only after a break the next one asks for the rest, as long as each one brings something, and at most 100 times. If the sum is wrong in the end, or the server cannot send a part, the
  file is loaded from zero once more, as before.
- **A wrong result on the way:** a broken download without a sum was taken for whole. With `--retry`, curl 8.14 forgets the error, and with several files its status is only that of the last one. Now curl says for each file how it ended, and
  has no `--retry` where its word is all there is.
- **Numbers:** 50 MB over connections that break after 15 MB: 30 MB loaded and failed → 50 MB loaded and here. Without a break, the same requests as before.
- **Not taken:** going on without a sum. Nobody would see that the file on the server is another one by now, so these start again from zero, once. Adding up the sum again after each break: the cost grows with the square of the breaks. Giving
  up on a connection that is silent for a minute: a server that thinks for longer worked before.

### JSON escapes do not depend on where they are

- **Why:** `JSON.stringify` loaded 16 bytes, used the first of them that needs an escape, and loaded the next 16 behind it. So each step waited for the one before, at every quote and line break in source code, logs or HTML.
- **Decision:** the next 16 bytes are always 16 further on. On ARM, `amy_widen` puts all backslashes between them at once, with a table that says where each of 8 bytes goes, so no branch depends on the text. x86-64 goes through a mask with one bit
  for each escape and looks up what each byte becomes, since the older ones cannot move bytes by a table. So does ARM for bytes that become `\u0001`.
- **Not taken:** only the mask, also on ARM. That is about 150 lines less, and as fast on a text of 150 KB that is written again and again. On 8 MB of source code it took 0.54 instead of 0.19 ns.
- **Cost:** about 6 KB in programs that write texts as JSON, most of it two tables. Allocations are the same.
- **Numbers:** the least of several rounds in turns, M1 Max in use. Not measured on x86-64.

| ns for each byte | Before | After |
| --- | ---: | ---: |
| 8 MB of source code, one of 28 bytes | 1.05 | 0.19 |
| 1.2 MB of HTML, JavaScript and Markdown, one of 47 | 0.81 | 0.15 |
| 7.5 KB, one of 30 | 0.76 | 0.16 |
| 1.6 MB, every second byte | 4.96 | 0.16 |
| 12 bytes with a line break | 1.74 | 0.94 |
| 1.6 MB without any | 0.05 | 0.06 |

### A large program is compiled in units ([#6](https://github.com/gkio/amy-lang/issues/6))

- **Why:** one `clang` uses one processor. `amy run` of AmyBuild took 17 s after an edit on a busy M1 Max, nearly all of it there.
- **Decision:** `units.rs` cuts the IR into modules, and as many `clang` as there are processors compile them. It was up to eight, and is one for about 2,000 lines, 100 at most, since
  [only what changed is compiled](#after-an-edit-only-the-units-that-changed-are-compiled-40). Small functions are in each unit that calls them, a function with one caller is in
  the unit of that caller, and a variable that only one unit uses stays its own. Only for `amy run`, `amy build --quick` and programs of 16,000 lines of IR or more.
- **Not taken:** `llvm-split`, which copies nothing: `jsonfmt` needed 2.8 times the cycles. Without our copies it was 1.4 times. The same number of functions for each unit, the largest first, instead of the
  order of calls: 3 % more. Units for each `amy build`: its programs run often.
- **Cost:** the program under `amy run` needs 0 to 4 % more cycles, so compare speed with `amy build`. A little more processor time, but all at once, and as many processes of 40 to 120 MB as there are processors instead of one of 60 to 260.
- **Numbers** (empty cache, M1 Max at load 45, the best of 2 in turns): AmyBuild 17.2 → 6.2 s, `usage` 5.3 → 1.2, `amyshrink` 5.7 → 2.4, `calls` 1.8 → 0.8, `jsonfmt` 1.0 → 0.4. `jsonfmt` then needs 0.98 times the cycles, with `--width 80` 1.04 times
  (41 and 45 runs in turns).

### `amy watch` makes its programs itself

- **Why:** from a saved file to the new output, most of the time was `clang -O0`, although `amy test` has a code generator of its own that needs 0.1 s for all of AmyBrew.
- **Decision:** `amy watch` uses `amy_native` too. It hands the program to a new process as machine code with a list of missing addresses, so the old program runs until the new one is complete.
  Whatever `amy_native` does not know for sure is noticed before that, and then `clang` makes the whole program for the rest of the session. Structs of floats for C, which every window needs, are no such reason any more.
- **Not taken:** a fork of the process, as in `amy test`: the frameworks of macOS do not work after one. Handing over the IR: 32 MB for AmyBrew instead of 9, and a mistake would show too late.
- **Cost:** programs that calculate for long run slower than from `clang -O0`: `fib` 1.15 times the cycles, `collatz` 1.4, `strings` 1.1, `sort` 1.07, `matrix` 0.97. `amy run` is for those. `amy test` needs 0.3 % more instructions.
- **Numbers** (M1 Max at load 200, medians in turns): one line 46 → 18 ms, `jsonfmt` 131 → 45, `calls` 210 → 57, `kanban` 173 → 53, `stats` 1,176 → 244, `edit` 1,516 → 311, `equalizer` 2,009 → 559, AmyBrew 7.1 → 2.7 s.
- **Still open:** nearly all that is left is reading, checking and generating IR for the whole program again.

### `amy build --quick` uses units as well ([#6](https://github.com/gkio/amy-lang/issues/6))

- **Why:** `amy build` of AmyBrew spends over a minute in one `clang`, on one processor, and AmyBuild 15 s.
- **Decision:** `--quick` uses the [units](#a-large-program-is-compiled-in-units-6) of `amy run`. Without it, a program is the same to the byte as before.
- **Not taken:** units for each `amy build`, since the 1 to 3 % could not be closed: copies of functions up to 50, 200 or 400 lines, of all functions, or copies that each unit has for itself left `jsonfmt --width 80` at 1.03 to 1.08 times the instructions
  and `jsparse` at 1.05 to 1.14 (100 lines: 1.03 and 1.06). They come from what LLVM only finds out about a function if it sees all calls.
- **ThinLTO over the same units:** no faster programs (`jsonfmt` 1.01 times the cycles, as with units alone), 20 to 60 % more processor time, 1.2 to 2.3 times as long as units alone, and Apple's linker put the tables of calls in another
  order from time to time, so the file was not always the same.
- **Cost:** with `--quick`, AmyBuild needs 1.03 times the cycles, and building takes more memory: 0.3 → 0.7 GB for AmyBuild, 0.8 → 1.2 for AmyBrew.
- **Numbers** (busy M1 Max, in turns, the least of 3 to 5, AmyBrew once): AmyBrew 73.6 → 25.5 s, AmyBuild 15.5 → 5.3, `amyshrink` 5.3 → 1.3, `jsonfmt` half the time.

### After an edit, only the units that changed are compiled ([#40](https://github.com/gkio/amy-lang/issues/40))

- **Why:** `amy run` of AmyBuild after a change of one line gave all 330,000 lines of IR to `clang -O3` again: 18 s of processor time. No unit had the same text as before, since functions, texts, loops and the places of calls are numbered from the start of the
  program, and units ended after a number of lines.
- **Decision:** the object file of each unit is kept under a hash of its text and of what `clang -###` answers, which is its version and all options that the compiler inside of it gets. In a unit, nothing depends on the rest of the program: a function has a hash
  of what it does in place of its number, if others have the same name, and what no other unit knows is numbered there. The program is cut before functions whose hash says so. What is about the whole program, such as the text with all places of calls, is in a
  small last unit. More and smaller units, so that less is compiled: 24 instead of 5 for `calls`, 91 instead of 8 for AmyBuild.
- **The places of calls** are numbers in the table that LLVM writes. `places.rs` puts those of the program into the object file. So `std/` and the generator know nothing of this, and `amy build` makes the same bytes as before.
- **Never another program:** clang gets what it would get without the cache, so the program is that of a clean build, byte for byte. Each file ends with a hash of its contents, and one that is damaged or cut off is made again. It gets its name when it is complete, so several
  builds at once do not matter. If anything goes wrong with units, `clang` gets the whole program. Units that nobody used for five days are deleted, as programs are.
- **Not taken:** a lookup from the numbers of a unit to those of the program in `std/core.amy`. It changed the reports of all programs a little, also those of `amy build`. Still smaller units: `clang` needs about as long to start as to compile 500 lines.
- **Cost:** 12 to 17 % more processor time if nothing is kept yet, since small functions are copied into more units, but that ends sooner too. The programs need the same cycles as with the old units (`jsonfmt --width 80` 1.00, `calls` 1.00, AmyBuild 1.01). For AmyBuild, 3 MB more in the
  cache, and one or two units for each edit next to the whole program, which was kept before too. From another folder, everything is compiled once more.
- **Numbers** (five usual edits, each from the state before: a comment, a text, a branch in a method, a new function, a new field in a struct; M1 Max at load 110 to 150, in turns, one run each): `calls` 1.4 to 1.9 → 0.2 to 0.5 s, 3.1 to 8.0 times sooner. AmyBuild 5.3 to 10.1 → 1.3 to 2.5 s, 2.1
  to 6.1 times. The first four changed 1 to 3 units of 24 and 91, the field 6 and 30. AmyBrew after one more line, one run at load 200: 35.8 → 11.3 s.
- **Still much to compile:** a new field in a struct that is used nearly everywhere, since it is in the code of all that touch it: 19 of 24 units of `calls` (2.3 times sooner) and 34 of 91 of AmyBuild (1.3 times).
- **Left:** what is not `clang`: reading and checking all files again (AmyBrew 1.3 s of processor time), cutting (0.3), and putting the units together.

### A long top level calls its functions ([#64](https://github.com/gkio/amy-lang/issues/64))

- **Why:** LLVM builds a function that is called once into its caller, whatever its size. For a program with 1,600 calls at the top level, `main` became one huge function, and the time for that grew faster than its length.
- **Decision:** from the 65th call on, calls at the top level that are in no loop are marked `noinline`. The top level runs once, so a call costs nothing there. A call with an arrow function is left alone, since that is only fast as a part of its caller.
- **Cost:** none found. The IR of 86 programs here is the same.
- **Numbers** (processor time on a busy Linux server): 100, 400 and 1,600 functions took 1.9 s, 20.8 s and over a minute, and take 2.7, 7.3 and 26.8.
- **Left:** a chain of 400 functions that each have one caller still becomes one function, which takes `amy build` 36 s. `amy run` needs 2.5, as it cuts the chain. Only a generated program looks like that.

### A change is added to a file instead of writing all of it ([#182](https://github.com/gkio/amy-lang/pull/182))

- **Why:** `"fs"` could only replace a file, so one more line meant writing everything again, and often reading it too. The kanban board wrote all cards for each change.
- **Decision:** `appendFile` in `"fs"`. The board stays one file: all of it as JSON, then a line for each change, with the version of the board and a sum. A start does the changes again. The first change after a start and each megabyte
  of lines write a new file, which takes the name of the old one. In any doubt the whole board is written as before: after an error, and if size or date of the file are not what this program left.
- **The trap:** ext4 brings a file that replaces another one to the disk within 5 seconds, but begins with appended data only after 30. So lines alone would lose more when the power fails. A thread calls `fsync` one second after a change,
  once for all changes until then, and a new file is on the disk before it gets the name.
- **Not taken:** the lines in a second file. Both belong together, but a backup can have one of them, and an older program shows the board without the changes. `fsync` before each answer: all others wait for the disk then.
- **Cost:** the program is 35 KB larger, and a start with a full megabyte of lines takes 0.2 s more. Looking at size and date takes 4 of the 56 µs of a change.
- **Numbers** (M1 Max at load 110, old and new in turns): one line more in a file of 16 MB 6.4 → 0.03 ms, the same for 256 KB. Moving a card over HTTP, median of 5 runs: 20 cards 1.0 → 0.34 ms, 2,000 cards (1 MB) 1.7 → 0.38, and with 40 MB of
  text 25 → 0.45, with 1.7 GB → 166 MB of memory.

### What moves looks only at itself, and is painted only if it can be seen

- **Why:** the transform or shadow between two others needs a place in a list of the sheet, and such places are used again. All of them were in one list, which each moving node searched from the start, and which
  was walked once more for each at the end of a picture. So the work grew with the square of what moves. And what is turned has a clip without edges, so nothing turned was ever left out of a picture: 400 moving
  cards of which 7 can be seen were painted 400 times.
- **Decision:** each `Mover` keeps its own places. When it is gone, they go to a list for their kind and length, from which the next one takes them. `drawTree` works out where the corners of a turned box are on the screen, and
  leaves it out if they are all beyond the same edge.
- **Came up:** letters that go on where their box ends vanished with the box once that was out of sight, also without any transform. Now the letters and their shadows count too.
- **Cost:** 8 % more instructions for painting a page of 1,600 nodes where nothing moves, which is 1 % of the picture.
- **Numbers** for a picture in which all cards move, in instructions: 1,600 cards 48.8 → 24.6 M and 6,400 cards 488 → 98 M. Painting 400 cards 3.2 → 1.0 M, with 29 instead of 801 quads.

### The language server in very large projects

Hardly anybody has one like these yet.

- **A program with more than 2 MB of imports** got a new process for each key, which read all of them again. The limit is there because the compiler never frees what it makes of a text. What the program imports does not count towards
  it any more, but only once, as the next process would need it too. A key with 2.9 MB in 200 files: 1,505 → 6 M instructions.
  **Cost:** a process may now hold the imports twice, and 2 MB of other text. It got to 125 instead of 111 MB with these files.
- **A file with thousands of mistakes** compared each of them with all others, to show those only once that two programs found. A set of them does the same. 2,500 mistakes: 687 → 154 M instructions in the server for a key, 10,000: 9,939 → 618.

### Large blocks on macOS take each other's place ([#198](https://github.com/gkio/amy-lang/pull/198))

- **Why:** macOS 27 uses a freed block of more than 2 MiB again only for one of exactly the same size, and one that `realloc` made larger never. It keeps the memory of all of them. So a program that read
  40 files of 1 to 40 MB, one at a time, ended with all 822 MB. Once a block of 4 MiB had grown, each one was given back when it was freed instead, and then nearly all of the time went to asking for the same memory again.
- **Decision:** arrays and texts from 2 to 64 MiB come from one range of addresses, 64 MiB for each, since addresses that nobody writes to need no memory. So any of them can take the place of any other, and it grows where it is. Those
  that were freed wait in a list in the `Depot`, by the same rule as empty pages: up to 64 MiB keep their memory, and more only if the program needed again what the system had back. A table says how much of each was ever in use, so the sum is right.
- **Whose block it is, only its address says** (`largeOf`), when it grows and when it is freed. What is in the range belongs to the list, all else to `malloc`. So no caller can mix them up, whatever size it names. If all 1,023 places are taken, or the
  system has no such range, `malloc` does it as before.
- **Not taken:** 64 MiB of addresses from `malloc` for each block, which its size had to tell from others: a block of `calloc` in the wrong place would have corrupted memory. Sizes that are powers of two, each with its own blocks: several of them wait at once
  then, and what grows is copied, 105 instead of 44 MB for the files. A fixed limit of 64 MiB: 40 arrays of 4 MB that are made anew each round took 1.8 times as long.
- **As before:** maps, Linux, blocks above 64 MiB, and programs without pages: with `--sanitize`, or with threads in a library or on an Intel Mac.
- **Cost:** what waits in the list, and 64 GiB of addresses, which tools show as virtual size. A program that cuts 40 files into lines had a footprint of 118 MB and has 144. The limit never falls again, as with pages.
- **Numbers** (M cycles, medians of 3 in turns on a busy M1 Max; memory is the most that was resident): the files 418 → 280 and 822 → 44 MB; 60 copies of a text of 8 MB 141 → 49; 50 times `filter` over a million numbers 194 → 108;
  200 times the same on ten threads 983 → 456 and 349 → 113 MB; 60 arrays of 3 to 6 MB from one thread to another 57 → 27 and 194 → 35 MB. Real programs hardly notice: AmyBuild with 16,000 modules takes as long and 596 instead of 572 MB, Sass 76 MB as before.

### `replaceAll` of a very large text makes its result once

- **Why:** the `text` benchmark needs 242 MiB. Its text has 95 and the result of `replaceAll` 96, so 191 are the floor. The result doubled as it grew, and while it moved out of the [range for large blocks](#large-blocks-on-macos-take-each-others-place-198), it was there twice.
- **Decision:** for a text above `LARGE` (64 MiB), `replaceAll` first makes room for its length and an eighth more. What is not used of so much needs no memory. Smaller results grow where they are.
- **Not taken:** the same from 4 MiB on: 3 % more cycles for texts of 5 and 50 MB. Giving each freed block above 64 MiB back to macOS: the footprint of the benchmark falls to 192 MiB, but a loop that makes arrays of 100 MB takes 745 instead of 288 M cycles.
- **Numbers** (M1 Max, medians of 9 in turns): `replaceAll` alone 241 → 192 MiB and 123 → 104 M cycles. The whole benchmark stays at 242 MiB, with 231 → 208 M cycles, as the freed result stays with the process, and the array of 2.6 million words
  (60 MiB) moves once, from a block of 48 MiB that is kept for the next one. 5 and 50 MB: as before. Not measured on Linux.

### `amy test` runs files side by side that nothing outside notices

- **Why:** one process ran all files, one after another, whatever they did. The other processors only compiled.
- **Decision:** `reach.rs` goes through all that a file can reach: calls, functions whose address is taken, kept ones, and what frees a value. If that leads only to C functions that calculate or print, each of them named in a list, the
  file can run next to others, and nobody has to say so. All others keep their one process and their order: files, network, processes, terminal, sound, windows, the time, threads, and each C function that is not on the list. `processes.rs`
  starts helpers, up to one process for each fast processor and 2 GB of memory, once everything is compiled and tests still run 10 ms later. Each process takes files in their order, and the report reads them in that order. So it keeps nothing: a process whose log
  is full waits until it is its turn. Go prints packages in the same way, but keeps the output.
- **If the list is wrong:** on macOS, each helper shuts itself in with `sandbox_init`, and the system ends it as soon as it opens a file, uses the network, or starts or signals a process. With a list that
  named every C function harmless, 24 files that share a path and a port and start processes still all passed, as they do one by one. If a helper cannot shut itself in, such as inside another sandbox, all run in one row. Linux has no such net yet, only
  the list. A file that was killed next to others, and on Linux one that failed in any way, runs again alone at the end, and the report says if it passes then.
- **Also:** the first process no longer ends in front of a file that has an executable or that does not compile, nor where a file writes to the pipe instead of the log. Each time, a new one had to wait until everything was compiled.
- **Not taken:** a flag, as Bun and Deno have it, since nobody would know which files are safe. A process for each test, as cargo-nextest does it: starting them takes longer than most tests. Helpers from the start: a copy of the process takes about
  0.4 ms, and 1,000 quick tests are done after 24. By what a file imports, since the compiler knows better what it calls. Whole files of the library as harmless: then a new C function
  in them would be so as well. Fonts: macOS asks another process for them, so tests of `"ui"` stay in the row (they took 0.98 instead of 1.24 s next to each other).
- **Cost:** 1.3 to 1.7 % more instructions to compile many files, none for a single one. 1 MiB at most for the output of each helper, and 11 ms of processor time to shut one in.
- **Numbers** (M1 Max with 8 fast cores, load 14 to 27, old and new in turns): 96 files that calculate 1.38 → 0.34 s (median of 7; the least 1.33 → 0.22), with 41 → 61 MiB for all processes. `apps`, where most of the time goes to files that need the system: 9.6 → 6.9 s. 1,000 quick
  tests in 100 files stay at 24 ms, a single file at 14. Helpers did not shut themselves in yet then. Since they do: 10.8 → 1.6 s for the 96 files, on a computer with a load of 260 (median of 5, in turns).
- **Left:** helpers wait until the last file is compiled, also if that is one for `clang`. `amy test --sanitize` still runs one after another.

### An empty array is a value, not a call

- **Before:** `[]` called `Array.withRoom(0)` and kept the result in a hidden variable, so the checker, the ownership pass and `clang` had a call to look through for each one.
- **Decision:** it is three zeros, as an empty array in a constant was already. So it can also be borrowed where `x ?? []` is only looked at.
- **Numbers:** instructions of the compiler without `clang`, one run each, M1 Max: AmyBrew 16.77 → 16.55 G, AmyBuild 4.66 → 4.61 G. The machine code of three of five benchmarks is the same, and the other two have the same amount to within 16 instructions.

### `amy test` holds less at a time ([#217](https://github.com/gkio/amy-lang/issues/217))

- **Why:** 1,000 small tests in 100 files took 65 MiB. Eight threads had 8 MiB each, and nearly all of that was the standard library, which each of them checks and compiles for itself.
- **Decision**, from the largest part to the smallest:
  - **As many threads as have enough to do**, one for each 40 KB. A small file can test a large program, so the largest test file is read first with all that it imports, and the others are taken to be like it. All threads go on with what was read.
  - **The IR is never there as a whole.** `generate_for_memory` hands it on in parts of 32 KB, `Translation` makes machine code of each, and the text is used again. If a file of the program names a library that only the linker finds, the text is kept until it is
    clear whether that is needed, and the generator stops as soon as it is.
  - **Small blocks are cut from large free ones** (`heap.rs`). A table or text that doubles left blocks behind that only something of the same size could use. The thread that reads the standard library leaves its own to the others.
  - **An `E` has 64 bytes instead of 80.** Only calls whose types are not settled yet were that large, and they have a box now. The arguments of a call and the statements of a block get room for exactly as many as there are.
  - **Type variables are not in the index of types**, where nobody looks for them. Most types are such variables.
  - `amy ir` and `amy build` ask for 4 KB for each function before they write IR. What is not used takes no memory.
- **Not taken:** two threads for the 100 files: 30 instead of 65 MiB with the old compiler, but 76 instead of 60 ms. Fewer threads for the parts of one file: 3 ms longer. Asking after each function whether another library is needed, if the parts are translated anyway: no gain.
  Translating all parts before the libraries are known: 10 % more instructions for tests of windows.
- **Cost:** 100 files with 1,000 tests took 27.6 instead of 27.0 ms in the last comparison, and 28.6 instead of 30.1 in an earlier one, before the last changes, so count that as the same. If the largest file imports little and others much, there are too few threads. `amy ir` of AmyBuild has a larger footprint,
  46 to 52 MiB, although 70 to 55 are resident: the allocator of macOS gives less back on the way.
- **Numbers** (M1 Max with 8 fast cores, other programs running, old and new in turns, medians of 9 or more): the footprint of all processes, in MiB, and M instructions:

| | Before | After | Instructions |
| --- | ---: | ---: | ---: |
| an empty test | 8.7 | 5.9 | 112 → 110 |
| 1 test | 9.6 | 6.4 | 127 → 125 |
| 1,000 tests, 1 file | 39.8 | 27.2 | 605 → 594 |
| 1,000 tests, 100 files | 65.1 | 28.4 | 1,057 → 716 |
| 10,000 tests, 100 files | 155.9 | 107.0 | 4,897 → 4,802 |

  `amy ir`, resident: AmyBrew 169 → 136, AmyBuild 70 → 55, `calls` 17.7 → 13.8, with 2 to 2.5 % fewer instructions. The IR of all 436 programs in `apps`, `benchmarks` and `examples` is the same.
- **Not measured:** Linux, where large pages can hide a part of this.
- **Left:** each thread still checks the standard library for itself, about 2 MiB. Bun needs 20 MiB for the 1,000 tests, on one core.

### `amy test` keeps less of each test

- **Why:** 10,000 tests in 100 files took 107 MiB. That is not the standard library any more: each of the eight threads takes about 600 tests at once, and held 9 MiB when they were checked, 11 KB for each test.
- **Decision**, from the largest part to the smallest:
  - **No second copy of a function whose callee cannot lend its text.** The compiler keeps each function that asks another one for a text as it was before the ownership pass, in case that one can [lend it](#a-method-that-returns-a-text-lends-it-to-who-only-looks-at-it). It is not checked yet at that point. But if
    a `return` in it is a template or a sum, it never can, and the syntax tree says so. Most tests that call `label(n)` or the like were kept twice.
  - **What an arrow function needs until it is finished is in a box.** It made each entry of the list of arrow functions 688 bytes large, for as long as the program was checked.
  - **A test file is let go of once it is compiled**, unless another file imports it. A thread kept all that it had parsed until the end, 0.7 MB for each of its portions.
  - **Most portions have the same size, 48 KB.** They began with 72 and ended with 40, and the largest decides how much a thread needs. There are also fewer of them now, and for each the standard library is checked again.
- **Not taken:** portions of 40 KB from the start: 3 MiB less than with 48, but 4.6 % more instructions than before. Freeing the code of each function once it is generated. 1 MB less is in use at the peak of a thread, but these are small blocks and the generator asks for large ones, so all of them together took 1 MiB more from the system. Large blocks that grow where they are, each with
  4 MB of addresses for itself, so that any can become any other: 1 MiB less for 0.6 % more instructions and 120 lines. Letting the compiling process forget machine code that it has placed: the number would fall, but the process that runs the tests still has the same pages.
- **Numbers** (M1 Max, 8 threads, other programs running, in turns, medians of 15), all processes, 10,000 tests in 100 files:

| | Resident | Footprint | M instructions |
| --- | ---: | ---: | ---: |
| before | 111.1 | 107.5 | 4,816 |
| no second copy | 103.0 | 99.4 | 4,751 |
| boxes for arrow functions | 98.0 | 94.5 | 4,746 |
| test files let go of | 92.3 | 88.8 | 4,742 |
| portions of 48 KB | 87.6 | 84.1 | 4,582 |

  The time fell from 85 to 79 ms (medians of 41). 1,000 tests, resident: 31.0 → 28.9 in one file and 32.7 → 30.1 in 100, with 1 % fewer instructions. 1 test: as before. The IR of all 460 programs in `apps`, `benchmarks` and `examples` is the same.
- **Not measured:** Linux.
- **Left:** Bun needs 54 MiB. Each of the eight threads still has about 8: 2 for the standard library, 4 for the checked code and types of its tests, where no part is larger than 0.6, and 2 that are free but have the wrong size. The process that runs the tests has 13.

### LSP tests reuse their large-stack workers

- **Why:** The fixture sweep started a new large-stack OS thread for each query or file, inside workers that were already scoped.
- **Decision:** Give each existing worker the same compiler stack size and run its fixture jobs there. Keep the fixtures, questions, assertions and worker count unchanged.
- **Measured:** Four affected tests took 309 to 256 seconds in two alternating Linux release pairs on four pinned CPUs, with 6,684 to 12 thread creations. This is the test sweep, not whole CI.

### Idle connections let go of large buffers ([#94](https://github.com/gkio/amy-lang/pull/94))

- **Why:** a connection of `serve` kept the buffers of its largest request and answer, and each large body was copied behind its head first.
- **Decision:** buffers over 64 KiB go when there is nothing to do. A body over 4 KiB is sent from where it is, with one `writev`. After a request over 64 KiB the
  memory stays for 100 ms more on Linux, in case that the client goes on.
- **Rejected:** letting go at once. Then each upload takes new pages from the system: on Linux 1 MB took 68 % more cycles and 16 MB took 96 % more. On a Mac that did not show,
  and there the 100 ms did harm: 40 connections that sent 2 MB each, one after the other, had their memory at the same time, and `malloc` kept 85 MB after they let go
  ([#208](https://github.com/gkio/amy-lang/issues/208)). So a Mac lets go at once.
  Also rejected: room for all of `Content-Length` at once, since then 60 bytes make the server ask for 16 MB.
- **Numbers:** 1,000 idle connections that fetched 1 MB each: 968 → 12 MiB. On a quiet Linux server, 9 runs in turns, cycles for each request: 40 answers of 1 MB at once -28 %,
  uploads of 1 MB -4 % and of 16 MB +1 %. 2,000 answers of 13 B and up to 100 of 60 kB at once need the same instructions within 3 %, and their cycles differ by more from run to run.

### A connection has a stack only while there is a request

- **Why:** each connection of `serve` had a light task that waited for the next request, with a stack: 16 KB on a Mac, and all that the deepest call of the handler ever used. An earlier version put connections into a list after 1 to 2 seconds of silence,
  but only if there were more than 256. So 300 connections took 20 KB each, and Bun needs 9.
- **Decision:** the task that waits for a client needs [no stack](#a-light-task-that-waits-has-no-stack). `onStack` lends it one of the same thread for the handlers, until all requests that have arrived are answered. The list, its queue of the system, and the
  task that gave out new tasks are gone. One task still looks for those that are silent for longer than `patience`.
- **Not taken:** *a light task for each request*, which the connection joins. That is simple, but it goes through a queue and a lock, and often to another thread: 20 → 26 µs of a processor for each request with 8 threads. *Making the date for each stay
  on a stack*: 2,000 instructions more for each request, so it stays with the connection.
- **Cost:** a connection can be closed up to a sixteenth of `patience` late, 4 s for the usual 60, where it was 2. As long as there is a connection, the server wakes up as often, also if there are only few.
- **Numbers** (busy M1 Max, median of 5 runs in turns, a handler that returns a short text): 300 idle connections 20.3 → 2.6 KB each, 6,000 connections 15.0 → 2.2, and after 3 s of silence 5.0 → 2.2. Processor time for each request: one thread 10.3 → 10.1 µs,
  8 threads 20.6 → 20.1, and with 512 connections 21.2 → 20.9. The most memory with 512 busy ones: 12.7 → 5.1 MB.
- **Earlier numbers** for the list, with 16,000 idle connections: 322 → 32 to 45 MB.

### Comparing with what can be `null` copies nothing

- **Why:** in `file.folder == name`, where only `folder` can be `null`, both sides had to have the same type first. So `name` became a `string | null`, which owns its text: a copy, freed right after the comparison.
- **Decision:** a function for each order, `sameOrNull` and `sameAsOrNull` in `core.amy`, asks for `null` and then compares as usual. Both sides are arguments that it only looks at, so the rules about owners are those of any call.
  It is used if both sides are the same type but for the `null`, and that type has something to free. Structs and arrays work the same way. Before, these did not
  compile there if the one that cannot be `null` belonged to something.
- **Not taken:** lending a text to the new `string | null`. That needs new rules about owners, and the parameters of [#221](https://github.com/gkio/amy-lang/issues/221) need them, not this. A union (`entry.key == name` with `string | i64`) still copies, and so
  does the text in `file.tag == { name }`.
- **Cost:** none found. Numbers have no owner and take the way they took, so programs without such a line keep their machine code.
- **Numbers** (M1 Max, 5 rounds in turns, median cycles for each comparison): `file.folder == folder` over 10,000 files 35.8 → 4.0 (172 → 20 instructions), as fast as with `file.folder != null &&`
  in front. Names of up to 23 bytes 6.9 → 1.9, `issue.owner != issue.title` 32.6 → 5.0.

### Each `bool` of an array is a byte ([#98](https://github.com/gkio/amy-lang/pull/98), [#164](https://github.com/gkio/amy-lang/issues/164))

- **Why:** items were read and written as `i1`. LLVM handles many bytes at once, but single bits one by one. So every loop over a `bool[]` took one item at a time.
- **Decision:** an item is an `i8` in memory, with a `!range` of 0 to 1. Variables and fields stay `i1`, see [below](#tried-and-dropped). Two cases stay `i1` as well, since LLVM
  misjudges what they cost:
  - **Rows of rows, not on ARM:** `field[y - 1][x] ? 1 : 0` and its neighbors, as in the game of life. LLVM gathered the bytes in a register first, 1.4 times as long.
  - **`map` over 64-bit integers, on x86-64 without `--cpu`:** SSE2 cannot compare those, and LLVM thinks that it is cheap: 1.6 times as long. On the web also for `f64`, and in plain loops.
- **Rejected:** `-fno-slp-vectorize` for all programs, and x86-64-v2 as the least processor: both change far more than this.
- **Numbers** (quiet Linux server, ns of time for each of 16,000 items, least of 7 runs in turns, before → after): `xs[i] = !xs[i]` 0.36 → 0.02, `a[i] != b[i]` 0.84 → 0.04,
  `out[i] = bytes[i] > 100` 0.41 → 0.03, `f64` 0.68 → 0.35. In Node, 0.66 → 0.03, 0.37 → 0.06 and 0.65 → 0.06 for the first three. The two cases above have the same machine code as
  before, and so have all benchmarks but `sieve`, which takes 19 % less.

### `Security`, `CoreFoundation` and `AudioToolbox` are loaded by their first call ([#103](https://github.com/gkio/amy-lang/issues/103))

- **Why:** a program that names a framework of macOS loaded it at each start, with some 280 libraries that it needs, also if it never called it. For AmyBrew that was half of the start.
- **Decision:** `amy build` passes `-delay_framework` to clang, so the linker puts a check in front of each call. `dlsym` finds constants as before: if a name is missing, the frameworks are loaded and it is asked again.
  Every doubt means loading at the start, with the same code as before: another library, Objective-C, a function that finds things by name (`dlopen`, `CFBundle…`), Intel, a macOS before 15, or a
  linker that did not write the checks, which `amy build` looks for in the finished program. Of 602 programs in the repository, none got other code. AmyBrew qualifies since it asks `dlsym` without `dlopen`.
- **Not taken:** `-lazy_framework` saves another half a millisecond, but only in programs built for macOS 27, and AmyBrew is built for 15. The option in the module, next to `-framework`: the linker takes it, but makes no checks, and the first call crashes. All frameworks of the system: each has to be C and nothing else, and somebody has to look at that.
- **Cost:** a program that does call them starts slower, since loading them later is more work: 14.4 → 17.0 M cycles, 6.9 → 7.2 ms. Where the linker cannot do it, such a program is built twice. `amy run` and `amy profile run` load them at the start as before.
- **Numbers:** least of 40 starts in turns on a busy M1 Max with macOS 27, cycles least of 7:

| | Time | Cycles | Memory |
| --- | --- | --- | --- |
| `amybrew --version` | 5.4 → 3.0 ms | 12.7 → 8.6 M | 5.2 → 2.2 MB |
| `amybrew list`, 60 packages | 5.7 → 3.4 ms | 12.8 → 9.0 M | 5.7 → 2.7 MB |
| `amybrew info jq` | 7.2 → 4.4 ms | 16.0 → 10.9 M | 7.0 → 4.0 MB |

- **`AudioToolbox`:** a game loaded it with 650 libraries at the start, also without a sound. 600 steps of `examples/dungeon.amy`: 5.56 → 2.73 MiB resident (Rust, whose version has no sound: 2.62), 57.0 → 52.6 M cycles. A program that opens
  the device takes 25.4 instead of 23.4 MiB, and opening it 94 and 111 ms, median of 7 on a busy M1 Max with times from 82 to 171.

### LLVM knows that a length is never negative

- **Why:** `for (let i = 0; i < count; i++) to[i] = grey(from[i * 4], from[i * 4 + 1], from[i * 4 + 2])` took one pixel at a time, 13 times as long as C. If a length may be any
  number, `i * 4 + 1` may wrap around before a check fails, so LLVM cannot tell how many rounds there will be. In small programs it does not show: there, the function becomes a part of its caller, and
  LLVM sees how long the arrays are. It takes a function that stays one, with arrays from a list, a struct or a file.
- **Decision:** in functions with an index like `i * 4`, the length of a parameter has `range(i64 0, -9223372036854775808)`, and the one that an index loads has `!range`, as rustc does for slices. All checks stay, and
  LLVM does up to 16 items at once until one would fail.
- **Always true:** an array only grows by what it has memory for, `pop` looks for 0 first, `slice` checks both ends, and the standard library adds what the system read only if that was no error. `__text` asks for it. The array
  inside of an owned text gets no hint, since a short text has letters where the length would be.
- **Not elsewhere:** nothing gained without a product in the index, and `sieve` with its `composite[j]` took 5 % longer. All nine programs of `compare.py` have the same IR as before, and so have 336 of the 353 in the
  repository.
- **Left out** also in a function that uses `xs[at + 3]` and then an item before it, such as `xs[at]`, or some `xs[at + k]`: [it made blending slower](#tried-and-dropped). So premultiplying, RGB to BGRA and a grey that reads
  blue first are as before, although they would gain up to 5 times. Written out, blending has the same indexes as they have.
- **Cost:** one pass over the code of each function. A loop that counts one channel and marks another in the same array went from 100 to 107 M cycles. Usual histograms are the same, or 9 % faster.
  With `const at = i * 4` and `xs[at + 1]`, no index has a product, so nothing changes.
- **Numbers** (M1 Max in use, Apple clang 21, 40 million pixels for each, M cycles of the whole program, the least of 7 runs in turns):

  | Loop | Before | After |
  | --- | --- | --- |
  | Grey, with arrays as parameters | 136 | 16 |
  | Grey, as a method with `this.pixels[i * 4]` | 162 | 20 |
  | Copy 4 bytes for each pixel with an inner loop | 148 | 18 |
  | Half the size, from pairs | 93 | 11 |
  | Mix two sounds in place | 151 | 48 |
  | The brightest pixel | 105 | 39 |
  | Blend: five forms | 138 to 390 | 138 to 396, with the same instructions |

### A group that ends early looks for tasks only if some can wait in it ([#99](https://github.com/gkio/amy-lang/pull/99))

- **Why:** a group that ends early looks at every light task of the program. If a group is cancelled in which n tasks have a group each, all n of them did so again.
- **Decision:** no look if all tasks of the group are over, or if a group around it was cancelled, since whoever did that looks for everything below. Limits that run out together share one.
- **Rejected:** a list of tasks for each group. It made more cases cheap, but Skynet took 2 % more instructions.
- **Numbers** (Linux server, one run each, before → after): ending 4,000 tasks with a group each took 963 → 107 ms with one thread, 3,744 → 562 with 4 and 2,548 → 579 with 16.
  Starting and joining a task, and leaving a group whose tasks are over, take the same.
- **Safe because** the one report of the race detector was another mistake, at the end of the program, which [#201](https://github.com/gkio/amy-lang/pull/201) fixed. With that fix, 10,000 schedules
  passed. A model of three tasks in nested groups never hangs in any order of steps, and does if one of the two conditions is wrong.

### Items behind a condition are read in any case

```js
for (let i = 0; i < xs.length; i++) if (on[i] != 0) s += xs[i]
```

- **Why:** LLVM may not read `xs[i]` before it knows that the program wants it, since the address could be wrong. So it took one item at a time, with a jump for
  each. Moving only the read up is not enough: LLVM put it back behind the condition in most loops.
- **Decision:** the body of such a loop has no jump (`flat.rs`): a round reads these items first, works out both sides of each condition, and the condition chooses what is
  added. That is so for loops that start at 0 and only add up or count whole numbers, also with `&&`, `||`, `? :`, `else` and `const`.
- **Safe because** each round checks right before such a read whether the item is there. If it is not, the ordinary loop goes on from this round, which has done nothing yet,
  so nothing is read or reported that the program did not ask for. LLVM finds by itself that these checks always hold, since the limits are compared before the loop.
  Where it does not find that, the loop is slower, but right. Bytes are counted in blocks of 192, which are checked as a whole.
- **A limit:** what a round reads and works out in vain is at most 24 bytes, such as two numbers of 64 bits and one step with them. If the condition never holds, the
  processor foresees that, and then more is slower. Without the limit, 5 million items, 100 million in all, took 224 → 185 with one column, 225 → 224 with two,
  223 → 255 with three and 224 → 446 with six.
- **Left as they are:** sums of fractions, since they have to be added up in order: that leaves no SIMD, and each item then waits for the one before, 3.3 times as long
  if the processor foresees the jumps. Fractions in a condition are fine. On x86-64 without `--cpu`, also loops that compare or multiply integers of 64 bits, which SSE2
  cannot do. The web, since nobody measured it. And all else that a loop can do, such as calls, `break`, `continue`, texts, arrays of arrays, or changing an array.
- **Numbers** (M1 Max in use, M cycles of the whole program for 40 million items, least of 3 runs in turns, half of the items chosen at random):

  | | 10,000 items | 160,000 items |
  | --- | ---: | ---: |
  | `if (on[i] != 0) s += xs[i]`, `i64` | 68 → 28 | 372 → 34 |
  | the same with `i32` | 66 → 19 | 358 → 24 |
  | `if (on[i] != 0 && k[i] < 500) s += xs[i]` | 372 → 47 | 614 → 55 |
  | `if (a[i] != 0 && b[i] != 0) n++`, bytes | 315 → 10 | 422 → 17 |

- **What could have become slower:** 10 kinds of loops whose condition never or always holds are between 4 times faster and 5 % slower. The first loop with 10 million
  items, far more than the cache holds, 400 million in all, of which 520 M cycles only fill the arrays: 1531 → 761 with 1 % chosen, 4336 → 743 with 50 % and
  951 → 758 with 99 %. With none chosen, 607 → 592 for 100 million. Loops of 3 to 50 items: 1.1 to 5 times faster.
- **Not measured:** x86-64. All loops of the table but the third use SIMD there, and `llvm-mca` expects 0.1 to 2 cycles for an item, where the old ones take 2 to 4 if
  each jump is foreseen and the item is wanted. If it never is, and the arrays are not in the cache, a server with slow memory may lose.
- **Who has it:** programs with columns in arrays of their own, and masks. No loop of `std/`, `apps/`, `benchmarks/` and `examples/` is one, so their IR is the same.
- **Tried, and left out so that the rule stays simple:** the largest of some items (384 → 24), `out[i] = on[i] ? xs[i] : 0` (434 → 43), `continue`, and rows of rows. All of them
  worked in random programs, but each needs a reason of its own why it is right.
- **Still open:** fields of structs in one array (`if (r.on) s += r.pay`), callbacks such as `xs.map((x, i) => on[i] ? x : 0)`, loops that do not start at 0, and stores
  behind a condition.

### Threads share the stacks they are done with

- **Why:** each thread had its own list of stacks without a task. A task often ends on another thread than it began on, so one thread made new stacks for ever while others kept more and more. None is freed before
  the program ends, and whoever cancels looks at all of them.
- **Decision:** one list for all threads, with a short lock. A thread asks it only if none of its own 64 is left, and gives to it only if it has 64.
- **Not taken:** moving 32 at a time, as Go does (`gfput` and `gfget` in `runtime/proc.go`). Giving back the memory of a stack is a call of the system and costs far more than the lock.
- **Cost:** if 8,000 tasks that do nothing end at once, again and again, each takes 5.6 → 6.0 µs of processor time with 4 threads and 6.1 → 6.3 with 10, but 8 and 14 % fewer instructions.
- **Numbers** (busy M1 Max): 200 tasks at a time that begin on some threads and end on others, 4 threads: 1,800 to 3,100 → 393 stacks after 40 rounds, and 394 after 400. A server that gets 160,000 connections, 50 at
  a time: 59 → 14 MB. Cancelling one task after 80,000 others: 1,065 → 98 µs.

### `amy bench` does not call equal functions different ([#48](https://github.com/gkio/amy-lang/issues/48))

- **Why:** on a busy computer without counters for cycles, one of two equal functions was "3.2 % more (+1.9 % to +4.2 %, 95 % sure)". CI failed for it now and then.
- **Decision:** three things. All of the interval has to be beyond the threshold of 2 %, [as in Criterion](https://github.com/bheisler/criterion.rs/blob/master/src/report.rs), and not only its middle. And the size of a batch comes from the
  fastest of five: before, one that the system interrupted made all 101 too short. And the batch a tenth from the fastest has to differ as well: other programs only make a batch slower, and they can meet one of two equal functions in
  most of its batches. The same batch says whether a function does nothing.
- **Rejected:** judging the differences within the pairs. No wrong answer either, but 250 of 400 were not clear, since a pair is spoiled if one of its two batches is.
- **Cost:** a difference of 2 to 3 % that is real is more often "not clear". The same time.
- **Numbers:** 200 runs, 14 at a time on 8 processors of a Linux container: equal functions called different 8 → 0 times, not clear 23 → 4, a function that is really slower found 194 → 200 times, and one that does nothing 176 → 200 times.

### JSON remembers the order of many fields

- **Why:** the reader goes over the fields of a struct in their order and compares each key with the next one in the text. In another order it finds about one for each time that it goes over all of them, so 200 fields took five times as long.
- **Decision:** if it went over all fields and the object still goes on, the order is another one. From then on it first tries the field that came at this turn the last time, in a table of 2 KB for the whole program. A wrong guess costs one comparison, and types can share a place.
- **Only from 40 fields on.** With fewer, comparing eight bytes at once is faster than asking: 4 to 28 fields took up to 12 % more cycles. The machine code of these is the same as before.
- **Rejected:** a [hash of the key](#tried-and-dropped), which cost usual objects 5 to 16 %.
- **Cost:** objects with 200 fields in the order of the struct take 9 % more cycles, with 50 fields 7 % fewer.
- **Numbers**, cycles for each field, median of 7 in random order: 50 fields turned round 75.3 → 48.2, shuffled 54.9 → 49.2; 200 fields 197 → 89 and 117 → 92. 6,000 random objects with unknown, escaped, missing and double keys and mistakes in them are read as before.

### `print` writes a long text from where it is

- **Why:** `print` made the whole line first, so it copied a text to put a line break behind it. A file was in memory twice.
- **Decision:** a text above 64 KB, which was written at once in any case, is written from where it is, and then the line break. Numbers and all other types are not asked.
- **Not taken:** the same for `` print(`...`) ``, where the text has to be made in any case.
- **Cost:** two instructions for each short text, and no cycles that can be measured: 29.9 for a line as before. A long line takes two calls of the system instead of one.
- **Numbers:** a file of 100 MB: 202 → 102 MB, 80.9 → 42.9 M cycles, as `writeOutput`.

### Zeros in front of a JSON number are no digits

- **Why:** a number of up to 19 digits is made at once, and one with more goes to `strtod`. The zeros of `0.0012…` counted as digits, so small numbers with 17 of their own, as most programs write them, took the slow way.
- **Decision:** the zeros are counted only where a number would be too long, in the function that calls `strtod` otherwise. So the usual way stays as it was.
- **Rejected:** counting them in front and going on in the usual way. The reader then kept less in registers, and usual numbers took 11 to 18 % more instructions.
- **Numbers**, median of 9 in turns for each number read: `0.00` and 17 digits 131 → 50 cycles, 636 → 280 instructions. 16 digits 197 instructions and 38 cycles, three and three 199 and 46, both as before. 400,000 random numbers are the same
  as with `strtod`.

### JSON is checked for UTF-8 once, when it is finished ([#61](https://github.com/gkio/amy-lang/issues/61))

- **Why:** a `string` can hold any bytes, and JSON may not. This costs time and is no gain: without it, other programs refuse what Amy writes.
- **Decision:** the writer collects the bits of all texts while it copies them. Only if one is not ASCII, or a text needed an escape, it goes over the finished JSON, 64 bytes at once, and
  looks closer only at blocks that are not ASCII. A first look finds all that may be wrong, and the exact one runs only there. Zig and Go check each text when they write it, too.
- **Rejected:** checking each text on its own, and scanning JSON whose texts are ASCII (+19 % cycles for a small object). A `string` that is always UTF-8 would cost nothing here, but `slice` up to 4 times
  as much, and it would change programs.
- **Cost** (cycles, Linux x86-64 with SSE2, middle of nine runs in turns): canada the same, citm_catalog +9 %, twitter, much of which is Japanese, +38 %, a small object +4 %, the same in Russian +21 %. Long
  Russian texts take 2.2 times as long: the check takes 0.9 cycles for a byte there, as much as writing it.
- **Still open:** moving bytes by a table, as simdjson does, needs fewer instructions. ARM always can, x86-64 only from SSSE3 on.

### AmyBuild only checks generated paths when copying public files

- **Why:** The collision check compared each public file with all earlier public files, even though their paths are distinct.
- **Decision:** Check only the prefix of outputs that were generated before the public directory walk. Generated files still win on matching paths.
- **Measured:** Full build with 10,000 public files: 397 to 117 ms on Linux x86-64 and 1,112 to 917 ms on Apple Silicon. Eight alternating measured runs after two warm-ups. Four fixtures emitted identical files, including generated files that collide with public files at the root and in a subdirectory.

### AmyRepo opens a workspace by its dates ([#118](https://github.com/gkio/amy-lang/issues/118))

- **Why:** every run read all settings and source files again and made the same graph. 97 % of a run was the system: opening a file costs macOS ten times as much as telling its date, and with more than
  three or four threads they only wait for each other. No change of the code around it could have helped.
- **Decision:** all that is known is one block of bytes, with numbers and texts where commands read them, so there is nothing to unpack. The next run asks for the dates of all files and folders once, on four
  threads. Then it reads only source files that changed, and puts the graph together again only if they import something else. If names or settings changed, the projects are made again from texts that are in the block.
- **Git is asked last.** Its index has the dates as well, so both are compared here. Three processes that took 80 ms became none, or one for the files that a date cannot decide. What is
  unusual, such as submodules or another version of the index, goes the old way.
- **Not taken:** a daemon, since a run without one is near the floor. One call for all dates in a folder (`getattrlistbulk`) took two to three times as long as one `lstat` for each file, since each folder has to be opened. A table with one bit
  for each pair of projects instead of lists of edges: 12 MB and 3 ms to make for 10,000 projects, and lists answer in 3 µs (`benchmarks/amyrepo/closure.amy`).
- **A new worktree** has other files with the same content. Git's index has a hash of each content, and says with its dates whether a file still has it. So what a file imports is kept by hash, size and kind of
  file, for all worktrees of a repository. The size is part of it because Git can write another text than it hashed, with other line ends or for Git LFS.
- **Not taken for the first run:** reading sources out of Git's packs, one mapped file instead of thousands. Unpacking costs more than opening: with 4 threads on Linux, the sources of Nx took 79 instead of 28 ms and those of Vite 13 instead of 11.
  Only Babel with its 19,650 tiny files gained, 50 instead of 85. No tool we read finds imports that no package.json names without opening every file once.
- **What misled us:** a folder gets another date when a program puts a new file in the place of an old one, as Git and many editors do. So it also counts whether the names are the same. And a test of what is kept proves
  nothing if all files are younger than the moment in which a date can be trusted: it has to set the clock.
- **Cost:** 190 bytes on disk for each file, and the first run is as slow as before.
- **Numbers:** 1,000 projects with 9,034 files, medians in turns: `projects` 136 → 15 ms, `affected` 207 → 17 ms, with a new file 49 ms, and 22 → 7 MB. 10,000 projects with 90,259 files: 1,374 → 113 ms and 2,172 → 113 ms. The dates alone
  take 7 and 95 ms in C.
  In a new worktree, 16 runs in turns on a very busy Mac: 244 → 145 ms, and 479 → 269 ms of processor time.
- **On Linux the costs are elsewhere:** 5,000 files are open and read in 18 ms with 4 threads, and a first run needs 330 M instructions of its own against 280 M of the system, with no function above 3 %. A new worktree takes 1,247 → 883 M cycles, and too little
  of that shows in the time of a shared server. There the same work took 534 to 3,489 ms of processor time, so count instructions (`perf stat`) and not time.
- **Still open:** `readFile` asks for the size with two `lseek` for each file, where one `fstat` would do.

### Folders are renamed first, and deleted by several threads behind ([#206](https://github.com/gkio/amy-lang/issues/206))

- **Why:** `rm -rf` of 50,000 files takes 4.2 s, and nearly all of it is the kernel changing folders. No program can do that much faster, but nobody has to wait for it.
- **Decision:** `amyrm` renames the folder, and a second process deletes it. The unit of work for a thread is what one read of a folder gives, not a folder, so one huge
  folder is shared too. A folder counts what is left in it, and who deletes the last of that removes it, so nobody waits. The first 100 files need no threads.
- **Rejected:** a unit for each folder. The C program that does so has one thread for 20,000 files in one folder, and needs 1,652 ms there instead of 1,138. Buffers of 64 KB: the same time as
  16 KB, and more memory.
- **Numbers** (M1 Max, load 3, 10 rounds in turns, before = `/bin/rm -rf`): 50,000 files return after 4,176 → 8.5 ms, and the space is free after 3,777. With `--wait` 10,000 files take
  948 → 565 ms, 50,000 take 4,176 → 3,691, where C needs 3,498. The processor works 1.5 to 3 times as long. One file takes 2.8 → 4.1 ms. [All results](../benchmarks/rm/RESULTS.md).
- **Watch out:** the same comparison gave 2.8 times for 50,000 files at a load of 115, and 1.1 at 3. Four threads get more of a busy computer than one, which is no merit of the program.
- **Still open:** `--wait` was meant to be twice as fast for 50,000 files. On APFS it is not. Linux is not measured.

### Few items are one block, also when maps are nested

- **Why:** `parallelMap` works in blocks, never larger than a sixteenth of what is left. Of ten items, each was a block of its own, with all that belongs to one around it: 35 instructions for an item that takes 4. That was
  the largest part of Skynet, where a million items are maps of ten.
- **Decision:** fewer than 32 items are one block. In it, a thread only looks before each item whether somebody needs work, as it already did for slow items. The first map of all goes on item by item while
  it does not know yet whether calling others was in vain.
- **Safe because** nobody else reads a range, so there is no order in memory to keep. The thread looks before it takes the next item, not after: of two items, the second one would otherwise never be given away.
- **Not taken:** leaving out the group of a range until something is given away (some 8 of about 150 instructions for a map). A second loop for one thread, since its code would be there twice for one case.
- **Numbers** (busy M1 Max, 31 rounds in turns, the median): Skynet with `parallelMap`, one thread: 4.57 → 2.20 ms and 83 → 61 M instructions, Rayon 2.62 ms and 68 M. Eight threads: 0.94 → 0.64 ms, Rayon 2.28.
  Ten cheap items: 13 % fewer instructions.

### `join` calls the function of a task directly

- **Why:** `join` read the address of the function from the memory of the task. Others can have that address, so LLVM could not know what it is, and called it through the pointer. For Rayon's `join`, the function is a part
  of the type.
- **Decision:** `Task` holds the address of the function as well. Where `join` comes after `run` in the same function, LLVM puts both in place, follows the value and sees a constant. What a task needs that somebody else took
  has moved out of `join`, so that it is small enough for that. A task that its own thread runs in `join` no longer notes that it is over, since nobody asks.
- **Safe because** no order in memory has changed: who runs a task is still decided by the one exchange of its place. If this thread wins it, no other has seen the task.
- **Not taken:** keeping tasks to oneself until somebody asks, as Spice does and chili with 63 of 64 tasks. Between two looks, all others would find nothing while this thread is in a long task. A type for each function in `Task`:
  the same code, but `[group.run(a), group.run(b)]` would no longer be an array.
- **The ceiling:** without the fence in `put`, Fibonacci takes 1 % fewer cycles, and without the atomic exchange 6 %. A store with `release` instead of the fence takes 17 % more.
- **Cost:** 8 bytes more for each `Task`.
- **Numbers** (busy M1 Max, in turns): Fibonacci of 35, one thread, 15 rounds: 160 → 121 ms and 504 → 382 M cycles, Rayon 116 ms and 367. Fibonacci of 27, 31 rounds: one thread 3.36 → 2.61 ms, Rayon 2.55; eight threads
  0.72 → 0.60, Rayon 0.54. Skynet with `group.run`, 21 rounds: one thread 12.6 → 11.0 ms.

### The first `parallelMap` looks for one function in fewer libraries

- **Why:** before the first thread starts, `findSleep` looked for two functions of the system in all libraries there are, which took 17 of the 28 µs that making the pool takes.
- **Decision:** `RTLD_NEXT` instead of `RTLD_DEFAULT`, which only asks the libraries of the program: 7 µs.
- **Not taken:** `dlopen` of the one library is as fast, but a program that names `dlopen` loads [`Security` and `CoreFoundation`](#security-corefoundation-and-audiotoolbox-are-loaded-by-their-first-call-103) at its start.
- **Where the rest goes:** the system needs about 28 µs for the first thread and 10 to 13 for each other one, of which up to 5 are `mprotect` for the stack. The same in C, seven threads and nothing around the work, is the floor:
  148 µs when this took 173 (with the random numbers left out as well, see [Tried and dropped](#tried-and-dropped)). Rayon starts its threads before the clock.
- **Numbers** (busy M1 Max, 80 rounds in turns, eight threads, the first map of 100 items of 1.9 µs): median 152 → 142 µs, least 124 → 119. That is little more than the noise. The 10 µs were measured alone, 100 times.

### Who waits for a part of an array takes other parts of it

- **Why:** a thread that waits for a part only took work from the thread that has it. If that one had given everything on, there was nothing to take. With nearly all the work at the end of an array, the first thread was
  done after 0.6 of 4.3 ms and only waited from then on.
- **Decision:** it takes parts of the same array from any thread. The array needs all of them, so the wait does not get longer through something unrelated. Rayon takes anything there. Nobody may read a task before it has taken
  it, so the place says which array a part is of, in 15 bits above the address.
- **It looks elsewhere only after 8 µs,** and waits as long again after a part that took less than 2 µs. Looking at once, 100,000 cheap items took up to 4 % more instructions, because the last ones went back and forth.
- **Safe because** the mark is written and exchanged together with the address, in the same steps as before: a release fence before the place is written, and one atomic exchange that only one thread wins. If two arrays have the
  same mark, a thread takes work that it need not, and nothing else happens. `top` stays where it is if a task of something else was passed, since others still have to find that.
- **Not taken:** following the chain of who waits for whom, 5 % faster in an earlier try. Light tasks do not look elsewhere, since their stacks are too small for many parts inside of each other.
- **Cost:** 100,000 cheap items: at most 1 % more instructions.
- **Numbers** (busy M1 Max, eight threads, in turns): 10,000 items, the last 100 take 1,000 times as long: 25 rounds 4.15 → 3.14 ms, Rayon 3.80; 31 rounds on a busier computer 5.03 → 3.73, Rayon 5.51. The least 3.77 → 3.03, Rayon 3.28.

### AmyRepo runs tasks, and mostly does not ([#118](https://github.com/gkio/amy-lang/issues/118))

- **Why:** starting the programs is nearly all of a run in which everything has to be done, and no design gets below that. What differs by orders of magnitude is a run in which little or nothing has to be done. Bun and
  `pnpm -r run` then do all of it again, and moon and Turborepo work out again what each task depends on.
- **Decision:** the cheapest question first. The dates of all files are known from opening the workspace. If they give the same number as when all of it was done, only the dates of the outputs are asked for, and nothing
  is read or hashed. Otherwise each task gets one number for all that it depends on, with Git's hashes from its index, so only files that changed are opened.
- **Running:** a thread for each program starts it and waits for it. With one thread for all, 1,000 programs took longer in every round of a test in C, since `posix_spawn` keeps its thread for milliseconds. Output
  goes straight into a file. The task with the longest way behind it starts first.
- **What it costs to be right:** a second look at all dates after tasks ran, since a file that changed meanwhile is not what they saw. If a file was edited less than 20 ms before, its content is hashed again, and a very short run waits
  25 ms.
- **If everything has to run:** 300 tiny builds took 517 ms, and now 420, in turns, with 2,528 instead of 2,955 ms of processor time. A program in C that only starts them, in no order, takes 414 ms through `/bin/sh` and 358 without it.
  - `/bin/sh` of macOS looks which shell was chosen and starts that one, so each task cost one more program. Now the chosen one is started at once, under the same name. It behaves the same: the variables, options and version are equal.
  - Outputs that were just written had to wait 25 ms until their dates could be trusted. Now their content is kept instead if it is less than 4 MB, and the next run takes their dates.
  - What each task runs is read by all threads: 4 instead of 6 ms. All of it together needs 3 % more allocations, 122,690 instead of 119,151, and 4.8 MB at once as before.
  - **What is left:** 42 ms until the first task starts, of which 23 are for reading 3,000 source files the first time. They say what depends on what, so nothing can start before. Then 10 ms behind the last task. The rest is macOS: 1,200 programs that do
    nothing take 1,635 ms one after the other, 298 with 8 threads, and 247 with 10 as with 16. More or fewer tasks at once gave nothing: 469 ms with 10, 491 with 8, 509 with 14.
- **Result:** 300 projects on an M1 Max, in turns with the others: 10 ms if nothing changed, where Turborepo needs 160, Bun 862 and pnpm 1,855. After one edit 48 against 146, 666 and 1,372 ms. If everything has to run
  466 ms, and Bun as the next one 736. With 1,000 projects and nothing changed 71 against 707 and 5,688 ms, on a busier computer. Starting any program takes 3 ms.
- **Threads for dates:** six instead of four take 74 instead of 95 ms for 120,000 places in C, and 220 instead of 269 ms for `projects` with 10,000 projects on a very busy Mac, with 13 % more processor time. With 1,000 projects there was no gain, so only large ones get them.
- **Not taken: asking macOS what changed since the last run (FSEvents with `sinceWhen`).** It would not depend on the number of files, but it loses changes. Of 40 edits right before the question, 40 were missing. With a file of our own that is
  written last, and whose event we wait for, as Watchman does it, 1,870 of 6,000 edits still came after it, and the wait was 11 ms in the middle and 45 to 250 ms at p95. Going back a million events took 1.3 to 1.6 s.
- **Memory:** each task had its own copy of all variables. Now they share one list, and only what differs is their own: 119,151 instead of 132,088 allocations and 43.4 instead of 48.2 MB for a first run with 300 projects. A run
  without work needs 5,458 allocations and 1.1 MB at once, as before.
- **What was built is kept, and nobody waits longer for it:** 900 tiny tasks took 655 to 692 ms before and 663 to 687 with it, and 59 to 66 ms if all outputs were deleted. A run needs 157,000 instead of 140,000 allocations for it, and as before
  4.8 MB at once.
  - Rejected: one file for each result, 659 → 750 ms, since making files is what APFS is slow at. Small results of one run now go into one file.
  - Small ones are packed and large ones cloned. In C, 300 results took 24.5 ms packed and 47 cloned. 4 results of 40 files with 20 MB each took 650 ms packed and 3 cloned.
  - The names of results were made digit by digit, and each link was asked for twice. Once each saves 1 % of the allocations, and no time that repeats.
- **Results of others** are asked for all at once, by one `curl` for all of them, and only if this computer does not have them. If the server does not answer, the next minute goes without it, so that nobody waits for each run. They are sent
  at the very end, 256 MB at a time, since all of a batch is in memory: what is done is written down before, and a live screen never waits for an upload.
- **Source files stay closed** if the settings say that imports do not count, as they never do for Turborepo ([#227](https://github.com/gkio/amy-lang/issues/227)): a first run with 1,000 projects takes 138 → 86 ms
  and 519 → 293 ms of processor time, 12 rounds in turns.
- **Another version of a package** made everything run again, since the whole lockfile counted. Now it is read as a graph, and each project has a number for all that it reaches. Real lockfiles with up to 305 projects take 6 ms or less, and only
  when they changed: the numbers are kept. Runs without a change of the lockfile take as long as before.
- **While it watches,** the system says that something changed, and the dates say what. 300 projects on an M1 Max, 8 edits, from saving a file until its project is built: 32 ms, and 330 with `turbo watch`. Waiting takes no processor time. After 300 edits
  it had 29 MB and as many open files as at the start.
  - At first each event read all contents and all commands again: 49 ms for an edit. If the picture is the same, only files with other dates are read now, and commands only if a `.json` or `.env` file changed.
  - Where the system cannot watch all files, looking once a second took 30 % of a processor for the same reason, and 43 % while refused files were asked for again each time. Now it is 2 %.
  - It waits 15 ms until no more changes come, since going to another branch changes many files.
- **A service that writes very much** kept the screen busy: 28.5 MB of a log took 2.24 s until its last line was shown, and now 0.25, with 0.36 instead of 2.39 s of processor time (medians of 3 in turns on an M1 Max). Nearly all of it was the
  terminal that each task has.
  - Each new line copied all cells of the screen one row up. Now the rows have numbers, and only these move.
  - Letters went through the whole reader one by one. Now all up to the next sequence are written at once.
  - Each line that left the screen had two pieces of memory of its own. Now 1,000 lines share one text, and the oldest go together. So 50,000 lines are kept instead of 5,000 to 10,000, for 16 to 18 instead of 8 MB.
- **A screen that waits for its next second** hid news for as long: only one alarm could be set, and a shorter one that came later was dropped. Now the newest one counts. Our own checks pressed a key first, which hid it.
- **What misled us:** two versions with a cache each and one folder for both. Each one saw that the other had written its outputs, and built everything again.

### Problems are put into text while the ones before are written ([#287](https://github.com/gkio/amy-lang/issues/287))

- **Why:** 100,000 problems with their code are 38 MB of text. All of it at once would be in memory, so parts of 4,096 problems were made by all threads and then written by one, while the others
  looked for work without finding any: 45 % of the processor time.
- **Decision:** a task makes the next part while the last one is written. Files get a number in the order of their names, so that sorting compares two numbers and hardly ever paths. A line that is only
  printable ASCII is found out without a way out of the loop, which looks at many bytes at once, and copied as a whole.
- **Not taken:** counting lines again for each problem. An index of a file costs little, and is only made for files that are shown.
- **Cost:** 2.5 MB, since two parts exist at a time.
- **Numbers:** `full` 40 → 30 ms, `json` 33 → 26 ms, one thread 142 → 127 ms. The renderer of rustc takes 219 ms and codespan 103. What is left is mostly opening files and writing.
- **Numbers of the module:** in its [README](../apps/problems/README.md#speed).

### Other work of the same days

| Change | Commit | Result |
| --- | --- | --- |
| A `switch` over more than four texts asks for the length first | 0c12903 | 52 keywords: 55 → 4 ns for a word |
| `indexOf`, `includes` and `==` of numbers look at 8 to 16 at once | fdbe263 | 3 times faster for `i64`, 15 for `u8` |
| A short list that is only read stays on the stack | 052613f | a loop over `[a, b, c, d]`: 4.7 → 1.0 ns, and no memory |
| Threads have pages of their own for small values | 1e4e488, 3d68594 | no `malloc` for boxes in programs with threads |
| `T \| null` needs no more room if `T` has a value to spare | fd9313e | see ARCHITECTURE.md |
| JSON is read where it is | 3511d0e | no copy of the text |
| A choice between borrowed values stays a borrow | 333d013 | `(m.get(k) ?? "").length` copies nothing |

### Slice printable ASCII when making a source excerpt

- **Why:** For each bounds-check site, the renderer built a separate string for every character, even on a line of plain ASCII.
- **Decision:** Use byte offsets as columns for printable ASCII. Use cached line ends and keep the original renderer for tabs and Unicode.
- **Measured:** Full `amy ir` with 1,024 indexed accesses on one generated line: 5,436 to 93 ms on Linux x86-64 and 1,432 to 83 ms on Apple Silicon. IR and diagnostics matched byte for byte.

### Wrong results that came up

- A variable whose address was given away could lose what was written to it, if the function called itself last ([#87](https://github.com/gkio/amy-lang/pull/87)).
- `t = t + f(mut t)` saw the change that `f` made, an editor showed nothing for the second `t` in `t = t + 1`, and a statement that is only the name of a borrowed text read past its end (all #83).
- Baselines above their box were aligned wrongly, and `grid-row: 1000000` took 246 MiB (#84). A box lost the margins at its top while it was measured (#96).
  What was in a row on one baseline could stay where it had only been tried, if the row was measured once more and then found to be placed already ([#180](https://github.com/gkio/amy-lang/pull/180)).
- What was written before `__error()` could change the number that the program asked for (#88).

### Names find their declarations by counting ([#277](https://github.com/gkio/amy-lang/issues/277))

`apps/jsmodel` says what each name of a file means. Numbers are of `typescript.js` with 334,000 names that mean something, best of 20, three times in turns, M1 Max. All of it takes 20.5 ms, Oxc 22.3.

- **One pass from the root down, over the list of nodes from its end.** Each node leaves its parts one number, with the scope and what the part is to it. Nothing calls itself, and what has no parts and is no
  name ends at once. This is half of the time.
- **Declarations are put together by scope by counting.** Then one list, with the last symbol of each name, says whether a scope has a name already. No scope has a map, and no pair of scope and name is hashed.
- **Uses are resolved in the order of the text** with one list of what each name means right now. Each symbol keeps what it hides, so only the scopes between two uses are left and entered. Oxc keeps the unresolved
  names of each scope and looks them up in the map of each scope around it.
- **The 4,096 names looked up last** are found by three letters and the length, before anything is hashed: 4 % less time. Exact room for the symbols: another 0.5 to 1 %, and 3.6 MB less at most.

- **Names that are declared twice cost 1 ms of 21** ([#293](https://github.com/gkio/amy-lang/issues/293)). While uses are resolved, the list of what each name means shows at each `var` in a block whether something is
  between it and its function. In one scope, only names with several declarations are looked at again. No scope is searched for a name.

Tried without a gain: not leaving a number at names behind a dot, which mean nothing (the same within 0.5 %). Not tried: a map of our own. The one of the library keeps bits of the hash beside each place already, and its
random numbers keep it fast for names that somebody chose to be slow.

### Data files: find all places first, then follow them ([#285](https://github.com/gkio/amy-lang/issues/285))

`apps/data` reads JSON and YAML into one tree. Best of 20, in turns, M1 Max:

| | At first | Now |
| --- | --- | --- |
| Six `package-lock.json`, 6.8 MB | 10.5 ms | 2.8 |
| `pnpm-lock.yaml`, 2.1 MB | 5.3 ms | 3.4 |
| JSON with 5 MB of source text | 11.9 ms | 6.1 |

- **JSON waited for itself.** Where a text ends has to be known before the processor can look at the next one, about 105 cycles for each value. `apps/jsonfmt/index.amy` finds all quotes and signs 64 bytes at once, and `apps/data` now follows
  these places. What has comments or mistakes is read again by a reader that goes byte by byte and explains itself. So the fast one never has to know why something is wrong.
- **Plain and quoted texts of YAML** are looked through 64 bytes at once. Hashes in lockfiles are long, and spaces no longer stop it.
- **Texts with escapes** are put together in a page of 4 KB, and all are behind each other in one text instead of one allocation for each. Escapes that follow each other, such as a line break and tabs, have a loop of their own: 9.8 → 6.3 ms.
- **The tree has no lists:** what belongs to a value comes right behind it, and it knows where that ends. 16 bytes for each value, 10 allocations for a file.
- **AmyRepo and AmyCalls** take as long as before, AmyBrew reads JSON 15 % faster.
- **Without a gain:** a copy of the last bytes with zeros behind it, so that nobody asks whether the text has ended (4 %, and gone with the places), reading YAML through a pointer (nothing), and one text for all escapes alone (3 %).
- **Still open:** sonic-rs reads texts full of escapes in 3.4 ms. We check the escapes when the places are found and read them again later.
- **Changing one value reads the file twice and is still faster than `JSON.parse` with `JSON.stringify`** (11 against 32 ms for 6.8 MB). All changes become a list of small replacements, and the text between them is copied in one piece. Half of the time
  is the check: the result is read again and compared. The reader takes the new text over and gives it back, instead of getting a copy: peak 51.0 to 44.2 MB, copied bytes 20.5 to 13.7 MB, time the same.

### Code is written without spaces 64 bytes at once ([#278](https://github.com/gkio/amy-lang/issues/278))

`apps/jsprint/output.amy` writes JavaScript from its text and not from its tree, so what nobody changed is copied. `typescript.js` with 9.1 MB, best of 10, three times in turns, M1 Max:

| | At first | Words in a page | 64 bytes at once |
| --- | --- | --- | --- |
| Without spaces | 24.1 ms | 17.7 | 12.0 |
| Without spaces, with a map | 45.7 ms | 42.0 | 18.3 |
| As it was, with a map | 29.5 ms | 29.6 | 6.8 |

- **Words are collected in a page of 4 KB** and appended together. Before, each of 750,000 words was one call to `push`. A table with one byte for each kind of node says whether it matters.
- **`amy_marks` says where the spaces are in 64 bytes, `amy_words` where the words are.** From these come the end of each word and all marks for the map, without a look at single bytes. Text without spaces is in one line, so
  the line is looked up once for each piece and not for each mark.
- **What is seldom goes the old way:** files with spaces that are no ASCII, and maps of files that are no ASCII, whose columns count differently.
- **Comments are searched for `@` and `#` first.** Only few have one, and then come the four words that keep a comment: 0.8 ms.
- **Still open:** the first change by node makes a list of the parents of all nodes, 5 ms for the 945,000 of `typescript.js`.

### Ways through code skip what has no branch ([#284](https://github.com/gkio/amy-lang/issues/284))

`apps/jsmodel/flow.amy` finds the ways through a function as ESLint does. All 21,689 functions of `typescript.js`, best of 10, three times in turns, M1 Max: 32.4 ms at first, 16.3 now.

- **Most expressions have no branch,** so nothing in them has to be looked at. One pass counts for each node how many before it can branch. If a node and the one in front of its first part have the same count, the whole
  node is skipped: 25.0 to 16.3 ms, for 4 bytes for each node. In a `try` this does not hold, since whatever can fail is a branch there.
- **Without lists that end at once:** 420,000 allocations became 7,500, and leaves get no entry on the stack of open nodes: 32.4 to 25.7 ms.
- **Nodes that begin together are linked once,** from the outside to the inside. So a list in which parts come before their node can be walked from the outside without calling itself.

Oxc needs 8.4 ms for its simpler graph, in a pass that it makes anyway. Not taken: the same here, since then all who ask for names would pay for it.

### Source maps are read once and joined side by side

`apps/jsprint` keeps a map as one array of marks with 20 bytes each and one of where the lines begin, instead of an array for each line. Numbers are of the map of `typescript.js` with 696,000 marks, best of 12, three times, M1 Max.

- **Joining looks beside the last answer first.** What comes next in one text nearly always comes next in the text before too, so hardly any place needs a search. With the first step moved instead of copied: 12 to 14 instead of 55 to 57 ms.
- **The way back counts lines instead of comparing.** Marks are put into their lines by counting, and in a line they are nearly in order. 9.0 instead of 23.5 ms. Lines far apart are still sorted by comparing, or a small map could ask for much memory.
- **All numbers of a mark are checked in one test,** since each one that is wrong has a bit above the 31st: reading takes 20.4 instead of 20.9 ms. 8.7 of these are the JSON.

`oxc_sourcemap` reads it in 17.4 to 17.7 ms. Rejected: a shortcut for numbers with one digit, which made reading 9 % slower.

### Files are found from one pile of folders

`apps/files` lists what Git would not ignore. Nearly all of the time is the system opening and reading folders, so the design is about asking less, and about not waiting.

- **One pile, the last folder first.** Each thread takes a share of what is there, reads those folders and puts what is below back. It copies the rules of the folders above once and then needs no lock for them.
- **Each folder is sorted where it is read,** with a folder counting as its name and a `/`. Put together, that is the order of whole paths, so nobody sorts 98,000 of them.
- **6 threads, not 10.** On macOS more of them only wait for each other in the system: the same time, and 333 to 340 instead of 449 to 468 ms of processor time for VS Code.
- **One call for a folder instead of two.** macOS says behind the entries whether these were all, as `readdir` knows as well.
- **The matcher goes back only to the last `*` and the last `**`.** AmyRepo's own one tried all of them again. With the shared one its list of Linux (415 ignore files) takes 116 to 121 ms instead of 565, and 726 to 748 instead of
  1,224 to 1,234 ms of processor time. VS Code is the same, 71 ms. AmyCalls on VS Code: 1.91 to 1.95 instead of 2.03 to 2.05 s, with 7 % more processor time, since it used one thread before.

Against `rg --files`, which does not sort: 65 to 72 ms and 68 to 70 for VS Code, 109 to 113 and 104 to 111 for Linux. Medians of 9 in turns, three times, M1 Max. Rejected: reading level by level with `parallelMap`. That is less
code and without locks, but it uses all threads, and was 0 to 7 ms slower.

### What was found out once is read without a lock

`apps/resolve` finds the file that an import means. Nearly all of it is asking the disk, and most questions come again: 24,428 imports of Nx lead to the same folders and `package.json` files.

- **One question for each path.** `lstat` for a file whose folder is known says at once whether it is there and whether it is a link. Its real path comes from that of the folder, so nobody calls `realpath`.
- **`Cache` instead of a map in a mutex.** Reading takes no lock and writes nothing, and only adding holds a lock, one of 32, for a moment. `get` takes 7 ns, and 16 with 8 threads. With a mutex around the maps, threads waited for each
  other most of the time: the types of Nx took 129 ms with 8 threads, and 39 with `Cache`, both on a busy computer.
- **References of a `tsconfig.json` are looked up by folder.** Nx has 248, and each file was compared with the list of each.

Against oxc-resolver the first run takes 0.65 to 0.85 of the time, and a quarter to a half of it for Nx. Repeating takes 0.1 to 0.5. The table is in `apps/resolve/README.md`. AmyCalls follows imports with it: the same time as before within what repeats,
and 11 to 15 MB more memory, for 25 more uses in Vite and 289 in Nx.

Rejected: reading a whole folder after some questions about it. Counted, that would save a sixth of the questions for Playwright and nothing for Vite and Nx. Also keeping the answers for paths: 34 MB more for VS Code, and only repeats got faster.

### Watching files leaves some free for the rest of the program

- **Why:** on macOS, each watched file is an open one, and a program could have at most 10,240. A larger project used up all of them. Then nothing else could be opened: no file, and no connection. `amybuild dev` did not answer any more, and
  looked at all modules every 5 ms, since it knew that some are not watched.
- **Decision:** `watchPath` doubles the limit when it needs more, up to a quarter of `kern.maxfilesperproc`, which is 61,440 files here. It stays away from the last 1,024 numbers, or from the last eighth if there are few. What does not fit
  is refused with -1, as `add` always could. AmyBuild then looks at all modules in turn, about once a second, instead of at all of them 200 times.
- **The trap:** programs that are started from this one inherit the limit, and old ones close every number below it when they start. That takes 2 ms at 10,240, 14 at 61,440 and 100 at 245,760. So only who watches that many files gets a higher
  limit, and servers stay at 10,240. macOS 27 gives only 25 files if the limit is between 26 and 50, so a test with so few shows nothing.
- **Not taken:** FSEvents, which needs no open files. It is a framework with a thread of its own, reports a change after 5 to 23 ms instead of 0.5, and says less about what happened. It stays the way for projects with more than 60,000 files.
- **Cost:** two more small calls of the system for each file that is watched. Linux needs one open file for all, and stays as it is.
- **Numbers** (M1 Max at load 200 and more, `ulimit -Sn 256`): with 12,000 modules, `amybuild dev` answered nothing after 9 s and took 1.2 s of processor time in 5 s of rest. Now it answers in 1 to 8 ms and rests. If only 4,000 files are allowed,
  it takes 0.3 s in 5 s, and hears of a change in a module that is not watched after 0.3 to 0.6 s.

### Wide struct literals

- **Why:** The checker searched the declaration and the values already given for each field.
- **Decision:** Index names once per literal at 64 or more declared fields and track supplied fields by index. Keep the allocation-free scan for smaller structs.
- **Measured:** Six 4,096-field literals, with release compiler builds and LLVM excluded. Apple Silicon: checking 94.0 to 10.6 ms, fresh process 115.9 to 30.9 ms (medians of 12 alternating samples). Linux x86-64: fresh-process CPU 200.8 to 64.8 ms, with 13.44 MiB peak RSS on both.

## Open

Found and not fixed. "Checked" says whether it is still there on `main` at b9c0462: **run** means that a small program showed it again, **code** that the cause is still in the source.
Sizes are from the hunt, on an M1 Max unless it says otherwise. Roughly, the best ratio of gain to risk comes first. The numbers are names: new ones go to the end, and those that are missing are done.

| # | What | Size | Risk of a fix | Checked |
| ---: | --- | --- | --- | --- |
| 13 | [`amy run` of a small program after an edit](#13-amy-run-after-an-edit) | about 10 times slower than `amy test` starts | high | known, #151 |
| 14 | [One key in a long text](#14-one-key-in-a-long-text-shapes-all-of-it) | 13 to 36 times | high | code |
| 15 | [Memory: unions, empty files, stacks](#15-memory) | 22 to 55 times | low to medium | run |
| 16 | [`amy tla` with one thread](#16-amy-tla-with-one-thread) | 4.5 times | medium | code |



### 13. `amy run` after an edit

- **Size:** programs of 16,000 lines of IR or more [compile only what changed](#after-an-edit-only-the-units-that-changed-are-compiled-40). Smaller ones still go through `clang -O3` as a whole, up to 0.4 s ([#151](https://github.com/gkio/amy-lang/issues/151)). `amy test` compiles the same programs with Amy's own code generator in 0.04 to 0.1 s. This is [#6](https://github.com/gkio/amy-lang/issues/6) and
  [#40](https://github.com/gkio/amy-lang/issues/40).
- **Idea:** start with Amy's own code at once and build with `-O3` in the background for the next run. That code can be up to 55 times slower, so a long calculation would suffer the first time.
- **Tried, not enough:** `clang -O1` (3.8 instead of 7.6 s), and ten parts with `llvm-split` (1.1 s, but then `jsonfmt` needed 2.8 times the cycles).

### 14. One key in a long text shapes all of it

- **Size:** 20 ms for one key in 340 KB, 1.25 if each line is a text of its own.
- **Cause:** a text is one entry in the cache of `std/ui/text.amy`, so any change sends all of it through the system's text layout.
- **Fix:** shape and keep each paragraph, then join them. High risk: the cursor, selection, input methods and text from right to left all use offsets into the whole.

### 15. Memory

- **A union is as large as its largest member**, in each item. A million `Ping` of 8 bytes in a `(Ping | User)[]` take 191 MB, and at most 10 as `Ping[]`. Rust does the same. Boxes for members that are much larger than the others would fix it, for one allocation each.
- **A light task that keeps a stack while it waits keeps all that it ever used:** 126 KB instead of 17 after a recursion of 800 calls. Most have none, see [above](#a-light-task-that-waits-has-no-stack), but nothing says which ones do.

### 16. `amy tla` with one thread

- **`amy tla` gives TLC one worker**, so that two runs find the same. 1.9 million states take 24 s, and 5.4 with ten. A first pass with all of them, and one worker only after a violation, would keep the promise.

### Smaller ones

- **The main thread and a light task** need 12,000 cycles for a question and its answer, two light tasks 360, Go 930. It is the price of waking a system thread, C needs as long. Put the asking side into a `group.task`.
- **Inserting into the middle of an array** by hand is 4 to 5 times slower than `memmove`. There is no `insert` in the library.
- **JSON objects whose fields come in another order** than in the struct, with fewer than 40 fields: 1.06 to 1.15 times the cycles with 10, 1.2 to 1.5 with 28. [Wider ones](#json-remembers-the-order-of-many-fields) are faster now.
- **`log.info` with 200 KB** in one message takes 3.2 times as long as C, because it looks at each byte.
- **A number that changes inside of a `css()` text** of 300 rules costs 90 times an inline `css`. More than 2,000 nodes with an inline style of their own: 2.6 times the instructions.

## Tried and dropped

Do not start again without new facts.

| Idea | Why not |
| --- | --- |
| Proofs that remove bounds checks | leaving out all of them gains at most 5 %. The exception, loops over pixels, [needed no proof](#llvm-knows-that-a-length-is-never-negative) |
| Telling LLVM in every function that a length is not negative | blending two pictures 179 → 335 M cycles, copying what is not clear 160 → 235, `sieve` 566 → 598 with 19 % fewer instructions. In blending, LLVM turns the check of `top[i * 4 + 3]` into `i != length / 4` and no longer sees that it covers `top[i * 4 + k]`. Rust with plain indexes takes 394 as well. `llvm.assume`, a parameter with the highest bit cleared, and `-disable-lftr` lose as well, or most of the gain. An upper limit adds nothing |
| Proofs that remove bounds checks | leaving out all of them gains at most 5 % |
| Opening files by a short path, `openat` or `chdir`, or with ten threads instead of four | 5,000 files take 46 to 51 ms either way |
| Asking for dates by a short path: `fstatat`, `chdir` or `getattrlistat` | 120,000 places take 95 ms with four threads by whole paths, and 129, 100 and 128 ms so. With `fstatat`, all threads [wait for one lock](#amygit-status--uno-asks-from-the-current-folder-not-from-an-open-one) |
| Asking FSEvents which files changed since the last run | it [loses changes](#amyrepo-runs-tasks-and-mostly-does-not-118), also with a file that is written last |
| Reuse the memory for `xs = xs.map(f)` | the same time, only the peak falls |
| Swiss tables for `Map`, guessing the target of indirect calls, passing small structs as fields, columns instead of rows | no gain that repeats. The numbers are in the last comments of [#68](https://github.com/gkio/amy-lang/issues/68) to [#75](https://github.com/gkio/amy-lang/issues/75) |
| `clang -O1`, or `llvm-split`, for a faster `amy run` | see [13](#13-amy-run-after-an-edit). Our own [units](#a-large-program-is-compiled-in-units-6) work, since they copy small functions |
| Leaving out the report of failures where only LLVM sees that none can happen | 60 % of the code of a program with one line, and LLVM drops it at once: cut out by hand, `clang` takes 65 instead of 71 ms of processor time, and the same for `text` and Kanban |
| Calling the linker of the system without `clang` | of 40 ms, `ld` alone takes 27. `clang` has to start anyway for the code, so at most 13 of the 136 ms of the smallest `amy build` are left, for knowing all of its arguments ourselves |
| Each `bool` in a struct as a byte | `if (man.active) sum += man.pay` took ten times as long, since LLVM then read the other fields only behind a check |
| An exact wake-up for the lock of the output | each `print` in a program with threads was 30 % slower. Nobody sleeps longer than 0.1 s instead |
| `pthread_mutex_t` for the output | a full stack needs that lock in the handler of a signal, where it must not be used |
| Sleep a little longer each time, without being woken | misses the moments in which the output is free |
| Hear about disks from the kernel (`com.apple.system.kernel.mount`) | it comes 8 ms before macOS has the disk in its list, so the answer was the old one. AppKit's notice comes in time |
| Let idle connections go of buffers over 16 KiB | 9 % more instructions for uploads of 20 KB. 64 KiB costs nothing there |
| Aligning all functions and loops to 64 bytes | hides chance, but `sieve` and `sort` are 5 % slower on Intel |
| [CodSpeed](https://codspeed.io/docs/instruments/index)'s Valgrind, which weighs each instruction by what it costs on a Zen 4, instead of the misses that every Valgrind counts | For 12 programs that became 5 % faster or slower, the estimate was off by 33 % with instructions alone, 19 % with misses and 17 % with weights too, for 3 to 5 times the work of counting instructions, where misses take twice, and one more thing to install. Reading `twitter` became 10 % faster: misses said 13 %, weights said nothing. Wrong guesses at branches improved nothing either |
| Compare texts of 17 to 32 bytes without `memcmp` | up to 2.3 times faster there, but 12 or 40 bytes get 1.2 to 1.4 times slower, since `sameText` is no longer built into loops |
| Look up JSON fields in another order by a hash | at most 1.6 times fewer instructions for wide objects, 5 to 16 % more for usual ones |
| Read more than 19 digits in `parseFloat` faster | twice as fast there, but 17 digits, which is what programs write, 14 % slower |
| Let threads without work stop after a time instead of a number of rounds | nothing left to gain with the stands of [#176](https://github.com/gkio/amy-lang/pull/176) |
| Keep the value next to the index in `if (xs[j] < xs[least]) least = j` | selection sort 516 → 192 ms by hand, but the compiler would have to know this one pattern; C from Apple's clang is as slow (553 ms), so people write it by hand |
| More threads than processors, larger reads, the largest files first, `mmap` | rarely a gain, see `CLAUDE.md` |
| Delete folders with more than 4 threads on APFS | the kernel lets one at a time change a disk's folders for most of the work. 10,000 files took 559 ms with 4 threads and 911 with 8, for 2.3 times the processor time |
| Delete files in the order of their inodes, or read each folder into a larger buffer | no gain on APFS: 20,000 files took 1408 ms as they come, 1483 with the buffer, and 2035 with both |
| `F_BARRIERFSYNC` for a record that has to survive a crash of the program | 0.94 ms instead of 0.11 with `fsync`. It is only for a loss of power |
| Hand every deletion to a second process | `fork` takes about as long as deleting 20 small files, so `amyrm` deletes the first 24 things itself |
| Let the mixer clear only as much of its room as a block needs | 1 voice with 128 frames 102 → 92 M cycles, but 1.4 % more with 512, which is what macOS and Linux are asked for |
| An inbox for light tasks that other threads start, instead of the lock of the thread that takes them: a chain by atomic exchange, or a list that is swapped as a whole | starting 300,000 tasks took 22 → 27 and 36 ms with one thread, 30 → 41 and 39 with 4, 31 → 39 and 37 with 8 (median of 31), though the best runs of the chain were faster. The profile shows a line at the lock, but that only holds back who starts tasks. Without it, more tasks are there at the same time, and the memory takes the time |
| New threads that start the others, so that the first one goes on with its work | the first `parallelMap` 119.5 µs if the first thread starts all, 137.5 if one new thread does, and 156 if each helps. A new thread only runs 15 to 30 µs after it was made, and those that wait for it lose more than the first one gains |
| Finding the random numbers of the hashes with the first map instead of with the first thread | 9 µs less, but then a map waits for a thread that prints while nobody reads. `maps_do_not_wait_for_the_output` found it |

[speed.md](research/speed.md#what-did-not-help) has more, about JSON, floats and sound.

## Measured and fine

A read at apparent EOF probes one byte before reserving a full buffer and returns an inline empty string when no bytes are read. Retaining 12,000 empty reads used 47.8 to 0.88 MiB peak RSS on Linux x86-64 and 5.11 to 1.86 MiB on Apple Silicon. Nonempty data is still read even if the reported size is zero.

No need to look again, unless something there has changed.

| Area | Result |
| --- | --- |
| Loops over arrays | 46 kernels within 1.1 times of C with the same checks, except `xs[ys[i]]` with 1.36. That was with arrays whose lengths LLVM knew. For others see [pixels](#llvm-knows-that-a-length-is-never-negative) |
| Closures, generators, methods, interfaces, `reduce`, `some`, `find` | as a `for` loop in C |
| Maps | 1 million `i64`: hits 224 M cycles, Rust 316, Go 1,167, Bun 721. 10 million entries as fast as Rust, with 286 MiB instead of 546 |
| `sort` in random order | 0.95 to 1.25 times Rust for structs and texts, 1.02 to 1.08 for more than 64 `i64` |
| Searching texts, `split`, `trim`, `join` | as fast as Rust or faster. Only a search in `aaaa…` is 4 to 10 times slower, and linear |
| Numbers as text and back | 7 to 70 ns, also for the smallest and largest |
| Small JSON messages | read in 41 ns, written in 32. Bun 66 and 54 |
| Reading files and folders | at the floor of C, up to 1 GB and 80,000 files |
| Bodies of 1 KB to 10 MB over HTTP | `next` within 10 % of C. No delays of 40 ms, and no loss for clients that break off |
| Doing nothing | 12 to 24 µs of processor time in 4 s for sleeping tasks and idle servers |
| A mutex with 1 to 40 threads | within 2.5 times of the best of Rust and Go |
| `toFixed(2)` and `toString(16)` | 13 and 7 ns, where `toString()` of the same `f64` takes 25, and no memory up to 23 bytes |
| The allocator | no jumps, no page faults between rounds, memory comes back |
| Trees of small boxes, `benchmarks/expressions` | 169 M cycles, Rust tuned by hand 142. That one has all parts in one array and frees them at once. The same program in Amy takes 146 where Rust takes 145, so what is left is going through the tree to free it |
| Tables of constants, and structs that leave fields out | the same time as Rust within 2 %, for tables with the same instructions in the loop |
| Mixing sound | 8 voices with 512 frames 750 ns, Rust 1,000, since the two sides are [added up apart](research/speed.md) |
| Windows without CSS | 75 ns for each node. A `list` of 100,000 rows costs as much as one of 100 |
| Many CSS rules | 3,000 cost as much for an event as one |
| The language server | 21 to 55 ms after a key in files of 3,000 to 12,000 lines without imports. With imports it could be 0.15 to 1.1 s until [this](#the-language-server-keeps-the-imports-of-a-file) |
| Start of a program | 6.6 to 7.5 M cycles, an empty C program 6.1 |
| Ten realistic programs at up to 1.28 million rows | level with Go and Bun or ahead, and with less memory. Only an interpreter that makes a map for each call is 1.3 times behind Go |

## Never checked

- Most of the findings on Linux and x86-64. What was checked there says so.
- Networks with loss, more than 16,000 connections, handlers with tasks of their own while many connections are idle.
- Time on the graphics processor, real windows, many images, text from right to left.
- False sharing between `Atomic`s, groups in groups in groups, a mutex with 10,000 system threads.
- A disk that has nothing in memory yet, and network drives.
- All fixes together on a quiet computer with `benchmarks/compare.py`.

## When you add to this

Every improvement belongs here, in the same commit as the change.

- Describe the software first: which work was repeated, copied or kept, and which data structure or algorithm replaced it. Numbers of one computer come after that, with how they were measured.
- Fixed something from [Open](#open)? Move it to [Decisions](#decisions), with why, what you decided, what you did not take, the cost and the numbers.
- Tried something without a gain? One line in [Tried and dropped](#tried-and-dropped) saves the next person the time.
- Name functions, not line numbers, since lines move.
- A lesson for people who write Amy programs belongs into the table of the [skill](../.agents/skills/amy-lang/references/tools.md#what-costs-time-and-memory).
