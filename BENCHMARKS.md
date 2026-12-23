# Benchmarks

Run them yourself with `benchmarks/run.sh`. It needs [hyperfine](https://github.com/sharkdp/hyperfine) 2,
Rust and Bun, takes about a minute and writes raw results to [`benchmarks/results`](benchmarks/results).

## Rules

- The same algorithm in every language, written the way it normally would be there. The Bun versions
  use typed arrays or byte buffers where those are faster.
- Nothing is timed until all programs have printed the same result.
- Rust is built with `opt-level=3` and `panic=abort`, Amy with `clang -O3`. Bun's start-up of about
  9 ms is included, since a user waits for it too.
- Every benchmark that was written is listed, including those Amy loses.

## Results

```
2026-12-23
Darwin 27.0.0 arm64
Apple M1 Max
amy dd8c0b6, Apple clang version 21.0.0 (clang-2100.3.34.2)
rustc 1.100.0 (0ef1bc386 2026-11-09)
bun 1.4.5
load averages: 11.16 21.60 29.16
```

| Benchmark | Language | Median | Fastest | CPU cycles | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| collatz | amy | 136.0 ms | 135.1 ms | 426 M | 1.6 MiB |
| collatz | rust | 135.7 ms | 135.3 ms | 427 M | 1.8 MiB |
| collatz | bun | 485.2 ms | 481.8 ms | 1532 M | 25.4 MiB |
| fib | amy | 119.8 ms | 119.3 ms | 373 M | 1.6 MiB |
| fib | rust | 119.9 ms | 119.6 ms | 373 M | 1.8 MiB |
| fib | bun | 212.5 ms | 211.3 ms | 660 M | 23.6 MiB |
| sieve | amy | 272.8 ms | 272.5 ms | 854 M | 6.4 MiB |
| sieve | rust | 222.1 ms | 220.8 ms | 694 M | 6.6 MiB |
| sieve | bun | 313.8 ms | 309.4 ms | 947 M | 47.0 MiB |
| sort | amy | 393.8 ms | 390.3 ms | 1212 M | 41.9 MiB |
| sort | rust | 382.4 ms | 381.4 ms | 1184 M | 42.1 MiB |
| sort | bun | 726.1 ms | 722.6 ms | 2277 M | 113.6 MiB |
| strings | amy | 161.2 ms | 154.6 ms | 459 M | 117.9 MiB |
| strings | rust | 238.3 ms | 233.0 ms | 686 M | 118.1 MiB |
| strings | bun | 290.5 ms | 278.1 ms | 1387 M | 616.4 MiB |
| text | amy | 151.4 ms | 151.0 ms | 451 M | 297.0 MiB |
| text | rust | 254.8 ms | 252.4 ms | 756 M | 295.7 MiB |
| text | bun | 276.0 ms | 211.5 ms | 656 M | 319.4 MiB |
| wc | amy | 59.6 ms | 58.4 ms | 172 M | 97.0 MiB |
| wc | rust | 189.7 ms | 174.9 ms | 510 M | 97.2 MiB |
| wc | bun | 324.6 ms | 284.7 ms | 835 M | 120.0 MiB |

The machine was in use, which makes medians unreliable: between two earlier runs a few minutes apart, they
differed by up to 46 %. The number of CPU cycles differed by at most 5 %, so compare those, or the fastest
times.

## What explains the differences

**`fib` and `collatz`: equal to Rust.** LLVM gets practically the same code from both.

**`sort`: 2 % more cycles than Rust.** Not explained yet.

**`sieve`: equal to Rust, after a correction.** LLVM ran several rounds of the inner loop at a time, and
for that computed the number of rounds before each start. Most starts run few rounds or none, so the
preparation cost more than it saved: 855 million cycles, where Rust needed 693. An earlier version of this
page blamed LLVM's loop unrolling and said that every way to stop it makes other loops slower. It is a
step of the vectoriser, and it has a setting of its own. With it, `sieve` takes 706 million cycles; of
ten small loops written to look for a price, the worst took 3 % longer.

**`strings`: a third fewer cycles than Rust.** About half of the difference is Rust's `write!`, which
goes through its general formatting code. With digits written by hand, Rust needs 567 million cycles
instead of 678, against 442 for Amy in the same run. The rest is not explained yet.

**`text`: 40 % fewer cycles than Rust, 30 % fewer than Bun.** Amy searches 64 places at once, Rust's
standard library one at a time. Rust programs that need more use the crate `memchr`, where the idea is
from, and it is faster than Amy: counting a word in 100 MB takes 22 million cycles with it, 37 in Amy and
155 with Rust's standard library, not counting the 43 for reading the file.

**`wc`: a third of the cycles of Rust.** The loop remembers whether it is inside a word. Amy keeps that
as one bit, which LLVM recognises, and so it handles 16 bytes at a time. Rust and C store a `bool` as a
byte, and there LLVM gives up. C needs as long as Rust (525 million cycles). It could be written so
that they vectorise too.

**Memory.** Bun's higher use is its engine, about 24 MB before the program does anything, and in
`strings` a larger object for every string.

## HTTP server

`benchmarks/http/run.py`: 64 connections kept open, one request at a time on each, 4 rounds of 3 seconds.
Every server uses one thread and answers with the same body and the same headers. The load comes from the
same busy computer, so the processor time per request is the more reliable number.

| Server | Requests per second, median | Best | Processor time per request | Memory |
| --- | ---: | ---: | ---: | ---: |
| Amy | 72,994 | 81,573 | 10.66 µs | 1.8 MiB |
| Bun 1.4.5 | 56,341 | 77,781 | 12.51 µs | 46.6 MiB |
| Rust, hyper 1 with tokio | 85,656 | 106,490 | 8.89 µs | 3.6 MiB |

**Rust needs 17 % less processor time.** In a profile of the Amy server, 38 % is spent in `send`, 36 % in
`recv` and 25 % in `poll`. Amy's own code takes about 5 %. `hyper` waits with `kqueue` instead of `poll`.
Whether that explains the difference has not been measured.

## Not measured yet

Go, Zig, C++ and Mojo; hash maps and JSON, which Amy does not have; many small files.
