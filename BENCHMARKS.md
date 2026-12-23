# Benchmarks

`benchmarks/run.sh` measures nine programs, `benchmarks/start/run.py` how long a program takes to start,
`benchmarks/http/run.py` web servers, `benchmarks/json/run.py` reading and writing JSON, and `benchmarks/calls/run.py` a
[larger program](examples/calls/README.md). The first two use the languages whose compilers they find. Raw results are in [`benchmarks/results`](benchmarks/results);
`benchmarks/report.html` shows them all in one page that can be opened without a server.

## Rules

- The same algorithm in every language, written the way it normally would be there. Where an expert would write it
  differently in Rust and that helps, there is a second version, "tuned by hand".
- Nothing is timed until all programs have printed the same result.
- Release builds: Amy and C++ with `-O3`, Rust with `opt-level=3` and `panic=abort`, Swift with `-O`, Zig
  both as `ReleaseFast` and as `ReleaseSafe`, the others with their defaults.
- The start of the JavaScript engines and the Java machine is included, since a user waits for it too.
- Every benchmark that was written is listed, including those Amy loses.

**Not every language does the same checks.** Amy, Rust, Go, Java and JavaScript check array bounds and let
integers wrap around (JavaScript where the program asks for it). Swift and checked Zig stop at integer
overflow as well. C++ and unchecked Zig check nothing.

**One person's translations.** The authors of Amy wrote all programs, and know Amy best. If one of them can
be written better in your language, please open an issue.

## Nine programs

```
2026-12-23
Darwin 27.0.0 arm64
Apple M1 Max
amy d5b5d03, Apple clang version 21.0.0 (clang-2100.3.34.2)
rustc 1.100.0 (0ef1bc386 2026-11-09)
zig 0.17.1
go version go1.26.4 darwin/arm64
Apple Swift version 6.4 (swiftlang-6.4.0.34.1 clang-2100.3.34.1)
Mojo 1.3.0 (421b1046)
openjdk 21.0.12.1 2026-08-18
bun 1.5.0
node v26.10.0
load averages: 5.87 6.61 13.71
strings: measured again with amy 61ce30b, load averages: 14.46 19.61 23.42
```

### Processor cycles, in millions

| | fib | collatz | sieve | sort | matrix | strings | lines | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **373** | **426** | 705 | 1215 | 176 | 921 | **118** | **453** | 179 |
| Rust | 374 | **426** | **694** | **1192** | 1680 | 702 | 3295 | 764 | 516 |
| Rust, tuned by hand | – | – | – | – | **142** | 390 | 228 | – | **139** |
| C++ | **373** | 427 | 829 | 1210 | 144 | 540 | 1602 | 715 | 535 |
| Zig, unchecked | 384 | 427 | 747 | 1201 | 1376 | 575 | 126 | 2090 | 522 |
| Zig, checked | 485 | 590 | 857 | 1275 | 1910 | 737 | 187 | 1327 | 558 |
| Go | 424 | 614 | 753 | 1351 | 2224 | 1149 | 3310 | 785 | 688 |
| Swift | 485 | 589 | 932 | 1321 | 3320 | 943 | 2196 | – | 672 |
| Mojo | 404 | 1138 | 755 | 1292 | 1927 | **366** | 3142 | 523 | 403 |
| Java | 435 | 779 | 951 | 1551 | 820 | 1704 | 5849 | 1861 | 888 |
| JavaScript, Bun | 663 | 1564 | 949 | 2294 | 1280 | 1423 | 3893 | 721 | 833 |
| JavaScript, Node | 1302 | 6451 | 1209 | 2604 | 1482 | 2900 | 5725 | 1397 | 991 |

### Fastest time, in milliseconds

