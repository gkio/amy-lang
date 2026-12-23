# How fast is the language server?

```sh
benchmarks/lsp/run.sh             # everything, about 20 quiet minutes
benchmarks/lsp/run.sh document    # only the texts, about 1
```

Every measured value is in [`results/`](results). These are about waiting in an editor; how fast programs run is in
[BENCHMARKS.md](../../BENCHMARKS.md).

**In short.** `amy lsp` is ready first and uses the least memory by far. Once warm, gopls and rust-analyzer answer sooner, because
they keep what they know about a project, and `amy lsp` reads all of it again for each answer. In a small file that is 2.5 ms against 0.1 ms,
which nobody notices. With 100 files it is 10 ms, and it grows with the program: a file of 45,000 lines takes 83 ms.
The goals for the small project were 50 ms for an answer and 150 ms for an error, for 95 of 100. It takes 8 and 5 ms.

## In the editor

One program, [`editor/`](editor), talks to every server the way an editor does and waits for the right answer: the
signature in a hover, the exact place of the name for a definition, `twice` exactly once in a completion, the message
about the types for a mistake. A wrong, missing or late answer counts as failed and never as a time.

The projects come from one description with a fixed seed: the same functions, with the same names, that call each other in
the same way, written as someone would write them in each language.

| | Amy | Rust | Go | TypeScript |
| --- | ---: | ---: | ---: | ---: |
| Small: files, lines, bytes | 1, 3, 84 | 1, 6, 105 | 1, 10, 130 | 1, 3, 96 |
| Large: files, lines, KB | 100, 5,071, 105 | 100, 6,742, 113 | 100, 6,845, 93 | 100, 5,071, 109 |

| Small, median / p95 in ms | Amy | rust-analyzer | gopls | TypeScript on Bun |
| --- | ---: | ---: | ---: | ---: |
| Start to first right hover | 10.1 / 11.4 | 600 / 616 | 163 / 191 | 322 / 376 |
| …with an empty cache | – | – | 325 / 424 | – |
| Hover | 2.46 / 3.84 | 0.08 / 0.14 | 0.11 / 0.18 | 0.27 / 1.25 |
| Definition | 2.41 / 3.46 | 0.08 / 0.13 | 0.10 / 0.14 | 0.15 / 1.27 |
| Type and complete | 5.45 / 7.73 | 3.55 / 4.71 | 0.83 / 1.16 | 6.04 / 19.9 |
| Edit to error | 2.66 / 4.86 | 1.61 / 2.35 | 0.36 / 0.66 | 357 / 365 |
| Fix to no error | 2.53 / 4.59 | 1.56 / 2.20 | 0.35 / 0.54 | 357 / 364 |
| Typing burst to error | 2.89 / 5.74 | 2.22 / 4.56 | 0.74 / 1.03 | 356 / 359 |

| Large, median / p95 in ms | Amy | rust-analyzer | gopls | TypeScript on Bun |
| --- | ---: | ---: | ---: | ---: |
| Start to first right hover | 22.1 / 27.3 | 617 / 671 | 223 / 266 | 411 / 498 |
| …with an empty cache | – | – | 373 / 402 | – |
| Hover | 9.72 / 10.6 | 0.09 / 0.14 | 0.12 / 0.21 | 0.27 / 1.53 |
| Definition | 9.72 / 10.7 | 0.07 / 0.12 | 0.11 / 0.14 | 0.17 / 0.32 |
| Type and complete | 16.1 / 18.1 | 4.04 / 4.89 | 1.14 / 1.40 | 6.20 / 8.78 |
| Edit to error | 10.3 / 12.5 | 1.89 / 2.26 | 0.50 / 0.62 | 358 / 364 |
| Fix to no error | 10.2 / 12.7 | 1.88 / 2.23 | 0.48 / 0.62 | 357 / 365 |
| Typing burst to error | 10.5 / 12.2 | 2.52 / 5.75 | 1.12 / 3.71 | 358 / 367 |

- **Small** is one file; Go needs a `go.mod` and Rust a `Cargo.toml` as well. **Large** is 100 files.
- *Edit to error* is the time from the edit until the editor has the right message. *Type and complete* sends three letters and
  asks at once. *Typing burst* types a statement with a mistake, 15 ms from key to key, and counts from the last key.
- Medians and 95th percentiles are over all sessions. `results/editor.md` has the largest value and how much sessions differ.
- 20 starts, and 5 sessions with 100 of everything else after 10 rounds to warm up. Fewer are: starts with an empty cache (5), typing
  bursts (10 per session), and edits with TypeScript (25 per session, see below). No answer was wrong, late or missing.

| Resident MB | files | idle | busy | file closed |
| --- | ---: | ---: | ---: | ---: |
| Amy | 1 | 6.7 | 10.7 | 6.8 |
| Amy | 100 | 6.8 | 15.2 | 7.0 |
| rust-analyzer | 1 | 604 | 605 | 605 |
| rust-analyzer | 100 | 604 | 605 | 605 |
| gopls | 1 | 198 | 290 | 290 |
| gopls | 100 | 106 | 195 | 195 |
| TypeScript on Bun | 1 | 535 | 537 | 537 |
| TypeScript on Bun | 100 | 561 | 564 | 564 |

