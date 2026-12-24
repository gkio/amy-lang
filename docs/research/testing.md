# Testing

How do good test runners work, and what should `amy test` take from them? Read in December 2026. What was measured here, on an
Apple M1 Max that was also used for other things, says so.

## What was taken, and from where

| Idea | From | Why |
| --- | --- | --- |
| Tests have a name and get `t`, with `t.is` and little else | [AVA](https://github.com/avajs/ava/blob/main/docs/01-writing-tests.md) | Two checks cover numbers, texts, `bool` and enums. Every further one has to be learned. |
| A test without a check fails, and so does a file without tests | [AVA, `failWithoutAssertions`](https://github.com/avajs/ava/blob/main/docs/06-configuration.md) | A forgotten check otherwise looks like a pass. |
| Failures with place, code, both values; one line at the end | AVA's default reporter | It is all that is needed to go on. |
| Results of tests are never kept | [Go](https://pkg.go.dev/cmd/go#hdr-Test_packages), as with `-count=1` | Go keeps them otherwise, and has to track the files and variables a test reads. Running is cheap here. |
| Tests are not optimized | [Rust](https://doc.rust-lang.org/cargo/reference/profiles.html#test) | They are compiled more often than they run for long. |
| One process runs all files | [Bun](https://bun.com/docs/test) | Starting a process takes longer than most tests. |
| `NO_COLOR` counts if it is not empty | [no-color.org](https://no-color.org) | |

What was not taken:

- **A function for each test, found by the compiler**, as in Rust and Go. It would need a new kind of declaration, and tests in a loop
  would need something else again.
- **Ending a test at its first failed check**, as AVA, Bun and Rust do. They unwind the stack or throw, which Amy cannot do out of a
  function that was passed on. Go's `t.Errorf` goes on as well. The price is that later checks of the same test can fail for
  the same reason, so only five are shown.
- **Running tests at the same time**, as Rust does by default. Tests that share a file or a port then fail at random. Running is also not
  where the time goes: 10,000 small tests take about 30 ms here.

## Three ways to build

The same tests, the same failures and the same measurements for each:

| | One program for all files | A process for each file | A program for each file, one process |
| --- | --- | --- | --- |
| An edit to one of 100 files compiles | all of them | one | one |
| `extend` in one file | also counts in the others | stays there | stays there |
| Processes for 100 files | 1 | 100 | 1, on other systems than Macs with Arm 100 |
| After a crash | the rest is lost, or runs again | nothing is lost | a new process goes on with the next file |

Measured before building: a program with 10,000 tests needs 30.7 s and 367 MiB in `clang`, which settled the first. The third is
the second with fewer processes, and falls back to it where programs cannot be run from memory.

## How tests are registered

`test(name, body)` calls `body` at once. A list of tests to run later would have to keep arrow functions, and they borrow variables that
may be gone by then; the compiler refuses that, rightly. A suite made by the compiler would work, but top-level code between
tests would have to run before or after all of them. Called at once, a file does what it says from top to bottom.

What this costs is trust in the end of the program: with a list, the runner knows how many tests to expect. So the compiler adds
a call at the end of the file that reports it was reached.

## From a cache to none

There were three designs, each measured before the next one.

1. **One LLVM module and one `clang` for each file.** 90% of the time after an edit was `clang`, nearly all of it for code that had
   not changed: 84 of the 94 functions in a small test file are the standard library's.
2. **Parts in a cache.** A program was made of modules for about 64 functions each, found by a hash of their LLVM IR. An edit to one of 1,000 tests took 72 ms
   instead of 383. What was left was the 8 ms that `clang` needs to start, everything in a new project, and an edit to a file that all others use.
3. **Machine code of Amy's own, and no cache.** `amy_native` translates the IR in one pass. All of it is compiled each time, which takes less time than finding and
   loading old programs did. So there is no difference any more between a new project, an edit and no change, and nothing to keep.

The third was put off at first, since a second way to machine code has mistakes of its own, in what is supposed to find mistakes. So one
code generator serves both, `crates/amy_cli/tests/native.rs` compares what programs print with those of `clang`, and `crates/amy_cli/tests/cases.rs` runs all test programs
both ways.

## What was improved after measuring

With the third design. Instructions of the processor for 1,000 tests in one file, which is what a busy computer notices, where they were counted:

| | Before | After |
| --- | ---: | ---: |
| A heap for each thread instead of the system's | 23.0 ms | 15.6 ms |
| A thread skips the tests of other threads without reading them | 377 million | 343 million |
| The standard library is read once and not by each thread | 343 million | 330 million |
| Fewer small strings in the code generator | 331 million | 313 million |

On a Linux server, where other programs kept all cores busy, the first one mattered most. glibc grows the memory of a thread in steps of 4 KB, and
each step stops all other threads that need memory. There, one thread took 94 ms and eight took 136, both at best. Threads also
waited for each other 719 times to get the next function to generate. Now each generates a program of its own.

Traces with excerpts of the source then made it slower, since every call got texts for them: 1,000 tests in one file took 27 ms instead of
16. Now the texts are made when a program fails, names are put together without `format!`, and code that no optimizer reads has no hints for
one. That is 20 ms. The rest is the standard library, which has grown.

## What is left

- **What a program with tests needs of the standard library** is checked and compiled by every thread again, about 4 ms each time. Nearly
  half of the code is only there to report failures, but leaving it out saves just 1 ms. Sharing the machine code would need one numbering of functions for all threads.
- **Opening files.** For 100,000 of them, macOS alone takes about 2 s, whoever asks.
- **Starting two processes**, which is most of the time for a single test.
