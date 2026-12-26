# Amy is 1.03× faster than before

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-dark.svg">
    <img alt="Bars with the time of each program now and before. The table below has the same numbers." src="../docs/images/compare-light.svg">
  </picture>
</p>

<p align="center">
  <i>Shorter is better. AMD EPYC 9V74 80-Core Processor, 26 December 2026, 15 runs each, before and now in turns.<br>
  Before is <code>1edc0e9</code>, now is <code>651b882</code>.<br>
  Each run has the code elsewhere in memory, so that code which only moved does not count as a change.</i>
</p>

How it compares with Rust, C++, Zig, Nim, Go and others is measured once in a while: [the page](https://gkio.github.io/amy-lang/languages.html).

<details>
<summary>The same numbers as a table</summary>

| | Before | Now | | Why |
| --- | ---: | ---: | --- | --- |
| Printing 2 million lines | 33.5 ms | 28.1 ms | no clear change |  |
| Finding primes | 204 ms | 182 ms | 1.10× faster | other instructions in `main` with `sieve` |
| Building 3 million texts | 72.0 ms | 69.7 ms | 1.03× faster | kernel in `main` with `(top level)` |
| Multiplying matrices | 86.4 ms | 85.9 ms | same |  |
| Sorting numbers | 418 ms | 417 ms | same |  |
| Counting words | 57.4 ms | 57.4 ms | no clear change |  |
| Arithmetic | 113 ms | 113 ms | same |  |
| Calling functions | 90.9 ms | 104 ms | same | only moved |
| Searching and replacing | 169 ms | 169 ms | same |  |

</details>

<details>
<summary>Where the time goes</summary>

Start, own code, kernel and waiting add up to the time, in milliseconds. Programs whose code is the same are left out.

| | Start | Own code | Kernel | Waiting | M instructions | M cycles | Page faults | Peak MiB | Allocations | Copied bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Printing 2 million lines | 0.7 → 0.6 | 32.3 → 26.6 | 0.6 → 1.0 | 0.0 |  |  | 100 → 88 |  | 1 | 2,013 |
| Finding primes | 0.7 → 0.6 | 199.6 → 177.4 | 3.5 → 4.0 | 0.0 → 0.3 |  |  | 2,501 |  | 20 | 0 |
| Building 3 million texts | 0.7 → 0.5 | 45.0 → 44.2 | 26.0 → 24.9 | 0.3 → 0.0 |  |  | 17,642 | 70.0 → 70.1 | 1 | 0 |
| Multiplying matrices | 0.7 → 0.6 | 83.3 | 2.0 | 0.4 → 0.0 |  |  | 859 → 853 |  | 1,539 | 4,320 |
| Sorting numbers | 0.7 → 0.6 | 403.1 → 400.4 | 14.5 → 16.0 | 0.0 |  |  | 9,829 → 9,830 |  | 1 | 0 |
| Counting words | 0.7 → 0.5 | 7.6 → 7.9 | 49.1 → 49.0 | 0.0 |  |  | 24,496 → 24,486 |  | 1 | 339 |
| Arithmetic | 0.7 → 0.5 | 111.1 → 112.1 | 1.0 → 0.0 | 0.0 |  |  | 62 → 63 |  | 0 | 0 |
| Calling functions | 0.7 → 0.6 | 89.6 → 102.6 | 0.6 → 0.0 | 0.0 → 0.4 |  |  | 63 → 62 |  | 0 | 0 |
| Searching and replacing | 0.7 | 50.5 → 55.7 | 117.6 → 113.0 | 0.0 |  |  | 64,435 → 64,393 |  | 3 | 101,101,026 |

</details>

<details>
<summary>The machine code of 0 of 221 programs is the same as before.</summary>

Functions that are the same, larger or new, smaller or gone, and as large but with other instructions. The programs with the largest change
come first.

| | Same | Larger | Smaller | Other | What changed the most |
| --- | ---: | ---: | ---: | ---: | --- |
| `benchmarks/small/escapes.amy` | 14 | 66 | 2 | 1 | `isUtf8` new; `pushCalls` new, `outside` 0 → 1, `String.push` 0 → 22 |
| `examples/dungeon/sounds.amy` | 9 | 11 | 0 | 1 | `sortIn` new, `sched_yield` 0 → 2, `madvise` 0 → 1; `waitForOutput` new, `sched_yield` 0 → 1, `syscall` 0 → 1 |
| `apps/amybuild/proxy.amy` | 5 | 10 | 1 | 1 | `sortIn` new, `sched_yield` 0 → 2, `madvise` 0 → 1; `waitForOutput` new, `sched_yield` 0 → 2, `syscall` 0 → 1 |
| `apps/amyshrink/turns.amy` | 5 | 10 | 1 | 1 | `sortIn` new, `sched_yield` 0 → 2, `madvise` 0 → 1; `waitForOutput` new, `sched_yield` 0 → 2, `syscall` 0 → 1 |
| `apps/usage/logs.amy` | 5 | 10 | 1 | 1 | `sortIn` new, `sched_yield` 0 → 2, `madvise` 0 → 1; `waitForOutput` new, `sched_yield` 0 → 2, `syscall` 0 → 1 |
| `apps/usage/report.amy` | 5 | 10 | 1 | 1 | `sortIn` new, `sched_yield` 0 → 2, `madvise` 0 → 1; `waitForOutput` new, `sched_yield` 0 → 2, `syscall` 0 → 1 |
| `apps/amyrepo/changes.amy` | 9 | 8 | 0 | 0 | `sortIn` new, `sched_yield` 0 → 2, `madvise` 0 → 1; `collect` new, `sortIn` 0 → 1 |
| `apps/jsonfmt/files.amy` | 9 | 8 | 0 | 0 | `sortIn` new, `sched_yield` 0 → 2, `madvise` 0 → 1; `collect` new, `sortIn` 0 → 1 |
| `apps/jsonfmt/parallel.amy` | 9 | 8 | 0 | 0 | `sortIn` new, `sched_yield` 0 → 2, `madvise` 0 → 1; `collect` new, `sortIn` 0 → 1 |
| `benchmarks/small/constants.amy` | 14 | 3 | 2 | 1 | `main` -1609 instructions, `free` 2 → 1, `grow` 145 → 0; `grow` gone, `malloc` 1 → 0, `memcpy` 1 → 0 |
| `benchmarks/light/light.amy` | 86 | 92 | 32 | 17 | `flat ask` new, `free` 0 → 8, `memcpy` 0 → 1; `makePool` +462 instructions, `free` 1 → 3, `malloc` 2 → 4 |
| `crates/amy_cli/tests/profile/sleeps.amy` | 12 | 13 | 2 | 1 | `firstBox` new, `sched_yield` 0 → 5, `aligned_alloc` 0 → 2; `sortIn` new, `sched_yield` 0 → 2, `madvise` 0 → 1 |
| `crates/amy_cli/tests/profile/leaving.amy` | 88 | 53 | 12 | 16 | `task begin` new, `Error.new` 0 → 3, `amy_rarely` 0 → 3; `makePool` +462 instructions, `free` 1 → 3, `malloc` 2 → 4 |
| `crates/amy_cli/tests/profile/way.amy` | 90 | 55 | 18 | 14 | `task begin` new, `Error.new` 0 → 7, `amy_mine` 0 → 7; `begin` gone, `outside` 4 → 0, `free` 1 → 0 |
| `crates/amy_cli/tests/profile/kept.amy` | 79 | 52 | 13 | 13 | `beginThread` +442 instructions, `sched_yield` 7 → 12, `usleep` 6 → 11; `perform` new, `free` 0 → 1, `drop` 0 → 3 |
| `benchmarks/parallel/parallel.amy` | 76 | 33 | 8 | 3 | `makePool` +423 instructions, `sched_yield` 1 → 0, `waitForOutput` 0 → 1; `finishParts` +383 instructions, `clock_gettime` 0 → 3, `pthread_cond_wait` 2 → 4 |
| `benchmarks/basics/basics.amy` | 211 | 182 | 118 | 23 | `main` +10493 instructions, `free` 739 → 554, `malloc` 6 → 2; `arrow function` new, `free` 0 → 8, `memcpy` 0 → 1 |
| `examples/ui/counter.amy` | 40 | 24 | 13 | 6 | `firstBox` new, `sched_yield` 0 → 5, `aligned_alloc` 0 → 2; `String.indexOf` +226 instructions, `bcmp` 0 → 3, `panic` 0 → 2 |
| `benchmarks/tasks/tasks.amy` | 83 | 51 | 9 | 5 | `makePool` +423 instructions, `sched_yield` 1 → 0, `waitForOutput` 0 → 1; `waitForOther` new, `clock_gettime` 0 → 3, `amy_rarely` 0 → 2 |
| `crates/amy_cli/tests/profile/lifetimes.amy` | 60 | 23 | 2 | 3 | `firstBox` new, `sched_yield` 0 → 5, `aligned_alloc` 0 → 2; `drop` new, `free` 0 → 2, `sendBack` 0 → 2 |

</details>

## Instructions

2 of 15 programs cost more than before, and 7 less. Before is <code>1edc0e9</code>. The cycles are estimated from the instructions and from data that a cache of 32 KB and one of 8 MB
would not have. More is not always slower, but worth a look.

| | Before | Now | Instructions | Cycles, estimated | Most of the cycles in |
| --- | ---: | ---: | ---: | ---: | --- |
| Writing `twitter` | 27.7 M | 34.4 M | +24.20% | +19.00% | `isUtf8` +10.5 M |
| Writing `citm_catalog` | 48.3 M | 50.8 M | +5.28% | +5.95% | `isUtf8` +4.9 M |
| Arithmetic | 1,196.1 M | 1,196.1 M | same | same |  |
| Calling functions | 1,343.2 M | 1,343.2 M | same | same |  |
| Sorting numbers | 1,371.8 M | 1,371.8 M | same | same |  |
| Printing 2 million lines | 392.0 M | 391.9 M | same | same |  |
| Counting words | 155.9 M | 155.9 M | same | same |  |
| Multiplying matrices | 1,587.8 M | 1,586.4 M | same | same |  |
| Writing `canada` | 641.1 M | 640.1 M | -0.16% | -0.53% | `__memcpy_avx_unaligned_erms` -9.8 M |
| Finding primes | 2,377.0 M | 2,307.5 M | -2.93% | -2.15% | `main` -106.3 M |
| Reading `canada` | 931.5 M | 951.9 M | +2.19% | -2.21% | `__memcpy_avx_unaligned_erms` -53.6 M |
| Reading `citm_catalog` | 163.6 M | 159.6 M | -2.48% | -5.39% | `Reader.beforePoint` +26.4 M |
| Searching and replacing | 400.1 M | 400.0 M | same | -8.54% | `drop` -124.6 M |
| Building 3 million texts | 623.2 M | 605.2 M | -2.89% | -14.25% | `main` -141.8 M |
| Reading `twitter` | 83.4 M | 70.8 M | -15.19% | -17.29% | `__memcpy_avx_unaligned_erms` -17.3 M |