| | fib | collatz | sieve | sort | matrix | strings | lines | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **121** | 140 | 228 | 396 | 57 | 310 | **40** | **149** | 59 |
| Rust | **121** | **139** | **224** | **392** | 539 | 236 | 1134 | 248 | 168 |
| Rust, tuned by hand | – | – | – | – | **50** | 133 | 76 | – | **46** |
| C++ | **121** | 140 | 270 | 393 | 52 | 185 | 516 | 240 | 174 |
| Zig, unchecked | 124 | 140 | 243 | **392** | 448 | 192 | 43 | 674 | 168 |
| Zig, checked | 158 | 196 | 279 | 411 | 633 | 256 | 63 | 433 | 180 |
| Go | 137 | 201 | 242 | 421 | 734 | 274 | 1116 | 249 | 222 |
| Swift | 157 | 192 | 301 | 435 | 1065 | 307 | 708 | – | 220 |
| Mojo | 130 | 370 | 243 | 426 | 638 | **120** | 1038 | 174 | 135 |
| Java | 143 | 258 | 309 | 495 | 342 | 234 | 1776 | 352 | 279 |
| JavaScript, Bun | 214 | 506 | 305 | 734 | 414 | 320 | 1342 | 196 | 241 |
| JavaScript, Node | 425 | 2099 | 383 | 836 | 486 | 718 | 1894 | 408 | 317 |

### Peak memory, in MiB

| | fib | collatz | sieve | sort | matrix | strings | lines | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **1.6** | **1.6** | **6.4** | **41.9** | **4.8** | 246.7 | 1.8 | 297.1 | **97.0** |
| Rust | 1.8 | 1.8 | 6.6 | 42.1 | 4.9 | 118.1 | 1.8 | 295.8 | 97.2 |
| Rust, tuned by hand | – | – | – | – | 4.9 | 116.5 | 1.8 | – | 97.2 |
| C++ | **1.6** | **1.6** | **6.4** | 103.9 | 4.9 | 166.5 | **1.6** | 443.2 | **97.0** |
| Zig, unchecked | 1.8 | 1.8 | 6.5 | 69.1 | 4.9 | **110.2** | 1.8 | **289.8** | 97.2 |
| Zig, checked | 2.0 | 2.0 | 6.6 | 86.0 | 5.0 | 128.3 | 1.9 | 308.0 | 97.4 |
| Go | 4.3 | 4.4 | 20.4 | 103.2 | 7.6 | 220.0 | 11.0 | 292.0 | 100.6 |
| Swift | 2.0 | 2.0 | 6.8 | 88.3 | 6.3 | 206.3 | 2.0 | – | 196.6 |
| Mojo | 12.3 | 12.3 | 17.1 | 114.6 | 15.6 | 177.2 | 12.3 | 396.8 | 396.4 |
| Java | 40.3 | 40.5 | 136.9 | 171.2 | 44.9 | 289.9 | 152.6 | 440.2 | 236.0 |
| JavaScript, Bun | 19.1 | 20.8 | 37.1 | 82.2 | 32.8 | 616.1 | 43.7 | 313.8 | 116.0 |
| JavaScript, Node | 54.6 | 55.5 | 128.7 | 180.1 | 63.3 | 560.3 | 124.5 | 419.3 | 154.1 |

The computer was in use, so times vary: compare the cycles. Between two runs on the same day, those of Amy and Bun differed
by at most 4 %.

`strings` was measured again in all languages after Amy had become slower there. With the same version, the cycles of Amy
in the other programs were between 6 % fewer and 3 % more than in these tables.

Over all nine programs, as a geometric mean, Rust needs 2.14 times the cycles of Amy, C++ 1.49, Mojo 2.15, Go 2.62, Bun
3.29 and Node 5.46. **That is not a general ranking.** `matrix` and `lines` were added when they could be improved;
without them, Rust needs 1.20 times the cycles, C++ 1.18 and Bun 2.12. With the four programs tuned by hand, Rust needs
0.98 times the cycles over all nine, and is faster than Amy in `matrix`, `strings` and `wc`. In `fib`, `collatz`, `sieve`
and `sort`, Amy, Rust and C++ are close to each other, because LLVM compiles all three.

## What explains the differences

**`fib` and `collatz`: equal to Rust and C++.** LLVM gets practically the same code from all of them. Swift
and checked Zig also test for overflow. Why Mojo is slow in `collatz` has not been examined.