- Memory is what `ps` says is resident, for the server and all processes it started, every 25 ms during 5 seconds of edits without a pause.
  Pages that processes share count for each of them, so the sums are too high rather than too low. Amy's workers are often gone
  before a sample is taken. The largest needed 4.4 MB in the small project and 8.2 MB in the large one, according to the system.
- gopls needed less with 100 files than with one. That is one run each; when it last collected garbage probably matters more than the project.
- Amy runs the compiler on a stack of 256 MB. That is address space; only what is touched is resident.

### What is not equal

- **The errors are not the same work.** `amy lsp` reports all that `amy run` would. rust-analyzer finds type errors by itself and leaves the rest
  to `cargo check` when a file is saved, which is off here. gopls and TypeScript report all type errors.
- **rust-analyzer is asked for errors.** It sends none by itself after an edit to an editor that can ask, so the driver asks right after
  the edit and again every 10 ms.
- **typescript-language-server waits on purpose** before it looks for mistakes, so that it does not do so for every key.
  Its time from edit to error is mostly that. It also gets fewer edits, as many as fit in 25 seconds per session.
- **The server for TypeScript runs on Bun**, with all its processes: `bun --bun`. The driver records their names. Without `--bun` it starts Node.
- **The standard library.** rust-analyzer and gopls load theirs, which is much larger than Amy's. Their start and their memory include that.
- **gopls keeps results on the disk.** It has its own empty folder here; *empty cache* are the starts without it.

## Many edits

| Edits | server MB | with waiting workers MB | live objects | live KB |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 2.89 | 6.64 | 230 | 37.1 |
| 500 | 3.11 | 6.86 | 230 | 37.1 |
| 1,000 | 3.12 | 6.88 | 230 | 37.1 |
| 5,000 | 3.12 | 6.88 | 230 | 37.1 |
| 10,000 | 3.12 | 6.88 | 230 | 37.1 |

Each batch is 500 edits with names that no text had before, invalid text, undone changes, and ten files that are opened and closed.
Memory is what is left when the server has nothing to do. `heap` counts what the allocator gave out and did not get back.

From 1,000 edits on, all numbers stayed the same to the last digit, up to 10,000.

## Only the texts

Amy's code for texts and positions, [`src/lsp/text.rs`](../../src/lsp/text.rs), against small programs that do the same in Rust, Go and TypeScript on Bun.
Each replays the same edits: insert and delete, then turn a position in UTF-16 into an offset and back. `document/trace.py`
works out the right answers without any of them, and every program checks all of them before it measures. **This says nothing about
compilers**, and nothing about how fast programs written in Amy are: `amy lsp` is written in Rust.

| Median ms | Amy's code | Rust | Go | TypeScript on Bun |
| --- | ---: | ---: | ---: | ---: |
| ASCII, small | 3.1 | 2.3 | 3.7 | 3.6 |
| ASCII, large | 11.3 | 8.7 | 12.3 | 12.9 |
| Unicode, small | 4.3 | 3.3 | 5.3 | 4.8 |
| Unicode, large | 13.5 | 10.8 | 14.7 | 14.3 |
| Start and exit | 4.0 | 4.1 | 5.0 | 15.5 |

- 200 values each: 10 processes with 20 rounds after 10 to warm up. *Small* is 800 edits and 3,200 positions in a short text, *large* 120 and 480 in a long one.
- Amy's code takes 25 to 35 % longer than the small Rust program. That one changes its text in place; Amy's makes a new one for
  each edit, because a worker may still be reading the old one.
- Two more runs had other programs in the way. Their medians were within 7 % of these.

## Where the time goes

One check, from sending the job to its answer, in ms (medians of 80, with timers
that are not in the code):

| | small | large |
| --- | ---: | ---: |
| Read and parse all files, with the standard library | 0.7 | 5.7 |
| Check | 1.0 | 3.3 |
| Everything else: JSON, the way there and back, the end of the process | 0.8 | 1.0 |

One file with as many lines is read in 1.9 ms, so in the large project about 4 ms go to asking the system for 100 files. It used to be worse: every import
asked again for the real path of its file. Asking once per file made this check go from 24.5 to 14.1 ms, and not asking again for the list of files from 11.3 to 9.2 ms. The next step would be to
keep the parsed files. That needs a process that lives longer and can free them, for a gain of a few milliseconds, so it is not done.

## The tests

The same 13 tests with 114 programs, once by calling the code and once through `amy lsp`, with the same expectations:

| Seconds, median | |
| --- | ---: |
| In process | 0.24 |
| Through standard input and output, one server per program | 0.62 |
| All tests of answers again, `cargo test lsp::tests` | 0.23 |
| The same after changing one of them | 1.2 |
| All conversations again, `cargo test --test lsp` | 0.91 |
| First build of the tests, from nothing | 5.4 |

So new cases belong into [`src/lsp/tests.rs`](../../src/lsp/tests.rs), where most are one line, and conversations are for what only they can show.
`AMY_SERVER=$PWD/target/debug/amy cargo test lsp::tests` sends the first kind through a server.

## Where this was measured

Apple M1 Max with 10 cores and 64 GB, macOS 27.0, on power, on 23 December 2026. rustc and rust-analyzer 1.100.0, Go 1.26.4, gopls 0.25.0,
Bun 1.5.0, TypeScript 6.0.3, typescript-language-server 6.1.0, Amy with uncommitted changes on `10fcc9d`. One server ran at a time and in changing order. A browser and other
programs were open. `results/editor.json` has the exact state, the load before and after, and all values.
