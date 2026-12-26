# What to measure

A list of what a language should be measured with, put together from what others measure, and where Amy stands. ✅ is measured, ⬜ is
missing, and ➖ is something that Amy does not have.

| | How | What for |
| --- | --- | --- |
| **Single operations** | `amy build benchmarks/basics/basics.amy -o basics && ./basics` | what one of 115 costs, in a few seconds |
| **Did my change cost something?** | `amy run benchmarks/quick/quick.amy` | 29 programs and 101 single operations, on a Mac. Builds and runs only what changed. Ends with 30 if something costs more |
| **The same on Linux** | `benchmarks/snapshot.py` | in a container, also with estimated cycles: minutes |
| **Against other languages** | `benchmarks/run.sh` | see [BENCHMARKS.md](../BENCHMARKS.md) |

## Single operations

- **Loops:** ✅ count · one inside of another · over items · by index · several lanes · a condition that repeats, and one nobody can guess ·
  a grid by rows and by columns
- **Numbers:** ✅ multiply · divide · floats · square root · to text and back · bits ⬜ overflow checks · powers ➖ random, large integers
- **Functions:** ✅ call · recursion · closures in an array · one of several types · could fail · fails and is caught · generator
  ⬜ interfaces, methods, many arguments
- **Memory:** ✅ 16 bytes · 64 KB · 4 MB · small and at once · a list · a tree · freed in another order · freed by another thread · copy ·
  fill · read in order and here and there ⬜ many threads at once · memory left over after hours (fragmentation) · two threads on one cache line
- **Arrays:** ✅ push, growing and with room · pop · write · swap · delete in the middle, and with the last in its place · find · binary search ·
  map, filter, reduce, join · `parallelMap` of little ⬜ insert in the middle (there is no `insert`), two joined
- **Sorting:** ✅ mixed · in order · in reverse · few different · texts ⬜ structs, a million
- **Maps:** ✅ get · not there · out of a million · replace · add, growing · delete and add · count · go over · by text ·
  by struct · clear · one after many deletes ➖ sets, sorted maps, queues with priorities
- **Texts:** ✅ append · put together · copy · part · equal · find · split · replace · bytes · trim · lines ⬜ compare what differs · not only ASCII
  ➖ upper and lower case, regular expressions
- **JSON:** ✅ a small struct, both ways · fields in another order · floats. Large files are in `benchmarks/json`
- **Threads:** ✅ atomic · mutex, free and wanted by 4 · start a thread, a light task · channel · sleep ⬜ cancel, 10,000 tasks that wait
- **Files and time:** ✅ write and delete · read · is it there · a folder · the clock ⬜ large files, many small ones

## Whole programs

✅ start (`start`) · how large the finished program is, how long compiling takes, how much memory (`snapshot.py`) · web server (`http`) ·
tasks (`tasks`, `light`) · all processors (`parallel`) · lanes (`lanes`) · folders (`tree`) · log (`log`) · parser (`jsparse`) · window (`ui`) ·
editor (`lsp`) · tests (`test`) ⬜ the slowest 1 % of answers over time · an hour without a pause · energy

## From our own issues and history

Each of these was slow here once, or still is. The names in `basics` begin with the number, so `./basics "#214"` shows one of them.
"Grows" is measured with 1,000 and with 4,000: it says how much more **each one** costs if there are four times as many. It should be 1.

| | In `basics` | Not yet |
| --- | --- | --- |
| **Copies that nobody sees** | `let name = p.name` (#213) · a text for `string \| null`, out of a function, out of `map` (#221) · a method that returns a text (#199) · lines of a text (#220) | the last use of a value (#71) |
| **Grows with the square** | `reduce` with texts, `own text` (#215) · `map.set(k, (map.get(k) ?? "") + x)` (#214) · `out += word` (#83) · the oldest out of a cache (#187) · a queue in a map (#97) | an error thrown deep inside (#89) · leaving a group (#99) |
| **Bad luck** | the worst of 64 random numbers for maps (#200) | the slowest 1 % of anything else |
| **Several lanes** | an item read behind an `if` (#218) · a chain of `bool` (#164) · `filter(…).length` (#73) · searching numbers (#52) | the same on x86-64, which gained less (#7) |
| **Memory** | a map with one entry (#179) · 4 KB of a fixed size (#67) | large blocks that macOS keeps (#208, #198) · idle connections (#94) · room for `null` (#28) |
| **Numbers and texts** | the text of a list (#160) · floats as JSON (#159) · an error that is caught (#8) | JSON without spaces (#16) · many texts in JSON (#11) |
| **Threads** | `sleep` in light tasks (#211) · `parallelMap` for little (#50, #70) | fewer processors than the computer has (#32) · tens of thousands of tasks (#163) |
| **The compiler** | | checks everything up to six times (#216) · many small functions (#64) · nested brackets (#185) · types in layers · size of programs (#18) · start after a change (#151) |
| **Apps** | | a key in the editor (#189, #195) · hover, resize, menus (#180, #181, #186) · adding to a file (#182) · a build with `export *` in a circle (#192) |

## Rules that are easy to break

1. **Nothing may be left out.** The compiler removes what nobody looks at: making 4 MB "took" 0.7 ns here until the array was stored where it
   stays. Count the allocations with `amy profile run --collect memory` if a number is too good.
2. **Hide what is constant** (`amy_hide`), else it is worked out while compiling.
3. **Take the least of several runs,** and do not trust one slow run: that made a channel look 200 times slower than it is.
4. **Say how much it varies.** A smaller change than that is none.
5. **Show what got worse too,** and all of what was measured, not a selection.
6. **No average over all of them.** Small programs do not stand for large ones.
7. **Same work, same data, same computer,** in turns. Real numbers next to percentages.
8. **Do not tune with the same data that you judge with.**
9. **Count, if the computer is busy.** With a load of 200 on ten processors, 0.5 s of work took 2.3 s, and the instructions were the same.
10. **Fix what is random.** Every map begins with a random number, which alone made up to 6 % here, and in rare runs 50 times (#200).
11. **A number that changed is a question, not an answer.** LLVM decides anew what it puts in place when anything around it changes: replacing
    in a map went from 48 to 64 instructions here, and in a program of its own nothing had changed. Look at a small program before you believe it (#42).
12. **Fewer instructions are not always faster.** One that waits for memory counts as much as any other, so look at cycles too (#126).
13. **ARM and x86-64 are two answers.** A fix that was fast on one was 30 to 55 % slower on the other.

## Where this is from

- Single operations: the suites of [Swift](https://github.com/swiftlang/swift/tree/main/benchmark/single-source),
  [Rust](https://github.com/rust-lang/rust/tree/master/library/alloctests/benches),
  [Go](https://github.com/golang/go/blob/master/src/runtime/map_benchmark_test.go) and
  [.NET](https://github.com/dotnet/performance/tree/main/src/benchmarks/micro/libraries)
- Memory: [mimalloc-bench](https://github.com/daanx/mimalloc-bench)
- Programs: [pyperformance](https://github.com/python/pyperformance), [are-we-fast-yet](https://github.com/smarr/are-we-fast-yet)
- Rules: [Systems Benchmarking Crimes](https://gernot-heiser.org/benchmarking-crimes.html), the
  [samples of JMH](https://github.com/openjdk/jmh/tree/master/jmh-samples/src/main/java/org/openjdk/jmh/samples) and the
  [guidelines of .NET](https://github.com/dotnet/performance/blob/main/docs/microbenchmark-design-guidelines.md)
