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
amy 7bab5e7, Apple clang version 21.0.0 (clang-2100.3.34.2)
rustc 1.100.0 (0ef1bc386 2026-11-09)
zig 0.17.1
go version go1.26.4 darwin/arm64
Apple Swift version 6.4 (swiftlang-6.4.0.34.1 clang-2100.3.34.1)
Mojo 1.3.0 (421b1046)
openjdk 21.0.12.1 2026-08-18
bun 1.4.5
node v26.10.0
load averages: 21.39 25.24 27.79
```

### Processor cycles, in millions

| | fib | collatz | sieve | sort | matrix | strings | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **373** | 426 | 708 | 1213 | 177 | 444 | **433** | **181** |
| Rust | 374 | **425** | **697** | **1183** | 1683 | 676 | 745 | 517 |
| C++ | **373** | **425** | 833 | 1207 | **142** | 519 | 711 | 541 |
| Zig, unchecked | 385 | 426 | 748 | 1194 | 1376 | 536 | 2040 | 529 |
| Zig, checked | 484 | 586 | 857 | 1276 | 1902 | 675 | 1381 | 555 |
| Go | 428 | 612 | 760 | 1338 | 2219 | 1109 | 825 | 683 |
| Swift | 485 | 587 | 930 | 1309 | 3316 | 903 | – | 673 |
| Mojo | 403 | 1137 | 757 | 1282 | 1922 | **345** | 548 | 394 |
| Java | 456 | 775 | 955 | 1582 | 814 | 1652 | 1888 | 873 |
| JavaScript, Bun | 660 | 1537 | 962 | 2274 | 1244 | 1426 | 690 | 819 |
| JavaScript, Node | 1302 | 6437 | 1211 | 2589 | 1466 | 2628 | 1393 | 1005 |

### Fastest time, in milliseconds

| | fib | collatz | sieve | sort | matrix | strings | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | 123 | 142 | 231 | 401 | 60 | 146 | **142** | **62** |
| Rust | 123 | **141** | **226** | 399 | 559 | 220 | 329 | 167 |
| C++ | **122** | **141** | 277 | 394 | **48** | 171 | 352 | 174 |
| Zig, unchecked | 129 | 144 | 246 | **392** | 460 | 175 | 661 | 174 |
| Zig, checked | 162 | 194 | 279 | 418 | 636 | 218 | 2206 | 177 |
| Go | 147 | 197 | 249 | 419 | 733 | 261 | 1369 | 218 |
| Swift | 161 | 190 | 302 | 431 | 1085 | 294 | – | 219 |
| Mojo | 136 | 366 | 244 | 422 | 628 | **113** | 346 | 130 |
| Java | 172 | 253 | 307 | 523 | 265 | 214 | 555 | 271 |
| JavaScript, Bun | 217 | 504 | 313 | 737 | 392 | 248 | 236 | 263 |
| JavaScript, Node | 422 | 2127 | 384 | 844 | 472 | 552 | 449 | 321 |

### Peak memory, in MiB

| | fib | collatz | sieve | sort | matrix | strings | text | wc |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Amy** | **1.6** | **1.6** | **6.4** | **41.9** | **4.8** | 117.9 | 297.0 | **97.0** |
| Rust | 1.8 | 1.8 | 6.6 | 42.1 | 4.9 | 118.1 | 295.8 | 97.2 |
| C++ | **1.6** | **1.6** | **6.4** | 103.9 | 4.9 | 166.5 | 443.2 | **97.0** |
| Zig, unchecked | 1.8 | 1.8 | 6.5 | 69.1 | 4.9 | **110.2** | **289.8** | 97.2 |
| Zig, checked | 2.0 | 2.0 | 6.6 | 86.0 | 5.0 | 128.3 | 308.0 | 97.4 |
| Go | 4.5 | 4.4 | 20.4 | 107.4 | 7.8 | 219.4 | 332.0 | 100.7 |
| Swift | 2.0 | 2.0 | 6.9 | 88.3 | 6.3 | 206.3 | – | 196.7 |
| Mojo | 12.3 | 12.3 | 17.1 | 114.6 | 15.6 | 177.2 | 397.2 | 396.4 |
| Java | 40.4 | 40.5 | 136.9 | 171.2 | 44.7 | 289.6 | 440.8 | 236.0 |
| JavaScript, Bun | 23.6 | 25.5 | 46.8 | 113.2 | 37.9 | 625.0 | 318.6 | 119.9 |
| JavaScript, Node | 54.3 | 55.2 | 128.8 | 180.5 | 62.6 | 559.4 | 419.4 | 153.6 |

The computer was in use, so times vary a lot between runs. Cycles differed by at most 3 % between two runs of
`fib`, `collatz` and `sieve`: compare those. `matrix` was measured last, with three runs, and with the change to
the compiler that it led to. The other programs need the same cycles with it, within 2 %.

Over all eight programs, as a geometric mean, Rust needs 1.70 times the cycles of Amy, C++ 1.24, Mojo 1.72,
Go 2.14, Bun 2.68 and Node 4.50. **That is not a general ranking.** Without `matrix`, which was added when it
could be improved, Rust needs 1.33 times the cycles and C++ 1.31. In `fib`, `collatz`, `sieve` and `sort`, Amy, Rust
and C++ are close to each other, because LLVM compiles all three. The rest of the lead comes from three programs
about text: from the library in two of them, and in `wc` from one loop.

## What explains the differences

**`fib` and `collatz`: equal to Rust and C++.** LLVM gets practically the same code from all of them. Swift
and checked Zig also test for overflow. Why Mojo is slow in `collatz` has not been examined.

**`sort`: 2 to 3 % more cycles than Rust.** Not explained yet.

**`sieve`: 2 % more than Rust, after a correction.** LLVM ran several rounds of the inner loop at a time, and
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

**`strings`: Mojo needs 22 % fewer cycles than Amy.** The cause is not known. It keeps short strings inside the
string value, without allocating memory, but judging by its peak memory so does C++, which is slower than
Amy here.

About half of the difference to Rust is Rust's `write!`, which
goes through its general formatting code. With digits written by hand, Rust needs 567 million cycles
instead of 678, against 442 for Amy in the same run. The rest is not explained yet.

**`text`: 40 % fewer cycles than Rust or C++.** Amy searches 64 places at once, Rust's standard library one at a
time. Rust programs that need more use the crate `memchr`, where the idea is from, and it is faster than
Amy: counting a word in 100 MB takes 22 million cycles with it, 37 in Amy and 155 with Rust's standard
library, not counting the 43 for reading the file. Zig is slower without its checks than with them; that
was the same in two separate runs and is not explained. Swift is missing because its strings compare
Unicode characters, not bytes. That is different work and took 27 billion cycles.

**`wc`: a third of the cycles of Rust or C++.** The loop remembers whether it is inside a word. Amy keeps that
as one bit, which LLVM recognises, and so it handles 16 bytes at a time. Rust and C++ store a `bool` as a
byte, and there LLVM gives up. This lead is easy to lose: with the counters in local variables instead of a
struct, C++ needs 200 million cycles.

**Memory.** Bun's higher use is its engine, about 24 MB before the program does anything, and in `strings` a
larger object for every string.

## Cold start

`benchmarks/start/run.py`: a program that prints one line, started 40 times in each language in turn, from
starting the process to its end.

| Language | Median | Fastest | Program |
| --- | ---: | ---: | ---: |
| C++ | 6.2 ms | 4.0 ms | 33 KiB |
| Swift | 6.6 ms | 4.0 ms | 49 KiB |
| Amy | 6.5 ms | 4.1 ms | 33 KiB |
| Rust | 6.2 ms | 4.3 ms | 460 KiB |
| Zig | 6.9 ms | 4.5 ms | 387 KiB |
| Go | 7.9 ms | 4.9 ms | 2,434 KiB |
| Amy, `amy run` | 14.5 ms | 9.4 ms | – |
| Bun | 17.1 ms | 11.4 ms | – |
| Mojo | 16.7 ms | 12.2 ms | 35 KiB |
| Deno | 25.6 ms | 20.3 ms | – |
| Node | 50.0 ms | 38.9 ms | – |
| Java | 71.2 ms | 39.6 ms | – |

The native languages differ by less than the measurement does. Almost all of their time is macOS starting a
process. The first start of a *new* file takes 65 to 110 ms in all of them, because macOS checks it first.

**`amy run` starts from source, like Bun, and a little faster**, as long as the source has not changed. It keeps
the programs it builds. Checking the source and finding the program takes about 5 ms more than starting the
program itself. After a change, this program takes about 240 ms, which is much slower than Bun: Amy needs
5 ms of it, clang 32, linking 54 and macOS's check of the new file 61. `go run` takes 70 ms if nothing
changed.

## Web servers

`benchmarks/http/run.py`: 64 connections kept open, one request at a time on each, six rounds of one second
after a round to warm up. Every server uses one thread and gives the same answers with the same headers.
The load comes from the same busy computer, so the cycles per request are the more reliable number. The
last column is the time from starting the server to its first answer, the median of 15 starts.

| Server | Cycles per request | Requests per second, median | Best | Memory | First answer after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Amy | 36,061 | 57,800 | 77,008 | 1.7 MiB | 4.3 ms |
| Rust, hyper | 39,157 | 59,656 | 81,392 | 3.6 MiB | 4.4 ms |
| Bun | 43,753 | 56,464 | 69,328 | 44.0 MiB | 12.0 ms |
| Elysia on Bun | 45,278 | 55,768 | 73,568 | 54.1 MiB | 42.3 ms |
| Hono on Bun | 46,786 | 52,808 | 68,096 | 45.5 MiB | 16.7 ms |
| Node | 64,314 | 38,376 | 54,800 | 89.3 MiB | 57.4 ms |

**Amy and `hyper` are equal within what can be measured here.** In three runs, Amy needed 4 % fewer, 7 % more and
8 % fewer cycles than `hyper`. An earlier version of this page said `hyper` needs 17 % less processor time.
That was one run, compared by time instead of cycles.

**About 95 % of a request is macOS**, sending, receiving and waiting. A server's own code cannot change that
part, so all servers are close. Amy's own code takes about 1,500 cycles per request, `hyper`'s 3,600 and Bun's
5,500.

**Idle connections cost little since Amy waits with `kqueue`, or `epoll` on Linux.** The table is from before that
change, when it used `poll`, which looks at every connection each time. Both versions side by side, with the
other servers, in cycles per request:

| | 64 busy connections | and 1,000 idle ones |
| --- | ---: | ---: |
| Amy with `poll` | 37,400 | 81,900 |
| Amy with `kqueue` | 32,000 | 35,700 |
| Rust, hyper | 40,200 | 41,400 |
| Bun | 43,900 | 43,500 |

These are medians of four rounds on a computer with five times more work than it has cores, so small
differences mean nothing. `benchmarks/http/run.py` now measures idle connections too.

## Not measured yet

Hash maps, sorting functions and JSON, which Amy does not have; many small objects; several threads; many
small files; other processors than Apple's.
