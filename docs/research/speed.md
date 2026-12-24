# Making programs faster

What was tried in December 2026 to make existing programs faster without changing them, what stayed, and what did not
help. Everything was found with `amy profile` and compared with the version before all of it.

## How it was measured

Processor cycles on an Apple M1, in turns and in random order, with the least and the median of the pairs. A Mac that is
busy runs parts of a program on its slow cores, which need more cycles for the same instructions. Once that looked like a
loss where there was a gain. So only the cycles of the fast cores count, which `proc_pid_rusage` reports on their own.
Differences below 2 % are treated as chance.

**The length of the environment can decide a comparison.** It moves the stack, and one version of the program that writes
`canada` took between 143 and 208 million cycles, depending on nothing else. So the final versions of the JSON and
message programs ran with eight lengths of it, and none of them depends on it any more.

## What stayed

| Change | Effect |
| --- | --- |
| No outlining on macOS | see below |
| A returned struct is built where the caller wants it, and a struct argument is not copied again | caught errors, `atEnd` |
| `atEnd` takes its memory from the pages for boxes instead of `malloc` | with the above, 14.4 → 4.2 ns |
| A trace is written into the room reserved for it, without asking before each number | caught errors −7 % |
| The mixer adds up 256 frames of one side at a time, in one loop for mono and one for stereo | 8 voices −37 %, 32 voices −30 % |
| JSON: after a comma, the next line is tried first | reading `citm_catalog` −33 % together with outlining |
| 16 digits of a float are made at once with vectors, and its number and exponent stay in registers | writing `canada` −19 % |
| `inspect` counts characters only if a line has more bytes than fit, and looks at a separator and its item once | small list −18 %, nested −6 % |
| Texts of up to 16 bytes are compared without `memcmp`, with two reads that may overlap | maps with texts as keys −4 % |

**Apple's LLVM moves instructions that occur often into functions of their own**, on arm64 also at `-O3`. It does not
know which code is hot. In the program that reads `twitter`, it made 613 such functions with 5407 calls, many of
them in the innermost loops. LLVM 22 from Homebrew and LLVM on Linux made 37 and 32, all in code that reports failures.
`-enable-machine-outliner=never` turns it off. Programs grow by up to 6 %, and most get slightly smaller.

**One rare call kept every result in memory.** The digits of a float almost always come from a short calculation, and
sometimes from a longer function. That one wrote into the same variable, so LLVM had to give it an address, and stored and
loaded the usual result as well. If the two values were in different cache lines, that took 20 cycles. Now the longer
function has a variable of its own.

## What did not help

- **Reading `true` and `false` without a branch**: 2 % fewer instructions, the same time.
- **Comparing short keys and `null` in JSON without `memcmp`**: 4 % fewer instructions, and between 4 % less and
  4 % more time, depending on the file. LLVM arranges the code around it differently.
- **Other functions for the next line in JSON**, inlined or not: up to 16 % slower without spaces.
- **Not copying a text before reading JSON from it.** The copy is 8 % of `citm_catalog`, but the reader looks at 16 bytes
  at once and needs room behind the end, which a borrowed text does not have.
- **Placing the point in a number without reading it back**: no difference.
- **One loop for mono and stereo in the mixer**, with a step of 1 or 2: LLVM does not vectorise it for stereo.
- **Comparing the middle of a found text without `memcmp` in `indexOf`**: 4 % slower.
- **Checking the length of a line inside each `inspect` function** instead of in one: 4 % slower for nested values.

## What is left

- **`atEnd` takes twice as long as `Drop` in Rust.** Its list is what a panic on any thread goes through.
- **`inspect` of a small list** takes 5 % longer than a loop in Go that was written for it. The last attempts brought no
  more. Reading `twitter`, which was 5 % behind simdjson as well, needs 20 % less than it since `amy_foresee`.
- **`examples/calls`** spends 38 % of its time in the system, opening files and folders.
