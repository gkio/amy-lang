# Benchmarks

`benchmarks/run.sh` measures nine programs, `benchmarks/start/run.py` how long a program takes to start,
`benchmarks/http/run.py`, `scale.py` and `mixed.py` web servers, `benchmarks/tasks/run.py`
[work on several threads](#work-on-several-threads), `benchmarks/json/run.py` reading and writing JSON,
`benchmarks/jsonfmt/run.py` [formatting it](#formatting-json), `benchmarks/jsparse/run.py` [parsing JavaScript and TypeScript](#parsing-javascript-and-typescript),
`benchmarks/log/run.py` messages
and failures, `benchmarks/tree/run.py` printing what is in a folder, `benchmarks/calls/run.py` a [larger program](apps/calls/README.md), `benchmarks/rm/run.py` [deleting folders](apps/rm/README.md#how-fast-it-is), `benchmarks/game/run.py`
[what a game needs](#what-a-game-needs), `benchmarks/test/run.py` [running tests](#running-tests), and `benchmarks/light/run.py`
[light tasks](#light-tasks). The first two use the languages
whose compilers they find. Raw results are in [`benchmarks/results`](benchmarks/results);
`benchmarks/report.html` shows them all in one page that can be opened without a server.

Other languages change rarely, so they are measured once in a while on one Mac, all at the same time, and not for each change of Amy.

After a change of the compiler or the library, `benchmarks/compare.py` measures the nine programs with Amy as it was and as
it is now. [`benchmarks/COMPARE.md`](benchmarks/COMPARE.md) then says how much faster or slower each became. It compares with the last commit, or with the one that you name: `benchmarks/compare.py f599fa6`. On
main, GitHub does that after each merge that passed CI, on one of its Linux computers.

It first compares the machine code of all programs in `benchmarks`, `apps` and `examples`, without running them, and lists what
changed. A benchmark whose code is the same is as fast as before, and is not measured. Of the others,
[`amy profile compare`](docs/profiler.md#why-is-it-slower) says whether they are faster, and why. A change of one function moves the
code after it, and that alone made finding primes 11 to 15 % slower on some processors
([#42](https://github.com/gkio/amy-lang/issues/42)). So each run has the code at other places in memory.

`benchmarks/instructions.py` does the same with the number of instructions, also for reading and writing JSON. That number hardly
depends on the computer, so it shows changes that times hide, on Linux from 0.1 % on and with the function that they are in.
There it also estimates the cycles, since data that is in no cache costs a hundred times as much as an instruction. GitHub adds
both to the page. The change that made reading JSON slower in [#16](https://github.com/gkio/amy-lang/issues/16) only shows on a
Mac: +14 % for `citm_catalog` there and nothing on
Linux, so run it on both.

`benchmarks/snapshot.py` answers "what did my change cost" the same way on every computer: it builds the version before and the one that is
here in a new Linux container, compiles all `examples` and `apps` with both, and compares cycles, instructions, memory and size of 31 programs and the instructions of 101 single operations.
It needs only Docker and Python. Each version is measured once and then kept. `--page` makes a page of all of them, in `target/page`,
which is [a program in Amy](benchmarks/page/view.amy) itself: `python3 -m http.server -d target/page` shows it. GitHub publishes it after
each merge that changed the compiler or the library: [gkio.github.io/amy-lang](https://gkio.github.io/amy-lang/), with
[the other languages](https://gkio.github.io/amy-lang/languages.html) next to it.

On a Mac there is a quick answer first, from [a program in Amy](benchmarks/quick/quick.amy):

```sh
amy run benchmarks/quick/quick.amy                   # the last commit, and what is here now
amy run benchmarks/quick/quick.amy abc1234 def5678   # two commits, or two compilers
```

It asks the processor how many instructions 29 programs and [101 single operations](benchmarks/basics/basics.amy) need, which also works on a busy
computer: five runs with a load of 130 to 190 on ten processors gave the same answer. Nearly all of the time used to go into `clang` (30 of 32 s),
so it first compares what both compilers give to `clang`, without names and what nobody uses. After a change of one line in sorting, 27 of the 29
programs were the same and needed nothing more. That took 21 s of processor time in all, 11 of them to build Amy. On a Mac with little else
to do, two versions with 7 commits between them took 20 s, and 1 s when asked again.

[`benchmarks/CHECKLIST.md`](benchmarks/CHECKLIST.md) lists what is measured, what is missing, and what our own issues taught.

## Rules

- The same algorithm in every language, written the way it normally would be there. Where an expert would write it
  differently in Rust and that helps, there is a second version, "tuned by hand".
- Nothing is timed until all programs have printed the same result.
- Release builds: Amy and C++ with `-O3`, Rust with `opt-level=3` and `panic=abort`, Swift with `-O`, Zig
  both as `ReleaseFast` and as `ReleaseSafe`, Nim with `-d:release`, Odin with `-o:speed`, Crystal with `--release`, Blood with `--lto thin`,
  C# as `Release` for the machine of .NET, the others with their defaults.
- The start of the JavaScript engines and of the machines of Java and .NET is included, since a user waits for it too.
- Every benchmark that was written is listed, including those Amy loses.

**Not every language does the same checks.** Amy, Rust, Go, Odin, Java, C# and JavaScript check array bounds and let
integers wrap around (JavaScript where the program asks for it). Swift, Blood, Nim, Crystal and checked Zig stop at integer
overflow as well. C++ and unchecked Zig check nothing.

**One person's translations.** The authors of Amy wrote all programs, and know Amy best. If one of them can
be written better in your language, please open an issue.

## Nine programs

```
2026-12-26
Darwin 27.3.0 arm64
Apple M1 Max
amy 584f4181, Apple clang version 21.0.0 (clang-2100.5.3.3)
rustc 1.100.1 (20ddd0171 2026-11-25) (Homebrew)
zig 0.17.1
go version go1.26.4 darwin/arm64
Nim Compiler Version 2.4.4 [MacOSX: arm64]
odin version dev-2026-12-nightly:0cb00f8
Crystal 1.22.3 [3462c0774] (2026-11-13)
blood 0.0.23 (#d1b78d0b, store vintage #ce5d0f30)
Apple Swift version 6.4.4 (swiftlang-6.4.4.3.6 clang-2100.5.3.3)
Mojo 1.3.0 (421b1046)
openjdk 21.0.13.1 2026-11-17 LTS
dotnet 11.0.101
bun 1.5.0
node v26.15.1
load averages: 10.36 6.79 7.55
```

### Processor cycles, in millions

| | fib | collatz | sieve | sort | matrix | strings | lines | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **371** | 424 | **565** | **1171** | 143 | **117** | **94** | **210** | **64** |
| Rust | 373 | 424 | 686 | 1180 | 1685 | 662 | 2900 | 741 | 513 |
| Rust, tuned by hand | – | – | – | – | **142** | 369 | 219 | – | 133 |
| C++ | **371** | 424 | 823 | 1200 | **142** | 402 | 1071 | 683 | 542 |
| Zig, unchecked | 383 | 424 | 734 | 1192 | 1375 | 544 | 120 | 2029 | 518 |
| Zig, checked | 483 | 584 | 844 | 1271 | 1901 | 684 | 183 | 1311 | 553 |
| Nim | 736 | 652 | 993 | 1432 | 3484 | 678 | 3705 | 1367 | 682 |
| Odin | 383 | **423** | 842 | 1195 | 1895 | 1152 | 2729 | 1376 | 574 |
| Blood | 482 | 590 | 828 | 1225 | 2066 | 349 | 242 | 226 | 524 |
| Crystal | 487 | 795 | 1195 | 1509 | 3870 | 962 | 3599 | 1484 | 543 |
| Go | 422 | 607 | 742 | 1330 | 2218 | 1113 | 3106 | 776 | 686 |
| Swift | 483 | 586 | 926 | 1305 | 3317 | 855 | 1785 | – | 666 |
| Mojo | 401 | 1131 | 752 | 1279 | 1925 | 352 | 2962 | 494 | 382 |
| Java | 419 | 750 | 925 | 1595 | 806 | 1670 | 5605 | 1807 | 860 |
| C# | 613 | 709 | 1161 | 1632 | 2404 | 1108 | 3567 | 1168 | 775 |
| JavaScript, Bun | 652 | 1545 | 957 | 2272 | 1250 | 1485 | 3616 | 690 | 817 |
| JavaScript, Node | 1289 | 6364 | 1181 | 2602 | 1473 | 2796 | 5132 | 1362 | 973 |

### Fastest time, in milliseconds

| | fib | collatz | sieve | sort | matrix | strings | lines | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **119** | 133 | **178** | 377 | **46** | **39** | **35** | **69** | **22** |
| Rust | **119** | 133 | 216 | 379 | 536 | 211 | 973 | 237 | 165 |
| Rust, tuned by hand | – | – | – | – | 47 | 118 | 73 | – | 44 |
| C++ | **119** | 133 | 257 | 380 | 47 | 129 | 342 | 221 | 175 |
| Zig, unchecked | 122 | 134 | 231 | **375** | 439 | 174 | 40 | 642 | 165 |
| Zig, checked | 154 | 184 | 265 | 401 | 608 | 219 | 61 | 418 | 177 |
| Nim | 234 | 205 | 314 | 454 | 1112 | 217 | 1263 | 441 | 219 |
| Odin | 122 | **132** | 271 | 376 | 604 | 367 | 910 | 436 | 187 |
| Blood | 154 | 187 | 265 | 386 | 656 | 114 | 81 | 75 | 169 |
| Crystal | 155 | 248 | 378 | 475 | 1225 | 241 | 1075 | 461 | 174 |
| Go | 134 | 190 | 231 | 401 | 706 | 255 | 1009 | 240 | 220 |
| Swift | 155 | 189 | 297 | 422 | 1056 | 277 | 567 | – | 216 |
| Mojo | 128 | 357 | 240 | 418 | 613 | 114 | 956 | 159 | 125 |
| Java | 136 | 238 | 292 | 534 | 245 | 201 | 1655 | 311 | 268 |
| C# | 198 | 224 | 366 | 533 | 765 | 341 | 1144 | 374 | 250 |
| JavaScript, Bun | 209 | 486 | 300 | 733 | 385 | 245 | 1256 | 188 | 239 |
| JavaScript, Node | 411 | 1999 | 370 | 829 | 466 | 531 | 1656 | 392 | 310 |

### Peak memory, in MiB

| | fib | collatz | sieve | sort | matrix | strings | lines | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **1.4** | **1.4** | **6.2** | **39.6** | **4.6** | **70.1** | 1.7 | 242.3 | 96.9 |
| Rust | 1.6 | 1.6 | 6.4 | 41.8 | **4.6** | 117.8 | 1.5 | 295.5 | 97.0 |
| Rust, tuned by hand | – | – | – | – | 4.7 | 116.2 | 1.6 | – | 97.0 |
| C++ | **1.4** | **1.4** | **6.2** | 103.7 | **4.6** | 166.2 | **1.4** | 440.0 | **96.8** |
| Zig, unchecked | 1.5 | 1.6 | **6.2** | 68.8 | 4.7 | 109.9 | 1.5 | 289.6 | 97.0 |
| Zig, checked | 1.7 | 1.7 | 6.4 | 85.7 | 4.8 | 128.1 | 1.7 | 307.7 | 97.1 |
| Nim | 1.5 | 1.5 | 18.4 | 138.2 | 7.6 | 277.4 | 1.5 | 416.4 | 96.9 |
| Odin | 1.5 | 1.5 | 164.4 | 66.6 | 5.5 | 204.7 | 1.5 | **232.5** | 97.0 |
| Blood | **1.4** | **1.4** | 6.3 | 103.0 | 5.7 | 164.9 | 1.6 | 288.2 | 96.9 |
| Crystal | 2.9 | 2.9 | 34.9 | 115.3 | 9.8 | 213.2 | 3.8 | 362.6 | 98.5 |
| Go | 4.1 | 4.2 | 20.3 | 103.4 | 7.4 | 219.7 | 10.5 | 331.7 | 100.5 |
| Swift | 1.7 | 1.7 | 6.5 | 88.0 | 6.0 | 205.9 | 1.7 | – | 195.2 |
| Mojo | 12.1 | 12.1 | 16.9 | 114.3 | 15.4 | 176.9 | 12.0 | 397.0 | 396.2 |
| Java | 39.6 | 39.8 | 136.3 | 171.1 | 44.2 | 289.0 | 150.9 | 439.9 | 235.6 |
| C# | 42.0 | 42.0 | 91.3 | 109.9 | 42.1 | 244.3 | 46.5 | 711.0 | 135.8 |
| JavaScript, Bun | 28.3 | 30.0 | 46.3 | 91.3 | 42.4 | 616.9 | 52.8 | 323.1 | 125.3 |
| JavaScript, Node | 56.0 | 56.4 | 130.0 | 167.1 | 64.2 | 572.5 | 117.3 | 421.4 | 154.8 |

The computer was in use, so times vary: compare the cycles. Between two earlier runs on the same day, those of Amy and Bun differed
by at most 4 %.

Over all nine programs, as a geometric mean, C++ needs 2.27 times the cycles of Amy, Blood 2.41, Zig 2.63 without its checks, Rust 3.46, Mojo 3.48,
Odin 4.13, Go and Swift 4.27, Java 5.13, Nim 5.15, C# 5.29, Crystal 5.32, Bun 5.38 and Node 8.82. **That is not a general ranking.** `matrix` and `lines` were added when they could be improved, and the
compiler was improved for the loop in `wc` and the short texts in `strings`. Without these four, Rust needs 1.34 times the
cycles, C++ 1.37 and Bun 2.33. With the four programs tuned by hand, Rust needs 1.59 times the cycles over all nine, and is
as fast as Amy in `matrix`. In `fib`, `collatz` and `sort`, Amy, Rust and C++ are close to each other, because LLVM compiles
all three.

## What explains the differences

**`fib` and `collatz`: equal to Rust and C++.** LLVM gets practically the same code from all of them. Swift, Blood, Nim, Crystal
and checked Zig also test for overflow. Why Mojo is slow in `collatz`, and Nim in `fib`, has not been examined.

**`sort`: the same as Rust.** `swap` used to check its two positions in a way that LLVM could not combine with the
checks before it, which cost 2 %. Now it can.

**`sieve`: 18 % fewer cycles than Rust.** The first loop fills an array with `push`. Amy looks once before such a
loop whether there is room for all items, as `collect` does in Rust, so that a `push` only has to store the item. The inner
loop has steps that are not constant. LLVM would run several of its rounds at a time, and for that compute the number of rounds before each start.
Most starts run few rounds or none, so the preparation cost more than it saved: 855 million cycles. Amy asks LLVM not to
do that, but only for loops with such steps. When it asked for all loops, `map` over an array of numbers took twice as long.

**`matrix`: a twelfth of the cycles of Rust, with the same loops and the same checks.** The inner loop is
`c[i][j] += a[i][k] * b[k][j]`. Rust reads the address and the length of all three rows again in every round,
since LLVM cannot rule out that writing a number changed them, and so it cannot handle several numbers at once.
Amy tells LLVM that numbers and lengths are stored in different places. Before the loop, it checks that all rounds stay
inside of the rows, as Java's HotSpot does. If they do, no round needs a check. If they do not, a second version of the
loop runs, which stops in the same round and with the same message as if nothing had been checked before. Without either
of the two, `matrix` needed 1,900 million cycles.

This is about code as it is usually written. If the rows are looked up before the inner loop, with `zip`, Rust is as fast as
Amy: 142 and 143 million cycles. So is C++, which does not check bounds.

**`strings`: a third of the cycles of Blood and Mojo, a sixth of those of Rust.** A string is an address, a length and how much room
there is, 24 bytes in all. A text of up to 23 bytes is kept in these instead, so nothing has to be allocated, found again or
freed for it. All texts here are that short. Before, each of them needed memory of its own, and the program took 324 million
cycles and 118 MiB instead of 117 and 70. C++ keeps up to 22 bytes in place, too; why it needs more than three times
the cycles has not been examined. Digits are written eight at a time. Almost half of what Rust needs is `write!`, which goes
through general formatting code; with the digits written by hand, it needs 369.

**`lines`: a 31st of the cycles of `println!` in Rust.** `println!` calls the system for every line, also when it writes to
a file or another program. Amy collects lines unless a terminal shows them, as C does, and writes the parts of a template
right behind the lines before. Rust needs 219 million cycles with a `BufWriter`. Why C++ needs 1,071 has not been examined.

**`text`: 72 % fewer cycles than Rust, 69 % fewer than C++, and 7 % fewer than Blood.** Amy looks for the first and last byte of a word at 64 places
at once, and then compares only where both are. Rust's standard library looks at one place at a time. Rust programs that
need more use the crate `memchr`, where the idea is from, and Amy is as fast as that now: counting `tion` in the same text
takes 28 million cycles in Amy and 29 with `memchr`, `the` 27 and 28. Zig is slower without its checks than with them; that
was the same in three separate runs and is not explained. Swift is missing because its strings compare Unicode characters, not
bytes. That is different work and took 27 billion cycles. Crystal's `index` counts characters from the start of the text each time, so its program uses
`byte_index`, which counts bytes as the others do.

**`wc`: an eighth of the cycles of Rust or C++.** The loop remembers whether it is inside a word. Amy keeps such a
variable as one bit, which LLVM recognises, and so it can handle 16 bytes at a time. Rust and C++ store every `bool` as a
byte, and there LLVM gives up. In arrays, Amy does too, where single bits would be the slow way. With the same number
instead of a `bool`, Rust needs 133 million cycles.
The rest is how Amy counts. A counter has 64 bits, so only two fit into a register of the processor, next to 16 bytes of
text. In a loop over bytes that only counts, Amy uses counters of one byte and adds them to the real ones after every
192 rounds, before they can overflow. That took `wc` from 179 to about 64 million cycles. The idea is from the Rust crate
`bytecount`. With blocks like these written by hand, Rust should be as fast; nobody has measured that here.

**Memory.** Bun's higher use is its engine, about 28 MB before the program does anything, and in `strings` a
larger object for every string.

**Bun 1.5.0 against 1.4.5.** Run in turn on the same day, 1.5.0 needs 1 to 29 % less memory in all eight programs.
The cycles are the same within 3 %. Starting a program that prints one line takes 32 million cycles instead of 22,
and 12.7 ms instead of 10.8 at best.

## Cold start

`benchmarks/start/run.py`: a program that prints one line, started 200 times in each language in turn, from
starting the process to its end. 99 of 100 starts were at least as fast as the P99.

| Language | Median | P99 | Program |
| --- | ---: | ---: | ---: |
| C++ | 3.5 ms | 10.4 ms | 33 KiB |
| Nim | 3.6 ms | 9.3 ms | 73 KiB |
| Odin | 3.6 ms | 7.8 ms | 243 KiB |
| Swift | 3.7 ms | 8.5 ms | 49 KiB |
| Amy | 3.7 ms | 8.5 ms | 34 KiB |
| Rust | 3.8 ms | 9.4 ms | 425 KiB |
| Blood | 4.0 ms | 9.5 ms | 116 KiB |
| Zig | 4.0 ms | 7.8 ms | 387 KiB |
| Go | 4.6 ms | 8.9 ms | 2,434 KiB |
| Amy, `amy run` | 5.1 ms | 12.8 ms | – |
| Crystal | 5.4 ms | 13.8 ms | 571 KiB |
| Mojo | 11.2 ms | 17.7 ms | 35 KiB |
| Deno | 12.8 ms | 18.4 ms | – |
| Bun | 14.9 ms | 21.4 ms | – |
| C# | 31.6 ms | 50.6 ms | – |
| Java | 35.6 ms | 44.7 ms | – |
| Node | 37.1 ms | 57.5 ms | – |

The native languages differ by less than the measurement does. Almost all of their time is macOS starting a
process. The first start of a *new* file takes 65 to 110 ms in all of them, because macOS checks it first.

**`amy run` starts from source, like Bun, and in about a third of its time**, as long as the source has not changed. It keeps
the programs it builds, and reads the source each time to see that nothing changed. It no longer parses it for that:
it takes 9.3 million cycles instead of 39.6, and starting the program itself 9.0. After a change, this program takes about 50 ms, most of it in clang. On Macs with Apple's
processors, `amy run` loads the machine code into memory and starts it there. An executable would have to be linked
and then checked by macOS, which made it 300 ms. `go run` makes one, and takes 70 ms if nothing changed.

## Web servers

`benchmarks/http/run.py`: 64 connections kept open, one request at a time on each, seven rounds of one second after a
round to warm up. Every server uses one thread and gives the same answers with the same headers. The two waiting times
are for 5,000 requests a second, which all of them can handle, in the calmest round: 99 of 100 answers were at least as
fast as the P99. The last column is the time from starting the server to its first answer, the median of 15 starts.

| Server | Requests per second | Cycles per request | P50 | P99 | Memory | First answer after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Amy | 96,512 | 26,179 | 0.16 ms | 1.26 ms | 1.8 MiB | 4.0 ms |
| Rust, hyper | 89,424 | 31,122 | 0.15 ms | 0.43 ms | 3.6 MiB | 4.1 ms |
| Bun | 75,872 | 38,687 | 0.16 ms | 1.45 ms | 31.0 MiB | 15.1 ms |
| Elysia on Bun | 75,120 | 39,119 | 0.15 ms | 0.49 ms | 49.5 MiB | 41.9 ms |
| Hono on Bun | 72,656 | 40,715 | 0.15 ms | 0.48 ms | 43.4 MiB | 19.0 ms |
| Go | 67,744 | 44,634 | 0.15 ms | 0.58 ms | 15.7 MiB | 6.4 ms |
| Node | 54,064 | 55,127 | 0.14 ms | 0.39 ms | 85.2 MiB | 56.2 ms |

**The P99 is not settled.** It changed between rounds by more than between servers: that of Amy is 1.3 to 3.8 ms, that of
`hyper` 0.4 to 6.1 ms. Whether Amy's is really higher takes a computer with nothing else to do.

**Amy needs somewhat fewer cycles than `hyper`.** It was 4 % fewer, 7 % more and 8 % fewer in three runs while Amy
still waited with `poll`, and 12 to 20 % fewer in three runs since. An earlier version of this page said `hyper` needs 17 % less processor time.
That was one run, compared by time instead of cycles.

**About 95 % of a request is macOS**, sending, receiving and waiting. A server's own code cannot change that
part, so all servers are close. Amy's own code takes about 1,500 cycles per request, `hyper`'s 3,600 and Bun's
5,500.

**Idle connections cost little since Amy waits with `kqueue`, or `epoll` on Linux:** no more cycles per request with 1,000 of
them than without. An earlier version used `poll`,
which looks at every connection each time, and needed 81,900 cycles per request with 1,000 idle connections.

**Several requests at once.** The "plaintext" test of the TechEmpower benchmarks, which ended in 2026, sends 16 requests
together on each connection. That takes most of the system's work out of the picture. With `wrk` 4.2.0, 64 connections,
the best and the median of eight rounds of one second:

| Server | Best, requests per second | Median |
| --- | ---: | ---: |
| Amy | 797,583 | 528,259 |
| Rust, hyper with `pipeline_flush(true)` | 690,934 | 417,961 |
| Bun | 113,091 | 98,216 |

Without that setting, which is off by default, `hyper` reached 144,215. Browsers do not send requests like this. With one
request at a time, these servers are too close for requests per second to tell them apart here: `wrk` and `bombardier`
put Amy first, `oha` Bun, and two rounds of the same server differ by more than that.

### On several threads

`benchmarks/http/scale.py`: the same load for servers that use several threads, each on its own port, seven rounds in turns. `server.answer`
has a [light task](SPEC.md#light-tasks) for each connection, and `server.next` is the server above. Processor time and memory are those of the whole process.
Idle connections are 300. Measured on 2026-12-24 with hyper 1.13.1 on Tokio 1.55.0, Go 1.26.4 and Bun 1.5.0, load average 5.

| Threads | Server | Requests per second | Processor time per request | P50 | P99 | Memory | Per idle connection |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | Amy, `next` | 110,536 | 8.0 µs | 0.38 ms | 2.96 ms | 1.7 MB | 0.3 KB |
| | Rust, hyper | 100,296 | 9.8 µs | 0.43 ms | 3.05 ms | 4.1 MB | 18.7 KB |
| | Amy, `answer` | 92,792 | 11.4 µs | 0.43 ms | 3.92 ms | 3.1 MB | 19.7 KB |
| | Go | 89,368 | 12.4 µs | 0.43 ms | 1.81 ms | 15.7 MB | 23.9 KB |
| | Bun | 84,872 | 11.8 µs | 0.42 ms | 1.96 ms | 25.8 MB | 9.0 KB |
| 4 | Amy, `answer` | 81,760 | 19.1 µs | 0.24 ms | 1.70 ms | 3.8 MB | 19.7 KB |
| | Rust, hyper | 80,008 | 21.3 µs | 0.26 ms | 0.87 ms | 4.5 MB | 18.7 KB |
| | Go | 74,384 | 32.3 µs | 0.30 ms | 1.56 ms | 18.1 MB | 24.2 KB |
| 8 | Rust, hyper | 85,320 | 22.6 µs | 0.39 ms | 3.77 ms | 4.6 MB | 18.7 KB |
| | Amy, `answer` | 85,120 | 20.5 µs | 0.37 ms | 3.19 ms | 4.3 MB | 19.7 KB |
| | Go | 73,072 | 50.5 µs | 0.51 ms | 2.38 ms | 20.2 MB | 25.7 KB |

**More threads do not answer more of these requests.** Each asks for so little that the system on its way through the
loopback is the limit, in every language, while the program that makes the load has 85 % of its time left. Threads pay off when an
answer takes some calculation, and then keep the others from waiting for it. Without that, `next` on one thread is the fastest and needs least.

**Short requests next to calculations.** `benchmarks/http/mixed.py`: 16 connections ask for a short answer every 5 ms while three others
ask for one calculation of 3 ms after the other. Seven rounds of one second in turns, the median, load average 6.

| Threads | Server | P50 of a short request | P99 | Calculations per second |
| ---: | --- | ---: | ---: | ---: |
| 4 | Amy, `answer` | 0.17 ms | 0.49 ms | 962 |
| | Rust, hyper | 1.57 ms | 2.92 ms | 799 |
| | Go | 0.18 ms | 0.52 ms | 961 |
| 8 | Amy, `answer` | 0.17 ms | 0.50 ms | 963 |
| | Rust, hyper | 1.56 ms | 2.85 ms | 807 |
| | Go | 0.18 ms | 0.52 ms | 962 |

With `hyper`, a short request often waits for a calculation, although threads are free: the one that waits for all sockets may be the
one that calculates. Its authors ask programs to move such work to other threads with `spawn_blocking`. In Amy and Go, another thread
takes over the sockets.

**Since then, `answer` needs less processor time.** `amy profile` showed that nine tenths of it are system calls, so the difference had to be there.
On macOS, Amy got two events for each request, one of them only to say that the answer had arrived, and on one thread it asked for
events 0.30 times per request, `hyper` 0.08 times. Now it is one event, and 0.20 times. In turns with the version before, that is
11.0 instead of 12.3 µs on one thread (`hyper` in the same rounds: 12.2), and 18.0 instead of 20.9 µs on eight, on a busy computer.

**Since then, a connection only has a stack while there is a request.** In turns with the version before, on 2026-12-26: 300 idle connections take 1.8 instead of 20.3 KB each, where Bun takes 9.0 in the table above, and 512 busy ones
5.0 instead of 12.6 MB in all. Processor time for each request is 10.4 instead of 10.8 µs on one thread and 13.1 instead of 15.3 on eight, on a busy computer.

**Where Amy loses:** on one thread, `answer` needs more processor time than `next`, and `next` needs a sixth of the memory for an idle connection. How long the slowest answers take changes more between runs
than between servers.

## Work on several threads

`benchmarks/tasks/run.py` compares [groups of tasks](SPEC.md#threads) with Rayon 1.12.0 and threads of Rust, goroutines, and workers and
promises of Bun and Node.js: nine rounds in turns, the median, on 2026-12-24, load average 7. `group.run` and `parallelMap` are for calculations, so a
goroutine does the work of both here and of a light task. "Nodes" is a tree of tasks of very different sizes, and Skynet the
one [below](#light-tasks), without channels.

| Work | Threads | Amy | Rust | Go | Bun | Node.js |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Start a task and wait for it, ns | 8 | 9.5 | 36.3 | 322 | 17,700 | 10,200 |
| Start a thread of the system and wait for it, µs | 8 | 3.7 | 21.7 | | 6,430 | 8,050 |
| Fibonacci of 27, a task for each call, ms | 1 | 3.55 | 2.53 | 146 | | |
| | 4 | 0.97 | 0.74 | 75.2 | | |
| | 8 | 0.65 | 0.52 | 68.4 | | |
| Skynet, `group.run`, ms | 1 | 16.0 | 24.6 | 540 | 151 | 243 |
| | 4 | 4.9 | 25.3 | 308 | 157 | 245 |
| | 8 | 4.8 | 45.0 | 300 | 160 | 252 |
| Skynet, `parallelMap`, ms | 1 | 5.6 | 2.7 | | | |
| | 4 | 2.7 | 3.0 | | | |
| | 8 | 2.8 | 2.2 | | | |
| Nodes, `group.run`, ms | 1 | 47.9 | 51.0 | 96.5 | 109 | 73.9 |
| | 4 | 13.6 | 15.3 | 35.9 | 71.6 | 51.9 |
| | 8 | 8.2 | 11.0 | 24.9 | 75.3 | 55.2 |
| Nodes, `parallelMap`, ms | 1 | 46.7 | 46.8 | | | |
| | 4 | 13.0 | 12.3 | | | |
| | 8 | 8.2 | 6.9 | | | |

**Where Amy loses:** Rayon is 1.2 to 1.4 times as fast when each call of a tiny function is a task, and on eight threads 1.2 to 1.3 times as
fast with `parallelMap`. Skynet does not get faster from four threads to eight: at 5 ms, waking the others is a large part of it.
A program normally starts goroutines and not threads in Go, so that row is empty there.

Since this table, a thread on Apple's processors finds out which one it is without a call, `join` calls the function of a task directly, and `parallelMap`
goes through few items in one block. 31 rounds in turns on 2026-12-26, on a busy computer, the median in ms:

| Work | Threads | Before the last two | Now | Rayon |
| --- | ---: | ---: | ---: | ---: |
| Fibonacci of 27, a task for each call | 1 | 3.36 | 2.61 | 2.55 |
| | 8 | 0.72 | 0.60 | 0.54 |
| Skynet, `parallelMap` | 1 | 4.57 | 2.20 | 2.62 |
| | 8 | 0.94 | 0.64 | 2.28 |

### The items of an array

`benchmarks/parallel/run.py` compares `parallelMap` with `map` and with Rayon: nine rounds in turns, the median, on 2026-12-24, load average 6.
A cheap item is one multiplication and one addition.

| Items | `map` | Rust, one thread | Amy, 4 | Rayon, 4 | Amy, 8 | Rayon, 8 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 cheap ones | 595 ns | 299 ns | 2.4 µs | 6.3 µs | 2.4 µs | 17.8 µs |
| 100,000 cheap ones | 56.6 µs | 26.5 µs | 46.2 µs | 28.6 µs | 63.2 µs | 68.3 µs |
| 10 million cheap ones | 11.9 ms | 3.97 ms | 5.39 ms | 2.65 ms | 4.82 ms | 2.60 ms |
| 10 of 1.9 µs | 19.0 µs | 18.9 µs | 12.5 µs | 9.8 µs | 13.0 µs | 14.4 µs |
| 100 of 1.9 µs | 189.2 µs | 189.3 µs | 58.4 µs | 55.6 µs | 44.1 µs | 54.2 µs |
| 10,000 of 1.9 µs | 18.8 ms | 18.7 ms | 4.85 ms | 4.88 ms | 2.60 ms | 2.78 ms |
| 10,000, each takes longer than the one before | 18.6 ms | 18.8 ms | 4.84 ms | 4.83 ms | 2.63 ms | 2.69 ms |
| 10,000, the last 100 take 1,000 times as long | 20.4 ms | 20.4 ms | 5.71 ms | 8.18 ms | 4.96 ms | 3.13 ms |
| 100 of 1.9 µs, the first time | 186.0 µs | 191.2 µs | 119.0 µs | 75.0 µs | 137.0 µs | 77.5 µs |

`amy profile` then showed why Amy lost some of these, and three changes came of it. Fifteen rounds in pairs, the median:

| | Before | Now | Rust |
| --- | ---: | ---: | ---: |
| `map`, 1,000 cheap items | 590 ns | 298 ns | 293 ns |
| `map`, 100,000 | 55.7 µs | 26.6 µs | 26.3 µs |
| `map`, 10 million | 11.8 ms | 3.90 ms | 3.84 ms |
| `parallelMap`, 10 million, 8 threads | 4.77 ms | 2.51 ms | 2.46 ms |
| `parallelMap`, the last 100 take 1,000 times as long, 8 threads | 4.98 ms | 4.09 ms | 3.33 ms |

- *A function got the address of a number that it reads.* LLVM then loads it again for each item, and cannot make several results at once. Now it
  gets the number.
- *Programs with threads gave each block of 4 MB and more back to macOS* before they freed it, and got it back page by page for the next one. That is only
  needed once such a block has grown.
- *A thread that waited for a part slept until that was over*, also when there was something to do again. Now it looks from time to time.

**Where Amy loses:**

- *A few cheap items on several threads.* For 1,000 of them, `map` is the right choice in both languages.
- *The first time*, 142 µs. Amy starts its threads when the first map takes long enough, and Rayon had them before the clock started.

*A lot of work at the very end* was on this list too. Who waits for a part now takes other parts of the same array from any thread: 4.15 → 3.14 ms on eight threads,
Rayon 3.80, 25 rounds in turns on 2026-12-26.

## Light tasks

`benchmarks/light/run.py` compares [light tasks](SPEC.md#light-tasks) and channels with goroutines, Tokio, and `async`
functions in Bun and Node.js: seven rounds in turns, the median. Bun and Node.js have one thread for all of this. Skynet is a
[published benchmark](https://github.com/atemerev/skynet): a task starts ten others and adds up what they send, six levels deep, so
that a million of them each send a number. Measured on 2026-12-24 with Amy 0acadda and the change after it, Tokio 1.55.0
on rustc 1.100.0, Go 1.26.4, Bun 1.5.0 and Node.js 26.10.0, while other programs were running as well.

| Time | Threads | Amy | Tokio | Go | Bun | Node.js |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Start a task and wait for its result, ns | 1 | 90.3 | 280 | 633 | 55.7 | 168 |
| | 4 | 96.9 | 255 | 289 | | |
| | 8 | 114 | 259 | 337 | | |
| Two tasks, a value there and back, ns | 1 | 101 | 248 | 221 | 199 | 317 |
| | 4 | 100 | 200 | 257 | | |
| | 8 | 100 | 201 | 262 | | |
| Eight tasks send to one, ns per value | 1 | 17.5 | 105 | 25.4 | 136 | 199 |
| | 4 | 24.7 | 129 | 50.1 | | |
| | 8 | 33.2 | 135 | 69.3 | | |
| Skynet, ms | 1 | 167 | 475 | 534 | 381 | 590 |
| | 4 | 51.9 | 645 | 738 | | |
| | 8 | 32.8 | 372 | 337 | | |
| 64 connections, there and back, µs | 1 | 10.2 | 12.0 | 10.8 | 12.1 | 14.8 |
| | 4 | 10.0 | 10.4 | 11.3 | | |
| | 8 | 10.8 | 11.2 | 13.9 | | |
| Memory of a waiting task, KB | 8 | 17.1 | 0.26 | 2.84 | 1.33 | 2.11 |

What all threads needed together says more about a computer that has other things to do as well:

| Processor time | Threads | Amy | Tokio | Go | Bun | Node.js |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Start a task and wait for its result, ns | 1 | 192 | 234 | 648 | 149 | 369 |
| | 4 | 428 | 567 | 855 | | |
| | 8 | 719 | 648 | 1,093 | | |
| Two tasks, a value there and back, ns | 1 | 109 | 163 | 231 | 334 | 490 |
| | 4 | 108 | 323 | 369 | | |
| | 8 | 108 | 325 | 383 | | |
| Eight tasks send to one, ns per value | 1 | 20.0 | 50.6 | 28.3 | 173 | 244 |
| | 4 | 85.2 | 182 | 92.7 | | |
| | 8 | 148 | 317 | 167 | | |
| Skynet, ms | 1 | 170 | 297 | 538 | 591 | 1,044 |
| | 4 | 197 | 1,168 | 1,329 | | |
| | 8 | 203 | 2,057 | 1,323 | | |
| 64 connections, there and back, µs | 1 | 10.2 | 11.9 | 10.8 | 12.6 | 15.4 |
| | 4 | 28.0 | 27.8 | 34.7 | | |
| | 8 | 32.9 | 33.2 | 64.3 | | |
| Start a task that waits, µs | 8 | 45.2 | 6.29 | 6.94 | 6.28 | 8.81 |

**Where Amy loses:**

- *Memory of a waiting task* is still three times that of Tokio, but see below.
- *Processor time of starting tasks on eight threads* is 1.1 times that of Tokio: threads without work look for some. Since this table, a task takes
  128 instead of 192 bytes. In pairs, starting 300,000 of them on one thread takes 12 % less time, and 44 instead of 64 MB.
- *Bun starts tasks fastest.* Its tasks begin as function calls on the same thread.

**Since this table, a light task that waits has no stack,** see [performance](docs/performance.md#a-light-task-that-waits-has-no-stack). Five rounds in turns on 2026-12-26, load average 18 to 22, without Go:

| | Threads | Amy before | Amy | Tokio | Bun | Node.js |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Memory of a waiting task, KB | 8 | 17.1 | 0.86 | 0.26 | 1.34 | 2.36 |
| Processor time to start a task that waits, µs | 8 | 45.2 | 2.61 | 4.00 | 3.45 | 5.81 |
| Two tasks, a value there and back, ns | 1 | 101 | 75.5 | 242 | 203 | 319 |
| | 8 | 100 | 76.2 | 206 | 199 | 317 |
| Skynet, ms | 1 | 167 | 119 | 446 | 371 | 539 |
| | 8 | 32.8 | 27.0 | 398 | 405 | 555 |

"Before" is from the table above, so from another day. A task that calls itself while it waits, or uses `run` or `parallelMap`, still takes 17 KB. Starting tasks that end at once did not get faster: 95.5 ns with one thread, and Bun 52.6.

`amy profile` found what made several threads slow. Before that, Skynet took 124 ms on eight threads, longer than on four:
71 % of the processor time went to asking whether another thread looks for work, in a way that took that number away from all
other processors. Starting tasks took 251 ns on four threads, since those without work asked the system for news of sockets that they did
not have, and came back for each task. And on eight threads, 64 connections took 19 % longer than with Tokio: each thread waited for its own
sockets, and going to sleep and waking up was 37 % of the processor time. Now one thread waits for all of them.

## JSON

`benchmarks/json/run.py`: three files that most JSON libraries are compared with. `twitter` is mostly texts,
`citm_catalog` many small objects, `canada` almost only numbers. Every program reads them into values of the same known
types, which are worked out from the files; Bun and Node have no such types and make objects that can hold anything. All
programs have to show the same values as Python reads. Then each reads or writes 100 MB, five times. The numbers are
processor cycles for each byte of text, lower is better, on one core; those of Go include its garbage collector. On this
computer, 1 cycle per byte is 3.2 GB a second. Versions: simdjson 5.5.0 (On-Demand), sonic for Go 1.16.0, and those of Rust in
[`Cargo.lock`](benchmarks/json/rust/Cargo.lock).

| Reading | twitter | citm_catalog | canada |
| --- | ---: | ---: | ---: |
| Amy | **1.43** | **0.98** | **3.03** |
| simdjson (C++) | 1.79 | 1.30 | 6.38 |
| sonic-rs (Rust) | 2.40 | 2.12 | 5.36 |
| serde_json (Rust) | 2.80 | 2.50 | 8.02 |
| sonic (Go) | 3.70 | 2.86 | 9.11 |
| Go | 22.62 | 22.26 | 34.75 |
| Zig | 6.96 | 4.38 | 9.97 |
| Bun | 2.77 | 2.51 | 4.91 |
| Node | 4.67 | 3.59 | 7.96 |

These files are indented, so up to 71 % of them are spaces, and a library that skips those quickly looks good. Programs
send each other JSON without spaces. The same files without them:

| Reading, without spaces | twitter | citm_catalog | canada |
| --- | ---: | ---: | ---: |
| Amy | **1.56** | **2.45** | **3.04** |
| simdjson (C++) | 2.27 | 3.56 | 6.39 |
| sonic-rs (Rust) | 2.58 | 5.26 | 5.36 |
| serde_json (Rust) | 3.27 | 4.91 | 8.01 |
| sonic (Go) | 4.36 | 7.71 | 9.09 |
| Go | 24.24 | 38.51 | 34.96 |
| Zig | 8.76 | 10.77 | 9.98 |
| Bun | 3.03 | 4.83 | 4.81 |
| Node | 5.58 | 8.14 | 8.02 |

| Writing | twitter | citm_catalog | canada |
| --- | ---: | ---: | ---: |
| Amy | **0.56** | **0.84** | **2.23** |
| sonic-rs (Rust) | 1.14 | 2.05 | 2.78 |
| serde_json (Rust) | 1.98 | 2.29 | 2.72 |
| sonic (Go) | 5.85 | 9.31 | 14.40 |
| Go | 4.27 | 5.17 | 10.92 |
| Zig | 3.81 | 3.50 | 4.72 |
| Bun | 1.44 | 8.85 | 3.00 |
| Node | 4.03 | 9.17 | 4.44 |

**Where Amy is ahead.** Objects: the reader of a type compares the text with the name of the field that should come next,
all at once, instead of reading a name and looking it up. Numbers: eight digits are read at a time, and turned into an
`f64` with one wide multiplication.

**What the reader guesses.** It expects a new line to have as many spaces in front as its depth calls for, and compares
them instead of counting. Then the processor can go on with what follows before it knows where the last part ended. The
length of a text it cannot compare, but the processor can guess it: [`amy_foresee`](ARCHITECTURE.md#decisions) took
`twitter` from 1.98 to 1.45, and texts of random lengths, where most guesses are wrong, from 3.97 to 3.50.

**How Amy writes.** Texts are copied and searched for characters to escape in one pass, 16 bytes at a time. There is always
spare room at the end, so that a number or a short text needs a single check. The shortest digits of a number take one wide
multiplication in almost all cases.

**Where it is behind.** Memory: while reading, Amy has a copy of the text, so it needs more than `serde_json`: 8.0 instead
of 4.8 MiB for `citm_catalog`, and 14.0 instead of 8.7 for `canada`. Bun needs 46 and 54 MiB, Node 67 and 77.

**Not the same rules.** Amy accepts comments and a comma after the last item, the others here do not. `simdjson`, `sonic`
and `sonic-rs` were set up for speed as their documentation says.

## Formatting JSON

[amyjsonfmt](apps/jsonfmt/README.md) puts new spaces and lines into a JSON text and changes nothing else.
`benchmarks/jsonfmt/run.py` compares it with formatters and libraries that write the same bytes: the number in brackets is
their time divided by Amy's. Cycles for each byte, on one core. [All results](benchmarks/jsonfmt/RESULTS.md), and
[how they were measured](benchmarks/jsonfmt/README.md).

| Each entry on a line of its own | twitter | twitter, random spaces | citm_catalog | canada |
| --- | ---: | ---: | ---: | ---: |
| Amy | **1.31** | **1.44** | **1.05** | **2.54** |
| yyjson (C), which makes a tree | 1.66 (1.27×) | 4.67 (3.25×) | 1.43 (1.35×) | 3.92 (1.54×) |
| sonic-rs (Rust), which makes a tree | 3.54 (2.71×) | 6.35 (4.43×) | 3.23 (3.06×) | 12.26 ² |
| jsonxf (Rust), which checks nothing | 2.43 (1.86×) | 5.48 (3.81×) | 3.00 (2.86×) | 6.25 (2.46×) |
| tidwall/pretty (Go), which checks nothing | 2.96 (2.26×) | 6.25 (4.34×) | 3.00 (2.86×) | 7.85 (3.09×) |
| JJPWRGEM (Rust) | 6.03 (4.61×) | 8.85 (6.15×) | 5.01 (4.77×) | 10.19 (4.01×) |
| Zig, `std.json.Scanner` | 7.12 (5.45×) | 11.15 (7.75×) | 4.71 (4.49×) | 8.76 (3.45×) |
| Oxc (Rust) | 10.62 (8.12×) | 15.67 (10.88×) | 7.33 (6.98×) | 20.63 (8.12×) |
| Go, `json.Indent` | 14.45 (11.05×) | 17.99 ¹ | 12.58 (11.98×) | 19.68 (7.74×) |
| Biome (Rust) | 44.31 (33.90×) | 69.77 ¹ | 35.02 (33.34×) | 95.28 (37.50×) |

| As much on a line as fits into 80 columns | twitter | twitter, random spaces | citm_catalog | canada |
| --- | ---: | ---: | ---: | ---: |
| Amy | **1.49** | **6.58** | **1.13** | **2.70** |
| Oxc (Rust) | 12.75 (8.57×) | 19.45 (2.96×) | 10.21 (9.07×) | 37.57 (13.91×) |
| Amy, with the rules of Biome | **1.48** | **6.55** | **1.12** | **2.70** |
| Biome (Rust) | 44.74 (30.14×) | 71.39 (10.89×) | 37.16 (33.05×) | 113.59 (42.13×) |

The commands, from start to end, at 80 columns:

| | tiny, 0.3 KB | twitter, 0.6 MB | canada, 2.3 MB | large, 29 MB |
| --- | ---: | ---: | ---: | ---: |
| Amy | 3.6 ms, 1 MiB | 4.1 ms, 2 MiB | 5.4 ms, 8 MiB | 15.9 ms, 59 MiB |
| Oxfmt | 44.4 ms (12.3×), 18 MiB | 48.3 ms (11.9×), 25 MiB | 74.8 ms (13.8×), 65 MiB | 232.5 ms, 354 MiB ² |
| Biome | 11.7 ms (3.2×), 12 MiB | 26.4 ms (6.2×), 21 MiB | 137.1 ms (24.0×), 98 MiB | 1290.0 ms, 612 MiB ² |
| Prettier | 72.5 ms (20.1×), 28 MiB | 196.1 ms (48.3×), 141 MiB | 608.3 ms (111.9×), 321 MiB | 5000.6 ms, 2685 MiB ² |

¹ writes another layout, ² also writes some numbers in another way. Texts from 1 MB on are cut into parts that all
processors format at once: of the 15.9 ms for `large`, formatting takes 5.7, and 24.7 on one processor.

Many files at once, formatted in place at 80 columns, with the most memory:

| | 300 small files | 5000 small files | 24 files, 33.5 MB |
| --- | ---: | ---: | ---: |
| Amy | 9.9 ms, 2 MiB | 83.0 ms, 2 MiB | 19.9 ms, 48 MiB |
| Amy, one thread | 18.8 ms (1.9×), 2 MiB | 247.3 ms (3.0×), 2 MiB | 72.7 ms (3.7×), 33 MiB |
| Biome | 27.0 ms (2.7×), 17 MiB | 285.9 ms (3.4×), 45 MiB | 368.5 ms (18.5×), 548 MiB |
| Oxfmt | 61.8 ms (6.2×), 26 MiB | 320.8 ms (3.9×), 29 MiB | 131.7 ms (6.6×), 467 MiB |

In memory, no other program needs less time for any of the 24 files.

## Parsing JavaScript and TypeScript

[jsparse](apps/jsparse/README.md) makes a complete syntax tree of JavaScript, TypeScript, JSX and TSX. `benchmarks/jsparse/run.py`
compares it with SWC Next 0.12, Yuku, Oxc 0.164 and SWC 48: the text is in memory, the tree is complete, one process, one
thread, and the others are built for speed and for this processor, those in Rust with mimalloc. The times below are for new memory in
each round; [the other tables](benchmarks/jsparse/README.md#results) have it with memory kept, for a new process and for freeing the tree.

| Time | typescript.js, 8.2 MB | checker.ts, 3.1 MB | lib.dom.d.ts, 2.4 MB | cal.com.tsx, 1.1 MB | react.js, 72 KB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Amy | **13.79 ms** | **4.75 ms** | **1.44 ms** | **2.07 ms** | **82.4 µs** |
| SWC Next (Rust) | 14.73 ms (1.07×) | 4.98 ms (1.05×) | 1.61 ms (1.12×) | 2.25 ms (1.09×) | 82.9 µs (1.01×) |
| Yuku (Zig) | 18.83 ms (1.37×) | 6.64 ms (1.40×) | 2.51 ms (1.74×) | 3.78 ms (1.83×) | 125.3 µs (1.52×) |
| Oxc (Rust) | 23.29 ms (1.69×) | 6.76 ms (1.42×) | 2.62 ms (1.82×) | 2.78 ms (1.34×) | 117.7 µs (1.43×) |
| SWC (Rust) | 47.37 ms (3.44×) | 15.28 ms (3.22×) | 5.27 ms (3.66×) | 7.36 ms (3.56×) | 303.6 µs (3.68×) |

| Most memory, without the text | typescript.js | checker.ts | lib.dom.d.ts | cal.com.tsx | react.js |
| --- | ---: | ---: | ---: | ---: | ---: |
| Amy | **9.7 MiB** | **3.5 MiB** | **1.7 MiB** | **1.6 MiB** | **0.2 MiB** |
| SWC Next | 20.1 MiB | 6.5 MiB | 3.1 MiB | 4.1 MiB | 0.4 MiB |
| Yuku | 45.2 MiB | 15.0 MiB | 6.9 MiB | 7.1 MiB | 0.5 MiB |
| Oxc | 40.4 MiB | 12.4 MiB | 5.8 MiB | 6.2 MiB | 0.5 MiB |
| SWC | 76.7 MiB | 24.1 MiB | 9.1 MiB | 12.0 MiB | 1.0 MiB |

That is 12.6 bytes for each of the 806,042 nodes of `typescript.js`, against 26 with SWC Next, 53 with Oxc, 59 with Yuku and 100 with SWC.

| Every file, once | VS Code 1.105.0: 6,203 files, 77 MB | | a private project: 39,350 files, 653 MB | |
| --- | ---: | ---: | ---: | ---: |
| Amy | **154 ms** | **24.9 MiB** | **1577 ms** | **27.6 MiB** |
| SWC Next | 158 ms (1.03×) | 30.8 MiB | 1864 ms (1.18×) | 55.5 MiB |
| Yuku | 189 ms (1.23×) | 59.1 MiB | 2010 ms (1.27×) | 51.0 MiB |
| Oxc | 202 ms (1.31×) | 45.4 MiB | 2210 ms (1.40×) | 53.3 MiB |
| SWC | 545 ms (3.54×) | 75.8 MiB | 6038 ms (3.83×) | 54.9 MiB |

**Where it is not ahead.** For `react.js`, SWC Next needs the same time: the difference is smaller than what two runs differ by. A small file that is
parsed 400 times is learned by heart by the processor, which helps those most who ask the most conditions. When a new process parses it as
its first file, Amy is ahead by 26 %. The times for whole projects are from an earlier run, before Amy needed 1 to 3 % fewer cycles.

**What the times leave out.** Every parser finds some errors only in a second pass, which is not in the table. Of 4,802 wrong programs
of Test262, parsing alone refuses 2,711 with Amy, 2,798 with SWC Next, 2,931 with Yuku, 2,909 with Oxc and 3,121 with SWC. With
[`check`](apps/jsparse/README.md#what-is-wrong) behind it, Amy refuses 4,584, or 4,602 if it is told which of them are modules, and needs
1.5 to 1.7 times as long: 21.00 ms for `typescript.js`. The second passes of the others were not measured; they also find names that are declared
twice, which here is the work of [`jsmodel`](apps/jsmodel/README.md#mistakes): with it, Amy refuses all 4,802.

**The trees are right.** All 39 of acorn-jsx, all 47,812 of Test262 and 10,311 of 10,315 of TypeScript's own tests are the same as those of
Acorn and TypeScript-ESLint. In [the other four](benchmarks/jsparse/README.md#what-is-not-the-same), the expected tree is wrong.

## Maps, and arrays with functions

`benchmarks/collections/run.py` does what ordinary programs do all the time: the same work with the same data in each language, and all have to
get the same result. The least of 14 times in turns, on 2026-12-26 on an M1 Max with much else to do, with rustc 1.100.1, Go 1.26.4 and Bun 1.5.0. "Miss" looks
for keys that are not there, "update" reads and writes, and "chain" is `map`, `filter` and `reduce` in a row. All sort with a comparison and keep equal items in their order.

### Maps with numbers as keys

| ns for an item | Items | Amy | Rust | Go | Bun |
| --- | ---: | ---: | ---: | ---: | ---: |
| add | 10 | **10.1** | 40.5 | 33.5 | 15.2 |
| add | 10,000 | **12.1** | 41.4 | 40.3 | 16.6 |
| add | 1,000,000 | **18.6** | 55.6 | 64.3 | 47.6 |
| find | 10 | **3.01** | 10.6 | 7.36 | 4.66 |
| find | 10,000 | **4.97** | 12.2 | 11.0 | 10.5 |
| find | 1,000,000 | **17.9** | 49.8 | 40.5 | 40.8 |
| miss | 10 | **1.63** | 9.47 | 6.63 | 3.93 |
| miss | 10,000 | **2.85** | 13.1 | 12.4 | 11.9 |
| miss | 1,000,000 | 27.3 | **21.4** | 41.2 | 33.2 |
| update | 10 | **3.09** | 11.2 | 8.53 | 8.45 |
| update | 10,000 | **6.02** | 12.2 | 12.1 | 17.7 |
| update | 1,000,000 | **21.0** | 45.4 | 45.8 | 64.1 |
| walk | 10 | **0.49** | 0.87 | 11.6 | 1.85 |
| walk | 10,000 | **0.66** | 1.76 | 7.82 | 2.30 |
| walk | 1,000,000 | **0.56** | 2.73 | 8.60 | 1.97 |
| delete | 10 | **5.98** | 16.0 | 25.1 | 14.4 |
| delete | 10,000 | **9.46** | 28.8 | 33.5 | 22.1 |
| delete | 1,000,000 | **29.1** | 61.8 | 119.3 | 52.3 |

### Maps with texts as keys

| ns for an item | Items | Amy | Rust | Go | Bun |
| --- | ---: | ---: | ---: | ---: | ---: |
| add | 10 | 13.9 | 65.0 | 35.0 | **13.4** |
| add | 10,000 | 18.1 | 70.4 | 57.1 | **17.7** |
| add | 1,000,000 | **30.0** | 143.5 | 104.5 | 120.5 |
| find | 10 | 5.20 | 15.2 | 9.69 | **4.39** |
| find | 10,000 | 9.30 | 22.6 | 16.9 | **9.16** |
| find | 1,000,000 | **33.8** | 124.3 | 89.6 | 92.2 |
| miss | 10 | 3.65 | 12.7 | 6.90 | **3.39** |
| miss | 10,000 | **7.60** | 20.4 | 16.2 | 10.4 |
| miss | 1,000,000 | **36.6** | 49.9 | 81.4 | 94.9 |
| update | 10 | **5.34** | 33.1 | 13.4 | 7.41 |
| update | 10,000 | **9.71** | 40.2 | 22.0 | 16.0 |
| update | 1,000,000 | **40.1** | 217.6 | 130.2 | 145.6 |
| walk | 10 | **0.42** | 0.73 | 9.92 | 1.61 |
| walk | 10,000 | **0.55** | 1.56 | 6.74 | 2.17 |
| walk | 1,000,000 | **0.65** | 2.78 | 8.82 | 2.31 |
| delete | 10 | **8.43** | 31.8 | 36.1 | 12.5 |
| delete | 10,000 | **15.2** | 58.4 | 45.8 | 23.5 |
| delete | 1,000,000 | **57.5** | 215.8 | 248.0 | 143.4 |
| find new | 10 | **5.10** | 15.1 | 11.0 | 38.1 |
| find new | 10,000 | **10.0** | 22.6 | 18.9 | 52.1 |
| find new | 1,000,000 | **44.2** | 141.3 | 124.9 | 482.9 |

### Arrays

| ns for an item | Items | Amy | Rust | Go | Bun |
| --- | ---: | ---: | ---: | ---: | ---: |
| map | 1,000 | **0.33** | 0.46 | 1.08 | 14.8 |
| map | 100,000 | 0.26 | **0.26** | 0.70 | 2.14 |
| filter | 1,000 | **0.29** | 1.00 | 1.42 | 13.2 |
| filter | 100,000 | **0.28** | 0.54 | 1.37 | 1.80 |
| reduce | 1,000 | **0.08** | **0.08** | 0.33 | 9.75 |
| reduce | 100,000 | 0.10 | **0.09** | 0.37 | 0.95 |
| chain | 1,000 | **0.50** | **0.50** | 2.75 | 38.4 |
| chain | 100,000 | 0.47 | **0.47** | 2.98 | 4.21 |
| texts | 1,000 | **9.92** | 60.8 | 50.5 | 46.6 |
| texts | 100,000 | **9.48** | 53.3 | 64.2 | 42.7 |
| sort numbers | 1,000 | **6.42** | 6.67 | 76.7 | 84.6 |
| sort numbers | 100,000 | 12.2 | **11.6** | 154.7 | 128.0 |
| sort structs | 1,000 | 15.8 | **15.2** | 101.6 | 67.4 |
| sort structs | 100,000 | 23.2 | **20.9** | 199.6 | 166.8 |
| sort by name | 1,000 | 43.0 | **38.8** | 155.1 | 160.1 |
| sort by name | 100,000 | 79.1 | **73.9** | 313.3 | 386.5 |

**Where Amy loses:** if the same text object is looked up again, Bun is level or up to a fifth faster in small and medium maps, since it keeps the hash of a text in that object. "Find new" has the
same keys, but cut out of a long text just before, as they come from a file or a request: then Bun takes 5 to 11 times as long as Amy. Looking for numbers that are not in a map with a million others takes 1.0 to
1.6 times as long as in Rust, which differs from run to run. Sorting takes a little longer than in Rust.

**What explains the differences.** The maps of Rust use SipHash, which is slower and made for keys that an attacker chooses; many Rust programs use a
crate with a faster hash instead, and nobody has measured that here. Amy and Bun keep entries in the order in which they came, so walking through them is
like walking through an array, while Go starts at a random place each time. In Rust and Go, a text of its own is allocated for each key that is added
or made by `map`. Amy keeps texts of up to 23 bytes in place.

## Many small objects

`benchmarks/run.sh expressions` builds 20 expressions of 524,287 parts each, evaluates and frees them. Each part is an object of
its own, as programs have them that work with trees, and [Amy puts such objects on pages](ARCHITECTURE.md) instead of asking `malloc`. The one tuned by hand has all parts of an expression in one array instead.
On the M1 Max, with amy db0b27b:

| | Cycles, in millions | Fastest time, in ms | Peak memory, in MiB |
| --- | ---: | ---: | ---: |
| **Amy** | 168 | 55 | 9.7 |
| Rust | 676 | 220 | 18.0 |
| Rust, tuned by hand | 142 | 49 | 11.9 |
| C++ | 550 | 191 | 9.7 |
| Zig, unchecked | 330 | 114 | 9.9 |
| Zig, checked | 362 | 121 | 10.0 |
| Go | 991 | 202 | 27.6 |
| Swift | 945 | 304 | 18.2 |
| Mojo | 1407 | 447 | 21.3 |
| Java | 533 | 120 | 159.5 |
| JavaScript, Bun | 861 | 168 | 141.1 |
| JavaScript, Node | 1448 | 397 | 326.3 |

It is not one of the nine programs above, and not part of their averages.

## Messages and failures

`benchmarks/log/run.py`: what `log` costs next to `log/slog` in Go, `eprintln!` in Rust and `console` in Bun, and what an
error costs that is caught, or that ends the program. "Same bytes" means that all four write exactly the same.
"Idiomatic" is what each would normally use, so the output differs. The time to start a program is taken out, except in
the rows in milliseconds. A language is only named as the fastest if it is ahead by 3 % in 95 of 100 random choices from its runs.

| | Amy | Rust | Go | Bun | Fastest |
| --- | ---: | ---: | ---: | ---: | --- |
| start | 3.3 ms (p95 4.1) | 3.5 ms (p95 5.2) | 4.3 ms (p95 5.6) | 13.1 ms (p95 13.7) | inconclusive |
| disabled debug | 0.8 ns (p95 0.8) | 2.2 ns (p95 2.3) | 20.6 ns (p95 21.3) | 1.1 ns (p95 1.2) | Amy |
| message, same bytes | 493.2 ns (p95 601.7) | 595.6 ns (p95 671.7) | 608.0 ns (p95 690.9) | 688.2 ns (p95 809.0) | Amy |
| message, idiomatic | 520.8 ns (p95 625.3) | 1,254.4 ns (p95 1,419.7) | 1,117.6 ns (p95 1,245.8) | 721.4 ns (p95 818.2) | Amy |
| coloured message, same bytes | 1,358.4 ns (p95 1,458.2) | 1,464.8 ns (p95 1,596.9) | 1,467.0 ns (p95 1,611.6) | 1,626.8 ns (p95 1,813.3) | Amy |
| list, same bytes | 38.4 ns (p95 41.4) | 82.9 ns (p95 86.4) | 34.8 ns (p95 37.0) | 38.4 ns (p95 41.2) | Go |
| list, idiomatic | 39.1 ns (p95 45.2) | 84.5 ns (p95 92.8) | 215.8 ns (p95 223.6) | 300.1 ns (p95 315.6) | Amy |
| nested value, idiomatic | 1,903.7 ns (p95 2,022.6) | 6,427.3 ns (p95 6,818.6) | 2,749.4 ns (p95 3,044.2) | 5,524.1 ns (p95 5,929.9) | Amy |
| caught error | 14.2 ns (p95 16.7) | 14.4 ns (p95 16.9) | 16.1 ns (p95 19.4) | 237.6 ns (p95 251.8) | inconclusive |
| uncaught, 1 call deep | 3.7 ms (p95 5.2) | 6.1 ms (p95 7.4) | 6.8 ms (p95 8.8) | 12.9 ms (p95 14.6) | Amy |
| uncaught, 10 calls deep | 3.6 ms (p95 5.6) | 6.2 ms (p95 8.1) | 6.9 ms (p95 8.3) | 13.2 ms (p95 15.1) | Amy |
| uncaught, 100 calls deep | 3.5 ms (p95 5.4) | 7.1 ms (p95 8.6) | 8.1 ms (p95 10.0) | 12.9 ms (p95 14.9) | Amy |

The same runs in other units, and what they needed:

| | Amy | Rust | Go | Bun |
| --- | ---: | ---: | ---: | ---: |
| message, same bytes: messages/s | 2,027,712 | 1,678,958 | 1,644,618 | 1,453,152 |
| bytes each, writes for ten | 25.8, 10 | 25.8, 10 | 25.8, 10 | 25.8, 10 |
| message, idiomatic: messages/s | 1,919,974 | 797,223 | 894,790 | 1,386,141 |
| bytes each, writes for ten | 25.8, 10 | 19.8, 30 | 77.8, 10 | 19.8, 10 |
| coloured message, same bytes: messages/s | 736,150 | 682,666 | 681,668 | 614,718 |
| bytes each, writes for ten | 34.6, 10 | 34.6, 10 | 34.6, 10 | 34.6, 10 |
| start: most memory | 1,744 KiB | 1,856 KiB | 4,432 KiB | 11,648 KiB |
| message, same bytes: most memory | 1,776 KiB | 1,952 KiB | 6,000 KiB | 30,080 KiB |
| nested value, idiomatic: most memory | 1,856 KiB | 2,096 KiB | 10,720 KiB | 26,864 KiB |
| uncaught, 100 calls deep: most memory | 1,920 KiB | 5,408 KiB | 4,544 KiB | 13,328 KiB |
| program | 101 KiB | 531 KiB | 2,971 KiB | – |

Rust has no levels, so its disabled message is a check of a variable. Its programs were built with line numbers and run
with `RUST_BACKTRACE=1`. Errors in Rust and Go are values without a list of calls, which is what makes them cheap.

**Amy loses once.** Go needs 9 % less time to make the same text from a list, and Bun as much as Amy. An error that is caught
costs as much as in Rust, although each `throw` notes which calls led there. It looks at up to 128 calls, so in a deep
recursion a `throw` takes several times as long. All of this was measured with amy 1cf946c, on a computer in use.

### What it costs programs that never fail

`benchmarks/log/cost.py <amy from before>`, the least of ten runs, compared with the compiler from just before this was added:

| | Instructions | Cycles | Most memory | Program |
| --- | ---: | ---: | ---: | ---: |
| fib | +0.0% | +0.1% | -1.3% | 33 → 33 KiB |
| collatz | +0.0% | -0.4% | -0.0% | 33 → 33 KiB |
| sieve | +0.0% | +0.3% | -0.3% | 33 → 36 KiB |
| sort | +0.4% | -0.5% | -0.0% | 33 → 36 KiB |
| matrix | +0.0% | +0.2% | -0.0% | 33 → 52 KiB |
| strings | +0.0% | +0.1% | +0.0% | 33 → 36 KiB |
| lines | +1.0% | -0.7% | -1.2% | 33 → 33 KiB |
| text | +0.0% | +0.2% | +0.0% | 34 → 53 KiB |
| wc | +0.0% | +0.0% | +0.0% | 34 → 53 KiB |
| hello | -0.1% | +1.5% | +0.0% | 33 → 33 KiB |
| checked | +15.0% | -1.6% | -0.0% | 33 → 36 KiB |
| handled | +164.1% | +164.9% | +0.0% | 33 → 36 KiB |

| `amy run` | Before | Now |
| --- | ---: | ---: |
| cache after the first run | 144 KiB | 267 KiB |
| cache after five more | 144 KiB | 267 KiB |
| cache after a change | 288 KiB | 535 KiB |
| most memory of the first run | 1,840 KiB | 2,048 KiB |
| most memory of the others | 1,824 KiB | 2,064 KiB |

- `checked` is a function that calls itself and checks an index each time, the worst case. `handled` throws and catches
  a million errors.
- Programs grow by the tables that lead from an address to a line, and by the code that prints a report.
- `amy run` keeps more, since the tables are in the object files too. Running a program again writes nothing. Reports and
  messages are never written to a file.

### What a report knows

| | Calls | Lines of source | Checked |
| --- | --- | --- | --- |
| macOS, arm64 | all, also those that LLVM made part of others | yes | the whole suite |
| Linux, arm64 | the same | yes | in a container, with clang 19 |
| Linux, x86-64 | the same | yes | the whole suite, on GitHub |
| macOS, x86-64 | the same | yes | only by hand with an earlier version, under emulation |

In all of them, functions that call themselves or each other can run as a loop, and the report says that calls may be
missing. A full stack ends the program with a report of its own, which names the size of the stack and the calls.

### What other tools do, and what Amy took from them

Looked at on 2026-12-23 by running the same small programs: a failure three calls deep in two or three files, an error
that is passed on twice, and values with a negative zero, special characters and deep nesting. Rust 1.100.0, Go 1.26.4,
Zig 0.17.1, Bun 1.5.0, Node 26.10.0 and Python 3.15. [Consola](https://github.com/unjs/consola) was only a model for the look.

| Question | What they do | Amy | The price |
| --- | --- | --- | --- |
| Where did it fail? | [Rust's compiler](https://rustc-dev-guide.rust-lang.org/diagnostics.html) marks the expression and adds a second place if that explains the first. [Bun](https://bun.com/docs/runtime/debugger) shows lines of source for errors at run time too, read from the file | The same report for the compiler and for programs. The line is the one that was compiled | Lines of source are in the program, where others can read them |
| How did execution get here? | [Go](https://pkg.go.dev/runtime#CallersFrames) has tables in every program and names inlined calls. An optimised [Rust](https://doc.rust-lang.org/std/backtrace/struct.Backtrace.html) program shows only `main` unless [debug information](https://llvm.org/docs/SourceLevelDebugging.html) is asked for, which macOS keeps in another file | Tables in every program, as in Go, but only for calls that can fail. They are read only when something fails | The size of programs, see below |
| Where did the error travel? | [Zig](https://ziglang.org/documentation/master/#Error-Return-Traces) notes each `try` that passes an error on, but not in optimised programs by default. [Python](https://docs.python.org/3/library/traceback.html) keeps causes apart from callers and counts repeated lines after the third | The calls that led to each `throw`, noted there and not at each `try`, since these are the same calls. Thrown again and made elsewhere are named as such. Repeated calls are counted | Every `throw` walks up the stack, also when the error is handled |
| How should a value read? | [Rust](https://doc.rust-lang.org/std/fmt/trait.Debug.html) shows types and field names without limits. [Node](https://nodejs.org/api/util.html#utilinspectobject-options) stops at 2 levels, 100 items and 10,000 characters, `Bun.inspect` at 100 items. [Elixir](https://hexdocs.pm/elixir/Inspect.Opts.html) limits the items of the whole value | Names as in Rust; limits for levels, items, characters and in all; no code of the program is called | A type cannot choose how `inspect` shows it |
| How cheap is a disabled message? | Go's [`slog`](https://pkg.go.dev/log/slog) checks the level before it formats, but the caller has built the arguments | The same: `debug(value)` reads one number, and does not look at the value | `debug(inspect(x))` still builds the text |

## What a game needs

`benchmarks/game/run.py` measures the parts a terminal game consists of, and such a game as a whole, in Amy, Rust, Go
and Bun. Every part ran three times on an Apple M1 Max with macOS 27.0, on 23 December 2026 from 22:05 to 22:16, at a
load of 4 to 7 on 10 cores: Apple clang 21.0.0, rustc 1.100.0 with `opt-level=3`, Go 1.26.4, Bun 1.5.0. The tables show
medians, and the standard deviation after ±. All times are in [`benchmarks/results/game`](benchmarks/results/game).

- The same algorithm on the same seeded input. All four have to compute the same checksum, or draw the same bytes,
  before a time counts. They take turns, in a different order each round.
- Rust, Go and Bun use what a program there normally would. Rust calls the C library for mathematics, like Amy. Go and
  Bun bring their own. Bun's `Math` takes and returns `f64`, and its numbers in arrays are typed arrays.
- Amy, Rust, Go and Bun check the bounds of arrays; Rust and Amy leave out checks that the compiler can prove. Go and
  Bun collect garbage in between, which is in their times. Bun compiles while it runs; each part runs a while before it
  is timed.
- Go calls C through `cgo` and Bun through `bun:ffi`. Neither can call a variadic function directly.
- Only Amy takes over the terminal itself. For the others, `run.py` prepares it, since they would need a package.
- Sound is mixed into memory. Nothing here says how it sounds, or how late a device plays it.

### The whole game

[examples/dungeon.amy](examples/dungeon.amy) without a terminal, a device or a clock: 3,000 steps of a game with fixed
input, each drawn and with its sound mixed. All four draw the same 8,781,064 bytes and mix the same 4,800,000 frames.

| | Amy | Rust | Go | Bun |
| --- | ---: | ---: | ---: | ---: |
| whole process, ms | 63.2 ± 1.1 | 68.5 ± 1.6 | 85.6 ± 1.0 | 185.3 ± 1.8 |
| whole process, million cycles | 194 ± 1 | 211 ± 1 | 265 ± 1 | 833 ± 7 |
| frames per second | 47,459 | 43,765 | 35,067 | 16,186 |
| a step: half / 99% / all are under, µs | 18 / 27 / 60 | 20 / 31 / 80 | 25 / 40 / 115 | 44 / 233 / 1,505 |
| 600 steps, peak memory | 6.7 MiB | 2.8 MiB | 5.5 MiB | 42.3 MiB |
| 3,000 steps, peak memory | 6.8 MiB | 2.9 MiB | 6.6 MiB | 44.9 MiB |
| 60,000 steps, peak memory | 7.9 MiB | 3.9 MiB | 10.9 MiB | 64.5 MiB |
| size, bytes | 91,656 | 515,624 | 2,564,994 | 138,704,976 |

Since this table, the sound library of macOS is only loaded for a sound, which this run has none of: 600 steps take 2.73 instead of 5.56 MiB, and Rust 2.62, measured on 2026-12-26.

For Bun, the size is that of Bun itself. A step takes 4.95 allocations in Amy and 2.94 in Rust. In 60,000 steps, Amy's
memory grows from 6.8 to 7.9 MiB and Rust's from 2.9 to 3.9.

### Mathematics

| | Amy | Rust | Go | Bun | Amy / Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| `sin` and `cos` of an angle, ns | 7.4 ± 0.28 | 7.28 ± 0.16 | 18.6 ± 0.74 | 10.4 ± 0.24 | 1.02 |
| `atan2`, ns | 13.7 ± 1 | 12.2 ± 1.1 | 14.2 ± 0.43 | 26.9 ± 0.38 | 1.12 |
| `sqrt` in a loop, ns | 0.96 ± 0.0069 | 0.975 ± 0.021 | 0.948 ± 0.0054 | 0.952 ± 0.0099 | 0.98 |
| turning a point, ns | 5.98 ± 0.27 | 6.22 ± 0.22 | 18.4 ± 0.84 | 10.9 ± 0.13 | 0.96 |
| `sin`, largest error | 0.66 | 0.66 | 19.68 | 0.66 | |
| `cos`, largest error | 0.97 | 0.97 | 6.35 | 0.97 | |
| `tan`, largest error | 0.87 | 0.87 | 19.68 | 0.87 | |
| `acos`, largest error | 0.95 | 0.95 | 9926.78 | 0.95 | |
| `pow`, largest error | 0.00 | 0.00 | 251349.23 | 2.70 | |
| `exp`, largest error | 0.00 | 0.00 | 0.67 | 0.00 | |

The errors are for 4,096 arguments, compared with 420 digits, in units of 2^-52 of the result. Amy and Rust call the C
library of macOS. Go has its own functions and is far off where the result is close to 0 (`sin`, `tan`), for `acos`
near 1 and for large powers.

### Tables and defaults, in ns per item

| | Amy | Rust | Go | Bun | Amy / Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| a table in order | 0.683 ± 0.0061 | 0.688 ± 0.0043 | 0.726 ± 0.013 | 1.44 ± 0.027 | 0.99 |
| a table in random order | 0.686 ± 0.0058 | 0.687 ± 0.0083 | 0.617 ± 0.006 | 1.58 ± 0.07 | 1.00 |
| a struct that leaves fields out | 0.522 ± 0.011 | 0.487 ± 0.0072 | 0.468 ± 0.0083 | 4.21 ± 0.11 | 1.07 |
| the same, all written out | 0.515 ± 0.0056 | 0.48 ± 0.0066 | 0.469 ± 0.0071 | 4.21 ± 0.14 | 1.07 |

Leaving fields out costs nothing. Amy's table is read-only data in the program, as in Rust, so nothing happens at the
start.

### Filling an array, in GiB/s

| | Amy | Rust | Go | Bun | Amy / Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| 15 KiB of `u8`, any value | 91.3 | 90.8 | 2.9 | 83.3 | 0.99 |
| 15 KiB of `u32`, any value | 91.4 | 91.0 | 11.5 | 85.8 | 0.99 |
| 15 KiB of `f64`, any value | 90.7 | 90.6 | 23.1 | 84.9 | 1.00 |
| 1 MiB of `u8`, zeros | 117.8 | 103.7 | 104.2 | 103.7 | 0.88 |
| 1 MiB of `u8`, any value | 58.4 | 58.2 | 2.9 | 58.2 | 1.00 |
| 1 MiB of `u32`, zeros | 117.8 | 104.2 | 103.7 | 58.2 | 0.88 |
| 1 MiB of `u32`, any value | 69.5 | 63.2 | 11.8 | 58.2 | 0.91 |
| 1 MiB of `f64`, zeros | 122.1 | 108.5 | 104.6 | 58.2 | 0.89 |
| 1 MiB of `f64`, any value | 65.3 | 65.7 | 23.5 | 57.9 | 1.01 |

`xs.fill(value)` never allocates. Go has `clear` for zeros, and a loop for any other value.

### Between the language and C, in ns per call

| | Amy | Rust | Go | Bun | Amy / Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| calling a C function | 1.26 ± 0.02 | 1.26 ± 0.00062 | 23.9 ± 0.24 | 17.3 ± 0.19 | 1.00 |
| calling a variadic one | 2.22 ± 0.027 | 2.22 ± 0.019 | not possible | not possible | 1.00 |
| the same through a function with fixed arguments | 2.84 ± 0.02 | 2.84 ± 0.017 | 26 ± 0.26 | 11.6 ± 0.12 | 1.00 |
| C calls back | 2.08 ± 0.029 | 2.09 ± 0.021 | 39.5 ± 0.33 | 40.8 ± 0.32 | 0.99 |

C counts, adds or calls a function that does. Go and Bun change to another stack or convert each value.

### Drawing on a terminal, and keys, in ns

Half, 95 % and 99 % of the times are under these:

| | Amy | Rust | Go | Bun | Amy / Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| putting a frame together | 14,959 / 15,542 / 20,000 | 54,833 / 57,500 / 67,334 | 25,125 / 26,916 / 39,917 | 82,541 / 305,042 / 757,791 | 0.27 |
| writing it to the terminal | 133,958 / 185,417 / 239,416 | 134,375 / 198,209 / 267,750 | 138,604 / 208,917 / 270,208 | 140,333 / 209,250 / 300,916 | 1.00 |
| from a key to the answer | 19,730 / 80,583 / 225,958 | 21,834 / 90,375 / 367,000 | 20,708 / 86,584 / 679,958 | 17,875 / 49,625 / 116,333 | 0.90 |

A frame has 160 × 50 cells with colours, which is 29,501 bytes, and each language writes it with one call. Amy needs 2
allocations a frame, Rust 4. Rust formats numbers with `write!`; code of one's own for that would be faster. The
terminal is a pseudo-terminal that reads and shows nothing. For the time from a key to the answer, the order of the
four changed from one run to the next, so take them as equal.

### Waking up in time, in ns

How long it takes to ask for the time, and how much later than asked for a program wakes up: after 1, 5 and 16 ms, and
in a loop of 5 ms that works for a part of each. Half, 95 % and 99 % of the times are under these:

| | Amy | Rust | Go | Bun | Amy / Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| asking for the time | 10 / 11 / 15 | 18 / 19 / 24 | 35 / 36 / 36 | 29 / 30 / 31 | 0.54 |
| after 1 ms | 36,292 / 64,500 / 135,584 | 258,167 / 294,125 / 1,210,083 | 134,375 / 165,750 / 364,708 | 259,125 / 272,208 / 285,000 | 0.14 |
| after 5 ms | 58,167 / 2,124,292 / 4,687,417 | 1,262,354 / 2,701,458 / 6,632,291 | 652,854 / 1,996,791 / 4,560,042 | 1,265,375 / 3,283,875 / 6,746,375 | 0.05 |
| after 16 ms | 64,916 / 1,878,750 / 4,507,791 | 3,575,666 / 5,046,000 / 7,445,084 | 1,027,604 / 3,612,250 / 6,040,875 | 3,503,980 / 5,115,708 / 7,781,958 | 0.02 |
| a loop of 5 ms | 55,978 / 2,125,542 / 4,587,208 | 1,009,562 / 2,606,750 / 4,906,458 | 574,812 / 2,857,500 / 4,808,083 | 423,021 / 2,501,834 / 5,272,000 | 0.06 |

To save power, macOS lets a program wait up to a fifth longer than it asked for. Amy asks for a timer that is exempt
from that, so a game with 60 frames a second does not begin half of them 3.5 ms late. It costs three system calls
instead of one. The highest values are other programs that had the processor. On Linux, Amy waits as the others do.

### Mixing sound, in ns per block

Half, 95 % and 99 % of the times are under these:

| | Amy | Rust | Go | Bun | Amy / Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 voice, 128 frames | 83 / 84 / 125 | 42 / 84 / 84 | 375 / 417 / 500 | 375 / 1,000 / 1,083 | 1.98 |
| 1 voice, 512 frames | 292 / 292 / 375 | 250 / 250 / 292 | 1,458 / 1,542 / 1,625 | 1,375 / 1,459 / 1,583 | 1.17 |
| 8 voices, 128 frames | 292 / 334 / 375 | 250 / 292 / 292 | 1,167 / 1,250 / 1,334 | 1,583 / 1,666 / 1,750 | 1.17 |
| 8 voices, 512 frames | 1,167 / 1,209 / 1,292 | 959 / 1,042 / 1,125 | 4,500 / 4,750 / 5,125 | 5,959 / 6,291 / 6,583 | 1.22 |
| 32 voices, 128 frames | 1,083 / 1,209 / 1,375 | 917 / 1,000 / 1,375 | 3,917 / 4,375 / 8,250 | 5,708 / 6,208 / 9,709 | 1.18 |
| 32 voices, 512 frames | 4,125 / 4,416 / 4,875 | 3,500 / 4,125 / 5,250 | 15,000 / 16,084 / 19,291 | 21,833 / 24,000 / 29,416 | 1.18 |

A block of 512 frames lasts 10,666,667 ns, of which 32 voices take 4,125 in Amy. **Rust is about 18 % faster here.**
Nothing is allocated in any of them.

### Things to do at the end

A counter in C goes up when a block ends, in ns per block, and then the time from a panic to the end of the process:

| | Amy | Rust | Go | Bun | Amy / Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| a block that has nothing to do | 2.01 ± 0.031 | 2 ± 0.038 | 2.05 ± 0.039 | 3.43 ± 0.052 | 1.01 |
| one thing at its end | 14 ± 0.12 | 2.09 ± 0.044 | 2.25 ± 0.035 | 3.44 ± 0.052 | 6.71 |
| four | 55.1 ± 0.33 | 8.1 ± 0.084 | 8.23 ± 0.052 | 6.29 ± 0.11 | 6.80 |

| | Amy | Rust | Go | Bun | Amy / Rust |
| --- | ---: | ---: | ---: | ---: | ---: |
| panic to end, µs | 308 / 369 / 504 | 354 / 393 / 447 | 3,006 / 3,123 / 3,171 | 836 / 1,044 / 1,137 | 0.87 |

**Amy takes about seven times as long as Rust and Go for one `atEnd`.** Its list is what a panic and
`quit` go through, so each needs memory and a place in it. `Drop` in Rust, `defer` in Go and `finally` in JavaScript
only unwind their own thread. In a program that C calls back, Amy also takes a lock, and it is 23 ns.

The numbers above are from 23 December 2026. On 26 December, next to other programs: one `atEnd` 4.2 ns, 12 in a program with
threads, and Rust 2.1. Mixing 8 voices with 512 frames takes 750 ns, and 1,000 in Rust.

### What a feature adds to a program

| | bytes | start to end, ms | million cycles | `amy build`, ms |
| --- | ---: | ---: | ---: | ---: |
| one line | 33,832 | 2.12 ± 0.45 | 4.19 ± 0.54 | 72 ± 2 |
| all modules imported, none used | 35,224 | 2.35 ± 0.19 | 4.71 ± 0.45 | 94 ± 4 |
| `sin` | 33,864 | 2.34 ± 0.51 | 4.41 ± 0.52 | 94 ± 4 |
| `now` | 33,944 | 2.44 ± 0.47 | 4.47 ± 0.48 | 73 ± 3 |
| `atEnd` | 34,232 | 2.24 ± 0.42 | 4.30 ± 0.49 | 85 ± 5 |
| `Terminal` | 35,080 | 2.26 ± 0.40 | 4.47 ± 0.48 | 136 ± 3 |
| `Audio`, offline | 35,336 | 2.37 ± 0.33 | 4.59 ± 0.58 | 96 ± 3 |
| `Audio` | 36,056 | 4.20 ± 0.52 | 9.73 ± 0.88 | 167 ± 5 |

Imports alone change nothing that matters. `Audio` starts two milliseconds later because macOS loads its sound library.

### The compiler before and after all of this

| | before, ms | now, ms | now / before | before, million cycles | now, million cycles | now / before |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| matrix | 57.64 ± 0.40 | 57.81 ± 1.30 | 1.003 | 176.62 ± 0.67 | 176.81 ± 1.02 | 1.001 |
| sieve | 228.12 ± 3.28 | 229.15 ± 4.20 | 1.004 | 708.11 ± 2.88 | 711.21 ± 2.59 | 1.004 |
| strings | 92.69 ± 1.51 | 92.32 ± 1.30 | 0.996 | 281.32 ± 3.13 | 279.70 ± 3.38 | 0.994 |
| a program that prints one line | 2.26 ± 0.37 | 2.22 ± 0.86 | 0.982 | 4.32 ± 0.43 | 4.28 ± 0.49 | 0.991 |
| `amy run` of it, again | 8.19 ± 0.35 | 8.35 ± 0.33 | 1.019 | 20.54 ± 0.73 | 20.72 ± 0.71 | 1.009 |
| `amy build` of it | 74.40 ± 1.32 | 73.87 ± 2.75 | 0.993 | 17.12 ± 0.46 | 17.23 ± 0.63 | 1.007 |
| `amy ir` of it | 5.44 ± 0.43 | 5.40 ± 0.46 | 0.993 | 13.47 ± 0.62 | 13.66 ± 0.57 | 1.014 |
| `amy ir` of 8,000 lines | 47.03 ± 1.04 | 49.03 ± 0.96 | 1.043 | 141.85 ± 2.18 | 147.46 ± 2.12 | 1.039 |

| | before | now | now / before |
| --- | ---: | ---: | ---: |
| plain | 0.459 | 0.436 | 0.951 |
| with `\u{…}` | 0.272 | 0.266 | 0.977 |
| with `\xNN` | not possible | 0.257 |  |

The last table is the speed of the lexer alone, in GB/s. It is 5 % slower on plain texts and 2 % on those with escapes,
and the whole compiler 4 % on a file of 8,000 lines. The compiler itself went from 1,151,344 to 1,274,576 bytes, 11 %
more.

All of this was measured on commit 10fcc9d with only these features added. In this version, which also has JSON, `log`
and unions, it was not measured again.

## Running tests

`amy test` against `cargo test`, `go test`, `bun test` and `node --test`, with the same tests in each language. Every test
calculates a number and makes a text of it, and checks both.

```sh
python3 benchmarks/test/run.py          # everything, about 20 minutes; the computer should have nothing else to do
python3 benchmarks/test/run.py quick    # these tables, a little over two minutes
python3 benchmarks/test/run.py try      # writes the tests to target/try, to run and change by hand
```

A new project, in milliseconds:

| | Amy | Rust | Go | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 test | **14.5** (12–27) | 634 (521–686) | 465 (377–512) | 22.8 (17–27) | 150 (117–157) |
| 1,000 tests, 1 file | **22.7** (20–36) | 1,822 (1,761–2,065) | 756 (713–914) | 30.2 (30–62) | 270 (257–333) |
| 1,000 tests, 100 files | **23.2** (22–25) | 1,839 (1,812–1,874) | 761 (736–845) | 41.0 (40–42) | 1,314 (1,309–1,413) |
| 10,000 tests, 100 files | **54.9** (51–75) | 12,698 (11,934–12,908) | 4,235 (4,050–4,467) | 183 (172–199) | 2,086 (2,035–2,221) |
| 1,000 tests, 1 fails | **22.2** (21–24) | 1,802 (1,708–1,905) | 751 (721–825) | 30.1 (28–34) | 267 (260–272) |

Nothing changed:

| | Amy | Rust | Go | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 test | **12.6** (11–17, p95 14) | 35.0 (33–43, p95 39) | 263 (253–329, p95 320) | 18.3 (16–21, p95 21) | 125 (119–167, p95 135) |
| 1,000 tests, 1 file | **21.2** (20–30, p95 29) | 52.0 (49–84, p95 73) | 286 (273–375, p95 371) | 27.7 (26–40, p95 37) | 269 (259–368, p95 345) |
| 1,000 tests, 100 files | **23.3** (21–25, p95 25) | 50.3 (48–64, p95 59) | 300 (279–391, p95 383) | 42.1 (38–46, p95 45) | 1,322 (1,255–1,698, p95 1603) |
| 10,000 tests, 100 files | **54.7** (51–63, p95 61) | 206 (196–222, p95 221) | 515 (490–576, p95 575) | 131 (122–137, p95 135) | 2,100 (1,969–2,425, p95 2297) |
| 1,000 tests, 1 fails | **21.2** (20–22, p95 22) | 49.0 (43–55, p95 52) | 285 (270–391, p95 373) | 26.8 (25–33, p95 30) | 268 (262–284, p95 272) |

One test changed:

| | Amy | Rust | Go | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 test | **12.5** (12–20) | 372 (357–452) | 410 (395–476) | 18.2 (17–24) | 126 (118–130) |
| 1,000 tests, 1 file | **21.5** (21–25) | 972 (943–1,043) | 759 (731–916) | 31.3 (29–38) | 267 (264–325) |
| 1,000 tests, 100 files | **23.4** (22–26) | 885 (833–990) | 778 (741–859) | 41.6 (41–54) | 1,348 (1,288–1,532) |
| 10,000 tests, 100 files | **54.7** (52–58) | 4,104 (4,033–4,793) | 4,109 (3,994–4,278) | 131 (125–139) | 2,035 (1,954–2,100) |
| 1,000 tests, 1 fails | **21.7** (21–25) | 960 (902–1,037) | 763 (705–796) | 29.5 (28–34) | 268 (254–276) |

A file changed that all others use:

| | Amy | Rust | Go | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1,000 tests, 100 files | **23.8** (22–29) | 895 (856–1,014) | 629 (613–674) | 41.9 (40–50) | 1,393 (1,309–1,483) |
| 10,000 tests, 100 files | **54.4** (51–70) | 4,232 (3,944–4,319) | 4,069 (3,877–4,304) | 135 (123–153) | 2,118 (1,912–2,363) |

100,000 tests, first run and later ones:

| | Amy | Rust | Go | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: |
| 100,000 tests, 1,000 files | **387** / **389** | not done after 60 s | 44,500 / 2,723 | 1,733 / 1,148 | 21,226 / 19,033 |
| 100,000 tests, 100,000 files | **4,410** / **4,449** | – | – | not done after 60 s | not done after 60 s |

These are medians in milliseconds of 10 runs of new projects, 10 after edits and 30 without a change, with the fastest and slowest in
brackets; of 100,000 tests, 1 run and then 3. The computer was a laptop with 10 cores that other programs also used (load 9 to 17). The
tools take turns in an order that changes each round, so all had the same conditions.

Amy has the best median in every row. Bun is always second: it takes 1.3 to 1.8 times as long with up to 1,000 tests, and 2.4 to
3.3 times with 10,000. With 1 test, and with 1,000 in one file, some runs of Bun were faster than the slowest of Amy.

**How it was measured.** From starting the command to its end, with everything that a person at the terminal waits for:
finding files, checking, compiling, running and printing. Every run has to report the right number of passed and failed tests.
Before anything is measured, the seed that all tests read is changed, which has to make all of them fail in every tool,
without a change to a source file.

- Each new project has other numbers in it, so nothing compiled before fits. Compiled standard libraries are there already, as
  they are for everyone after the first day: Rust's comes with it, Go's was compiled once before.
- `cargo test` does not optimize, nor does `amy test`; Go always does.
- `go test` runs with `-count=1`, as it would otherwise repeat the last result without running anything.
- Amy, Rust and Go check types. Bun and Node remove them without looking, and find such mistakes when a line runs, if at all.
- Amy, Go and Bun ran tests one after another here. Since then, Amy runs files that only calculate next to each other if they take a while. Rust runs them on all cores, and Node a process for each file.

- Of 100,000 tests, a tool gets 60 seconds. Rust and Go were not tried with 100,000 files, as nobody would write one package that way.

**Where Amy is not the fastest.** Rust and Go keep executables. Run directly, without asking `cargo` or `go` whether they are up to
date, those need, in milliseconds:

| | Amy, with compiling | Rust | Go |
| --- | ---: | ---: | ---: |
| 1 test | 12.6 | **4.9** | 5.5 |
| 1,000 tests, 1 file | 21.2 | 32.0 | **11.6** |
| 1,000 tests, 100 files | 23.3 | 24.3 | **11.3** |
| 10,000 tests, 100 files | 54.7 | 176 | **47.0** |

Rust with `--release` compiles for longer and is no faster to run here: 5.0 s for a new project of 1,000 tests in 1 file, 4.7 s after an
edit, and 51 ms without a change.

**Memory and disk**, for 1,000 tests in 1 file and in 100, in MiB:

| | Amy | Rust | Go | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: |
| Memory, new project | 33 / 49 | 322 / 316 | 174 / 181 | **23** / **22** | 214 / 836 |
| Memory, nothing changed | 33 / 50 | 25 / 25 | 123 / 123 | **21** / **22** | 214 / 831 |
| Kept on the disk | **0** / **0** | 35 / 40 | 5 / 5 | 0.2 / 0 | **0** / **0** |
| Added by 20 edits | **0** / **0** | 79 / 119 | 104 / 104 | 3.7 / 0 | **0** / **0** |

Bun needs the least memory: it does all on one core, while Amy compiles on all of them, each with memory of its own.

Measured again after [Amy came to hold less](docs/performance.md#amy-test-holds-less-at-a-time-217), only Amy and Bun, on macOS 27, medians of 7 in turns, for 1,000 tests
in 1 file and in 100: Amy before 43 / 68, Amy now 30 / 32, Bun 31 / 31. With 10,000 tests in 100 files, Amy went from 159 to 111, and Bun needs 54. These numbers are higher than those in the table for
Bun as well, so do not compare the two.

**What Amy's time goes to.** With a single test, about 1 ms to find it and to start the process that runs it, 1.5 for reading the standard
library, 2 for checking, 2 for making machine code, and the rest for starting and ending processes. Most of that is for the standard library that
a test needs, not for the test. Every thread does it again, which is why 1,000 tests do not take much longer in one file than in 100.

## Another clang, and recorded runs

`benchmarks/clang.py` builds the same programs in other ways and compares their processor cycles: with LLVM 22.1.8 from
Homebrew in place of Apple's clang 21, with a [recorded run](README.md#faster-with-a-recorded-run), and with both. The least
of 9 runs in turns on an M1 Max. A difference below 2 % says nothing: the same program measured twice differs by as much.
What was recorded is other input than what is measured, where a program takes any: other JSON files, other texts, other
TypeScript.

| | Cycles | LLVM 22 | Recorded | Both | Size | Size, recorded |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Calling functions | 372 M | same | same | **−8.7 %** | 53 KB | 53 KB |
| Arithmetic | 424 M | same | same | same | 53 KB | 53 KB |
| Finding primes | 586 M | same | +6.4 % | +25.3 % | 52 KB | 36 KB |
| Sorting numbers | 1,171 M | same | same | same | 53 KB | 52 KB |
| Multiplying matrices | 142 M | same | +10.9 % | same | 52 KB | 52 KB |
| Building texts | 116 M | same | **−27.8 %** | **−27.4 %** | 52 KB | 52 KB |
| Printing lines | 100 M | same | **−2.7 %** | **−3.5 %** | 34 KB | 34 KB |
| Searching and replacing | 188 M | same | +7.9 % | same | 52 KB | 52 KB |
| Counting words | 60 M | +15.2 % | **−2.2 %** | +14.5 % | 34 KB | 34 KB |
| Reading `twitter` | 152 M | **−5.7 %** | +8.6 % | +6.4 % | 491 KB | 725 KB |
| Writing `twitter` | 64 M | same | **−5.9 %** | **−6.2 %** | 491 KB | 725 KB |
| Reading `citm_catalog` | 236 M | same | **−3.5 %** | **−4.3 %** | 167 KB | 217 KB |
| Writing `citm_catalog` | 90 M | same | same | same | 167 KB | 217 KB |
| Reading `canada` | 306 M | same | **−9.1 %** | **−3.7 %** | 119 KB | 103 KB |
| Writing `canada` | 234 M | same | **−8.5 %** | **−8.5 %** | 119 KB | 103 KB |
| Formatting `twitter-irregular` | 152 M | same | **−15.6 %** | **−13.9 %** | 155 KB | 154 KB |
| Formatting `twitter-irregular`, 80 columns | 681 M | same | same | same | 155 KB | 154 KB |
| Formatting `github_events` | 107 M | same | **−15.0 %** | **−14.5 %** | 155 KB | 154 KB |
| Formatting `github_events`, 80 columns | 167 M | same | **−28.8 %** | **−27.4 %** | 155 KB | 154 KB |
| Formatting `instruments` | 165 M | **−2.4 %** | **−17.0 %** | **−16.6 %** | 155 KB | 154 KB |
| Formatting `instruments`, 80 columns | 192 M | same | **−15.1 %** | **−14.9 %** | 155 KB | 154 KB |
| Formatting `gsoc-2018` | 100 M | same | **−5.2 %** | **−6.0 %** | 155 KB | 154 KB |
| Formatting `gsoc-2018`, 80 columns | 108 M | +2.5 % | **−2.9 %** | **−4.2 %** | 155 KB | 154 KB |
| Formatting `numbers` | 235 M | same | **−11.5 %** | **−12.3 %** | 155 KB | 154 KB |
| Formatting `numbers`, 80 columns | 631 M | same | same | **−2.3 %** | 155 KB | 154 KB |
| Formatting `random` | 218 M | **−2.3 %** | **−9.9 %** | **−10.7 %** | 155 KB | 154 KB |
| Formatting `random`, 80 columns | 334 M | same | **−20.8 %** | **−18.1 %** | 155 KB | 154 KB |
| Finding calls in TypeScript | 1,449 M | same | **−7.1 %** | **−7.4 %** | 317 KB | 335 KB |
| Sorting on all cores | 3,005 M | same | same | same | 72 KB | 55 KB |

**Which clang.** Apple's, for now. On average both need the same, and counting words takes longer with LLVM 22. Before the
last change of Amy, LLVM 22 read JSON up to 8 % faster. That was its optimizer, not how it makes machine code: with Apple's
optimizer and the code generator of LLVM 22, the gain was gone. Amy now tells LLVM that errors in JSON are rare, and Apple's
clang gains 6 % from that. `AMY_CLANG` chooses another clang.

**Recorded runs** save 6.7 % on average and need the same memory. Formatting JSON gains most, up to a quarter. Finding primes,
multiplying matrices, searching texts and reading `twitter` get slower. They are worth a try for programs that decide much,
such as a parser, and not for a single loop that calculates. So they stay something to ask for: `amy record`, then
`amy build --recorded`. No other number on this page uses them.

**Why `numbers` had become slower.** At first, recordings made formatting that file 24 % slower, and LLVM 22 made it 34 %
slower. `amy profile run --collect branches` showed why: 173 instead of 110 million wrong guesses, four of five at one line.
It asks whether a number is an integer or a decimal, and those alternate there without any order. LLVM had made two branches
of that. Now the line calculates, which saves 24 % of the cycles with Apple's clang and 43 % with LLVM 22.

**Hints in the library.** The ten branches of `std/` that run most and nearly always go the same way got a hint for LLVM. On
input that was not recorded, nothing became faster, and searching texts took 20 % longer, so none was kept. What did help is
a word on the two functions that make the errors of JSON: LLVM then keeps the ways to them apart. Reading `twitter` and
`citm_catalog` needs 6 % fewer cycles, `canada` 1 %. Programs that read no JSON are the same as before. The one with all
types of `twitter` grows from 453 to 503 KB, and building it takes a sixth longer.

## Not measured yet

Folders and many small files, for which `benchmarks/tree/run.py` is a start; several threads on Linux with nothing else to do;
other processors than Apple's; how a game looks in a real terminal and how late a real loudspeaker is.