**`sort`: 2 % more cycles than Rust.** Not explained yet.

**`sieve`: 1 to 2 % more than Rust, after a correction.** LLVM ran several rounds of the inner loop at a time, and
for that computed the number of rounds before each start. Most starts run few rounds or none, so the
preparation cost more than it saved: 855 million cycles. An earlier version of this page blamed LLVM's loop
unrolling and said that every way to stop it makes other loops slower. It is a step of the vectoriser, and
it has a setting of its own. With it, `sieve` takes 708 million cycles; of ten small loops written to look
for a price, the worst took 3 % longer.

**`matrix`: a tenth of the cycles of Rust, with the same loops and the same checks.** The inner loop is
`c[i][j] += a[i][k] * b[k][j]`. Rust reads the address and the length of all three rows again in every round,
since LLVM cannot rule out that writing a number changed them, and so it cannot handle several numbers at once.
Amy tells LLVM that numbers and lengths are stored in different places, and runs the first round separately,
after which everything about the rows is known. Before that, it needed 1,900 million cycles. Both parts are
necessary: 1,680 with only the first, 1,000 with only the second.

This is about code as it is usually written. If the rows are looked up before the inner loop, with `zip`, Rust needs
142 million cycles and is faster than Amy. C++ does not check bounds, and needs 144.

**`strings`: 31 % more cycles than Rust, and more than twice those of Mojo.** It took 274 million cycles, fewer than any
other language, when a text started with room for 16 bytes and most of them allocated once. Since `14a6379`, writing a
number of two digits or more first makes room for 24 bytes. So a text of 8 to 16 bytes with two numbers in it ends up
with room for 64: it allocates three times instead of once, and takes twice the memory. That is not fixed yet. Almost
half of what Rust needs is `write!`, which goes through general formatting code; with the digits written by hand, it
needs 390.

**`lines`: 28 times faster than `println!` in Rust.** `println!` calls the system for every line, also when it writes to a
file or another program. Amy collects lines unless a terminal shows them, as C does. Rust needs 228 million cycles with
a `BufWriter`. Why C++ needs 1,602 has not been examined.

**`text`: 41 % fewer cycles than Rust, 37 % fewer than C++.** Amy searches 64 places at once, Rust's standard library one
at a time. Rust programs that need more use the crate `memchr`, where the idea is from, and it is faster than
Amy: counting a word in 100 MB takes 22 million cycles with it, 37 in Amy and 155 with Rust's standard
library, not counting the 43 for reading the file. Zig is slower without its checks than with them; that
was the same in two separate runs and is not explained. Swift is missing because its strings compare
Unicode characters, not bytes. That is different work and took 27 billion cycles.

**`wc`: a third of the cycles of Rust or C++.** The loop remembers whether it is inside a word. Amy keeps that
as one bit, which LLVM recognises, and so it handles 16 bytes at a time. Rust and C++ store a `bool` as a
byte, and there LLVM gives up. This lead is easy to lose: with the same number instead of a `bool`,
Rust needs 139 million cycles and is faster than Amy.

**Memory.** Bun's higher use is its engine, about 19 MB before the program does anything, and in `strings` a
larger object for every string.

**Bun 1.5.0 against 1.4.5.** Run in turn on the same day, 1.5.0 needs 1 to 29 % less memory in all eight programs.
The cycles are the same within 3 %. Starting a program that prints one line takes 32 million cycles instead of 22,
and 12.7 ms instead of 10.8 at best.

## Cold start

`benchmarks/start/run.py`: a program that prints one line, started 200 times in each language in turn, from
starting the process to its end. 99 of 100 starts were at least as fast as the P99.

