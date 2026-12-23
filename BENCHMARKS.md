# Benchmarks

`benchmarks/run.sh` measures eight programs, `benchmarks/start/run.py` how long a program takes to start,
and `benchmarks/http/run.py` web servers. The first two use the languages whose compilers they find. Raw
results are in [`benchmarks/results`](benchmarks/results).

## Rules

- The same algorithm in every language, written the way it normally would be there.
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

## Eight programs

```
2026-12-23
Darwin 27.0.0 arm64
Apple M1 Max
amy cdb7460, Apple clang version 21.0.0 (clang-2100.3.34.2)
rustc 1.100.0 (0ef1bc386 2026-11-09)
zig 0.17.1
go version go1.26.4 darwin/arm64
Apple Swift version 6.4 (swiftlang-6.4.0.34.1 clang-2100.3.34.1)
Mojo 1.3.0 (421b1046)
openjdk 21.0.12.1 2026-08-18
bun 1.5.0
node v26.10.0
load averages: 61.59 94.34 79.58
```

### Processor cycles, in millions

| | fib | collatz | sieve | sort | matrix | strings | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **373** | **426** | 703 | 1207 | 176 | 446 | **434** | **171** |
| Rust | 374 | 427 | **694** | **1181** | 1694 | 684 | 736 | 511 |
| C++ | **373** | 428 | 831 | 1204 | **143** | 527 | 680 | 522 |
| Zig, unchecked | 384 | 427 | 744 | 1194 | 1381 | 540 | 2041 | 518 |
| Zig, checked | 486 | 585 | 859 | 1273 | 1905 | 682 | 1330 | 552 |
| Go | 427 | 616 | 760 | 1347 | 2242 | 1220 | 771 | 684 |
| Swift | 485 | 592 | 930 | 1311 | 3330 | 919 | – | 658 |
| Mojo | 405 | 1137 | 758 | 1287 | 1933 | **353** | 490 | 370 |
| Java | 451 | 787 | 952 | 1568 | 819 | 1620 | 1736 | 892 |
| JavaScript, Bun | 665 | 1572 | 972 | 2273 | 1287 | 1295 | 711 | 822 |
| JavaScript, Node | 1299 | 6423 | 1209 | 2588 | 1488 | 2727 | 1350 | 1003 |

### Fastest time, in milliseconds

| | fib | collatz | sieve | sort | matrix | strings | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **122** | **138** | **230** | 389 | 58 | 152 | **168** | **68** |
| Rust | **122** | 142 | **230** | **382** | 557 | 280 | 274 | 203 |
| C++ | 123 | 179 | 268 | 393 | **48** | 196 | 256 | 196 |
| Zig, unchecked | 126 | 226 | 253 | 388 | 456 | 196 | 792 | 199 |
| Zig, checked | 160 | 266 | 284 | 405 | 624 | 299 | 602 | 208 |
| Go | 141 | 278 | 257 | 411 | 819 | 500 | 255 | 293 |
| Swift | 159 | 252 | 348 | 423 | 1147 | 669 | – | 277 |
| Mojo | 131 | 443 | 287 | 420 | 651 | **130** | 196 | 191 |
| Java | 160 | 305 | 339 | 587 | 306 | 393 | 417 | 388 |
| JavaScript, Bun | 221 | 564 | 312 | 730 | 434 | 440 | 216 | 804 |
| JavaScript, Node | 418 | 2268 | 420 | 829 | 488 | 1290 | 622 | 766 |

### Peak memory, in MiB

| | fib | collatz | sieve | sort | matrix | strings | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **1.6** | **1.6** | **6.4** | **41.9** | **4.8** | 117.9 | 297.1 | **97.0** |
| Rust | 1.8 | 1.8 | 6.6 | 42.1 | 4.9 | 118.1 | 295.7 | 97.2 |
| C++ | **1.6** | **1.6** | **6.4** | 103.9 | 4.9 | 166.4 | 443.2 | **97.0** |
| Zig, unchecked | 1.8 | 1.8 | 6.5 | 69.1 | 4.9 | **110.2** | **289.8** | 97.2 |
| Zig, checked | 2.0 | 2.0 | 6.6 | 86.0 | 5.0 | 128.3 | 307.9 | 97.4 |
| Go | 4.5 | 4.5 | 20.4 | 103.4 | 7.6 | 227.5 | 291.8 | 100.6 |
| Swift | 2.0 | 2.0 | 6.9 | 88.3 | 6.3 | 206.3 | – | 196.7 |
| Mojo | 12.3 | 12.3 | 17.1 | 114.7 | 15.6 | 177.2 | 396.9 | 396.4 |
| Java | 40.3 | 40.5 | 136.9 | 171.7 | 44.9 | 290.0 | 440.1 | 236.1 |
| JavaScript, Bun | 19.2 | 20.8 | 37.1 | 82.2 | 32.9 | 608.4 | 314.0 | 116.1 |
| JavaScript, Node | 54.6 | 55.3 | 128.9 | 196.7 | 62.4 | 559.1 | 419.5 | 153.5 |

The computer had up to ten times more work than it has cores, so times are too high and vary a lot: compare the
cycles. Between two runs on the same day, those of Amy and Bun differed by at most 4 %. `sort` and `strings` were
measured again with eight runs, after other programs had disturbed the first ones.

