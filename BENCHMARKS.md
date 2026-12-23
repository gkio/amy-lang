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
amy 07577e1, Apple clang version 21.0.0 (clang-2100.3.34.2)
rustc 1.100.0 (0ef1bc386 2026-11-09)
bun 1.4.5
load averages: 18.26 39.64 56.98
```

| Benchmark | Language | Median | Fastest | CPU cycles | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| collatz | amy | 140.7 ms | 139.9 ms | 426 M | 1.6 MiB |
| collatz | rust | 140.2 ms | 138.7 ms | 426 M | 1.8 MiB |
| collatz | bun | 519.7 ms | 508.2 ms | 1539 M | 25.5 MiB |
| fib | amy | 127.6 ms | 124.7 ms | 373 M | 1.6 MiB |
| fib | rust | 140.9 ms | 125.8 ms | 374 M | 1.8 MiB |
| fib | bun | 234.2 ms | 226.4 ms | 663 M | 23.6 MiB |
| sieve | amy | 326.1 ms | 286.6 ms | 858 M | 6.4 MiB |
| sieve | rust | 247.8 ms | 231.3 ms | 695 M | 6.6 MiB |
| sieve | bun | 314.4 ms | 312.7 ms | 952 M | 46.8 MiB |
| sort | amy | 548.7 ms | 427.2 ms | 1209 M | 41.9 MiB |
| sort | rust | 470.3 ms | 400.1 ms | 1181 M | 42.1 MiB |
| sort | bun | 1017.9 ms | 785.3 ms | 2280 M | 113.1 MiB |
| strings | amy | 167.4 ms | 159.1 ms | 457 M | 117.9 MiB |
| strings | rust | 248.4 ms | 233.4 ms | 687 M | 118.1 MiB |
| strings | bun | 355.8 ms | 331.4 ms | 1538 M | 625.7 MiB |
| wc | amy | 71.4 ms | 67.0 ms | 181 M | 97.0 MiB |
| wc | rust | 197.0 ms | 176.6 ms | 521 M | 97.2 MiB |
| wc | bun | 331.4 ms | 308.7 ms | 834 M | 119.9 MiB |

The machine was in use, which makes medians unreliable: they were up to 40 % higher than in another run
an hour earlier. The number of CPU cycles differed by at most 3 %, so compare those, or the fastest
times.

## What explains the differences

**`fib` and `collatz`: equal to Rust.** LLVM gets practically the same code from both.

**`sort`: 2 % more cycles than Rust.** Not explained yet.

**`sieve`: 23 % more cycles than Rust.** LLVM removes Amy's bounds check from the inner loop, then
unrolls the loop, and for that computes the number of rounds before each start. Most rounds of the
outer loop never enter the inner one, so the preparation costs more than it saves. In Rust's version the
bounds check stays, which happens to prevent the unrolling. The only switch for this would make other
loops slower, so it stays a loss.

**`strings`: a third fewer cycles than Rust.** About half of the difference is Rust's `write!`, which
goes through its general formatting code. With digits written by hand, Rust needs 567 million cycles
instead of 678, against 442 for Amy in the same run. The rest is not explained yet.

**`wc`: a third of the cycles of Rust.** The loop remembers whether it is inside a word. Amy keeps that
as one bit, which LLVM recognises, and so it handles 16 bytes at a time. Rust and C store a `bool` as a
byte, and there LLVM gives up. C needs as long as Rust (525 million cycles). It could be written so
that they vectorise too.

**Memory.** Bun's higher use is its engine, about 24 MB before the program does anything, and in
`strings` a larger object for every string.

## Not measured yet

Go, Zig, C++ and Mojo; hash maps, JSON and HTTP, which Amy does not have; many small files.