| Language | Median | P99 | Program |
| --- | ---: | ---: | ---: |
| C++ | 3.3 ms | 6.9 ms | 33 KiB |
| Amy | 3.4 ms | 7.1 ms | 33 KiB |
| Swift | 3.4 ms | 6.4 ms | 49 KiB |
| Rust | 3.6 ms | 6.7 ms | 460 KiB |
| Zig | 3.8 ms | 10.4 ms | 387 KiB |
| Go | 4.3 ms | 9.7 ms | 2,434 KiB |
| Amy, `amy run` | 8.3 ms | 16.4 ms | – |
| Mojo | 10.9 ms | 19.6 ms | 35 KiB |
| Bun | 13.6 ms | 23.5 ms | – |
| Deno | 17.4 ms | 35.4 ms | – |
| Java | 35.5 ms | 55.2 ms | – |
| Node | 36.0 ms | 45.5 ms | – |

The native languages differ by less than the measurement does. Almost all of their time is macOS starting a
process. The first start of a *new* file takes 65 to 110 ms in all of them, because macOS checks it first.

**`amy run` starts from source, like Bun, and a little faster**, as long as the source has not changed. It keeps
the programs it builds. Checking the source and finding the program takes about 5 ms more than starting the
program itself. After a change, this program takes about 50 ms, most of it in clang. On Macs with Apple's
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
| Amy | 2.62 | 2.15 | **3.71** |
| simdjson (C++) | **1.80** | **1.31** | 6.39 |
| sonic-rs (Rust) | 2.40 | 2.11 | 5.37 |
| serde_json (Rust) | 2.81 | 2.49 | 8.03 |
| sonic (Go) | 3.66 | 2.89 | 9.20 |
| Go | 22.56 | 22.34 | 34.94 |
| Zig | 7.01 | 4.38 | 10.01 |
| Bun | 2.72 | 2.50 | 4.81 |
| Node | 4.68 | 3.55 | 8.06 |

These files are indented, so up to 71 % of them are spaces, and a library that skips those quickly looks good. Programs
send each other JSON without spaces. The same files without them:

| Reading, without spaces | twitter | citm_catalog | canada |
| --- | ---: | ---: | ---: |
| Amy | 2.60 | **2.73** | **3.74** |
| simdjson (C++) | **2.29** | 3.55 | 6.39 |
| sonic-rs (Rust) | 2.57 | 5.27 | 5.38 |
| serde_json (Rust) | 3.28 | 4.94 | 8.03 |
| sonic (Go) | 4.30 | 7.62 | 9.10 |
| Go | 24.32 | 38.64 | 35.03 |
| Zig | 8.83 | 10.80 | 9.97 |
| Bun | 3.05 | 4.53 | 4.92 |
| Node | 5.60 | 8.21 | 8.04 |

| Writing | twitter | citm_catalog | canada |
| --- | ---: | ---: | ---: |
| Amy | 1.57 | **1.02** | 3.44 |
| sonic-rs (Rust) | **1.14** | 2.07 | 2.78 |
| serde_json (Rust) | 1.97 | 2.30 | **2.72** |
| sonic (Go) | 5.82 | 10.06 | 14.58 |
| Go | 4.27 | 5.52 | 11.06 |
| Zig | 3.81 | 3.54 | 4.76 |
| Bun | 1.46 | 9.04 | 3.05 |
| Node | 4.04 | 9.25 | 4.46 |

**Where Amy is ahead.** Objects: the reader of a type compares the text with the name of the field that should come next,
all at once, instead of reading a name and looking it up. Numbers: eight digits are read at a time, and turned into an
`f64` with one wide multiplication.

**Where it is behind.** simdjson first finds all quotes, brackets and commas of the whole text with vector instructions,
64 bytes at a time. That pays off where there is much to skip. When writing, Amy still loses to the best Rust library
on texts and numbers.

**Memory.** While reading, Amy has a copy of the text, so it needs up to 3.2 MiB more than `serde_json`: 8.0 instead of
4.8 MiB for `citm_catalog`. Bun needs 46 MiB and Node 67.

**Not the same rules.** Amy accepts comments and a comma after the last item, the others here do not. `simdjson`, `sonic`
and `sonic-rs` were set up for speed as their documentation says.

## Not measured yet

Hash maps and sorting functions in all languages; many small objects; several threads;
other processors than Apple's.