Over all eight programs, as a geometric mean, Rust needs 1.71 times the cycles of Amy, C++ 1.24, Mojo 1.70,
Go 2.17, Bun 2.71 and Node 4.55. **That is not a general ranking.** Without `matrix`, which was added when it
could be improved, Rust needs 1.33 times the cycles and C++ 1.31. In `fib`, `collatz`, `sieve` and `sort`, Amy, Rust
and C++ are close to each other, because LLVM compiles all three. The rest of the lead comes from three programs
about text: from the library in two of them, and in `wc` from one loop.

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
145 million cycles and is faster than Amy. C++ does not check bounds, and needs 142.

**`strings`: Mojo needs 21 % fewer cycles than Amy.** The cause is not known. It keeps short strings inside the
string value, without allocating memory, but judging by its peak memory so does C++, which is slower than
Amy here.

About half of the difference to Rust is Rust's `write!`, which
goes through its general formatting code. With digits written by hand, Rust needs 567 million cycles
instead of 678, against 442 for Amy in the same run. The rest is not explained yet.

**`text`: 41 % fewer cycles than Rust, 36 % fewer than C++.** Amy searches 64 places at once, Rust's standard library one at a
time. Rust programs that need more use the crate `memchr`, where the idea is from, and it is faster than
Amy: counting a word in 100 MB takes 22 million cycles with it, 37 in Amy and 155 with Rust's standard
library, not counting the 43 for reading the file. Zig is slower without its checks than with them; that
was the same in two separate runs and is not explained. Swift is missing because its strings compare
Unicode characters, not bytes. That is different work and took 27 billion cycles.

**`wc`: a third of the cycles of Rust or C++.** The loop remembers whether it is inside a word. Amy keeps that
as one bit, which LLVM recognises, and so it handles 16 bytes at a time. Rust and C++ store a `bool` as a
byte, and there LLVM gives up. This lead is easy to lose: with the counters in local variables instead of a
struct, C++ needs 200 million cycles.

**Memory.** Bun's higher use is its engine, about 19 MB before the program does anything, and in `strings` a
larger object for every string.

**Bun 1.5.0 against 1.4.5.** Run in turn on the same day, 1.5.0 needs 1 to 29 % less memory in all eight programs.
The cycles are the same within 3 %. Starting a program that prints one line takes 32 million cycles instead of 22,
and 12.7 ms instead of 10.8 at best.

## Cold start

`benchmarks/start/run.py`: a program that prints one line, started 40 times in each language in turn, from
starting the process to its end.

| Language | Median | Fastest | Program |
| --- | ---: | ---: | ---: |
| Rust | 7.7 ms | 4.5 ms | 460 KiB |
| Swift | 8.0 ms | 4.6 ms | 49 KiB |
| Amy | 7.3 ms | 4.7 ms | 33 KiB |
| C++ | 6.8 ms | 4.9 ms | 33 KiB |
| Zig | 8.6 ms | 5.0 ms | 387 KiB |
| Go | 9.4 ms | 5.2 ms | 2,434 KiB |
| Amy, `amy run` | 17.4 ms | 10.8 ms | – |
| Bun | 24.7 ms | 18.6 ms | – |
| Deno | 39.3 ms | 22.0 ms | – |
| Node | 74.8 ms | 47.8 ms | – |
| Java | 99.6 ms | 60.2 ms | – |

The native languages differ by less than the measurement does. Almost all of their time is macOS starting a
process. The first start of a *new* file takes 65 to 110 ms in all of them, because macOS checks it first.

**`amy run` starts from source, like Bun, and a little faster**, as long as the source has not changed. It keeps
the programs it builds. Checking the source and finding the program takes about 5 ms more than starting the
program itself. After a change, this program takes about 240 ms, which is much slower than Bun: Amy needs
5 ms of it, clang 32, linking 54 and macOS's check of the new file 61. `go run` takes 70 ms if nothing
changed.

## Web servers

`benchmarks/http/run.py`: 64 connections kept open, one request at a time on each, five rounds of one second
after a round to warm up. Every server uses one thread and gives the same answers with the same headers.
The load comes from the same busy computer, so the cycles per request are the more reliable number. The
last column is the time from starting the server to its first answer, the median of 15 starts.

| Server | Cycles per request | With 1,000 idle connections | Requests per second, median | Best | Memory | First answer after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Amy | 34,041 | 33,436 | 40,112 | 55,104 | 1.7 MiB | 4.8 ms |
| Rust, hyper | 39,561 | 38,366 | 23,536 | 33,920 | 3.5 MiB | 5.0 ms |
| Bun | 43,585 | 40,973 | 19,696 | 26,336 | 28.3 MiB | 17.9 ms |
| Elysia on Bun | 43,470 | 42,870 | 23,328 | 33,472 | 47.6 MiB | 51.7 ms |
| Hono on Bun | 43,719 | 44,957 | 22,208 | 37,360 | 40.5 MiB | 22.9 ms |
| Node | 67,910 | 62,997 | 20,112 | 20,928 | 89.3 MiB | 62.5 ms |

**Amy needs somewhat fewer cycles than `hyper`.** It was 4 % fewer, 7 % more and 8 % fewer in three runs while Amy
still waited with `poll`, and 12 to 20 % fewer in three runs since. An earlier version of this page said `hyper` needs 17 % less processor time.
That was one run, compared by time instead of cycles.

**About 95 % of a request is macOS**, sending, receiving and waiting. A server's own code cannot change that
part, so all servers are close. Amy's own code takes about 1,500 cycles per request, `hyper`'s 3,600 and Bun's
5,500.

**Idle connections cost little since Amy waits with `kqueue`, or `epoll` on Linux.** An earlier version used `poll`,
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

## Not measured yet

Hash maps, sorting functions and JSON, which Amy does not have; many small objects; several threads; many
small files; other processors than Apple's.
