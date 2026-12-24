# Formatting JSON

`run.py` compares [amyjsonfmt](../../examples/jsonfmt) with other formatters and libraries, `check.py` compares what they
write.

```sh
benchmarks/jsonfmt/run.py                    # everything, about 15 minutes on an idle Mac; writes RESULTS.md
benchmarks/jsonfmt/run.py build              # only downloads, builds and makes the files, all with fixed versions
benchmarks/jsonfmt/run.py memory report      # one part: memory, held, threads, command, small
```

Before anything is measured, the result of each program is compared with Amy's: ¹ has another layout, ² has other tokens,
which means that it changed numbers or texts, as those that read into a tree can. Only the same bytes get a ratio, which
is the other program's time divided by Amy's: 2.00× needs twice as long. Each program runs in a process of its own with one round, and with as many as fit
into 25 ms. The difference is what counts, so that starting and reading the file cost nothing. The programs take turns,
ten times, every second time in the other order, and the median counts. Cycles are those of the fast cores.

`checks nothing` means that the program accepts texts that are not JSON. Where the same program is there a second time
with a check in front, that one does the same work as Amy. A new process is measured from standard input to nowhere.

The files: three that most JSON libraries are compared with, as they are, without spaces, and with random spaces; a
large one with papers; and made ones, the same every time: a small configuration, numbers, texts with many escapes, 120
levels in each other, an object with 40,000 keys, an array with 150,000 entries, and texts of random length.

## What made it faster, and what did not

Cycles for a byte of twitter / citm_catalog / canada, each entry on its own line, Apple M1 Max.

| | | Before | After |
| --- | --- | --- | --- |
| Amy | One byte of text (`"x"`) can be compared and chosen without a text in memory | | needed for the rest |
| Amy | Printed text is no longer written out before every call of a C function that nobody can notice, such as `memcpy` | | −11 % / −6 % / −36 % |
| Formatter | One pass without a tree, with 16 bytes at once in texts and 8 in numbers | 4.26 / 2.93 / 5.68 | 2.85 / 2.28 / 2.69 |
| Formatter | The UTF-8 check has no branches, so that LLVM does 16 bytes at once | 4.17 on twitter | 2.86 |
| Formatter | Indentation is guessed from the depth and only compared, instead of counted | 2.83 / 2.30 / 2.68 | 2.41 / 1.18 / 2.94 |
| Amy | `amy_foresee`: the processor goes on with the length it expects, and does not wait for the one it computes | 2.41 / 1.18 / 2.94 | 1.46 / 0.97 / 2.91 |
| Formatter | The code for line breaks is not part of the loop, which then has more registers | 1.45 / 0.97 / 3.00 | 1.41 / 0.89 / 2.72 |
| Amy | `JSON.parse` uses `amy_foresee` as well | 1.97 / 1.00 / 3.04 | 1.45 / 1.00 / 3.02 |
| Formatter | Before cutting, each array is looked at once instead of once for each part | 64.7 MB allocated for citm_catalog | 13.3 MB, 1 % less time |

Version 8 and yyjson ran the same number of instructions, 9 for each byte of twitter, but yyjson 5.5 of them in a cycle
and Amy 3.1. In Amy, each part started where the last one ended, and that had to be computed: load, compare, move from
the vector to an ordinary register, count. yyjson looks for the end with branches, which the processor guesses.

What did not help:

| | |
| --- | --- |
| Looking for the ends of texts byte by byte, as yyjson does | twitter 2.15 instead of 1.46: too many instructions |
| `amy_foresee` for the digits of numbers | no difference on canada, 5 % slower with mixed values |
| 32 bytes at once in texts | the same; without `amy_foresee` 12 % faster with random lengths, but 25 to 40 % slower on real files |
| One question for each space, in the layout with a width | 7 to 9 % slower on regular files, 3 % faster on irregular ones |
| Two functions instead of one loop for line breaks, in the layout with a width | 2 to 8 % slower |
| The largest instead of the union of all errors in the UTF-8 check, or another block for the last bytes | noise |
| In the index: the bits from the other end, all 64 bytes loaded with one instruction, the multiplication without carry for texts | up to 10 % fewer instructions, the same time |
| The brackets around a place in memory of their own, or the ends of what is known in variables | up to 4 % fewer instructions, at most 2 % less time |
| Places for 512 or 4096 bytes at once instead of 2048 | 5 to 8 % slower on regular files, or as fast with twice the memory |
| Parts of 256 or 512 KiB for the threads | 64 KiB is best or as good for all sizes |
| Threads for files below 1 MB | one thread needs 0.3 ms for `twitter`, and all of them 0.33 ms |
| Counting brackets byte by byte before cutting | took longer than formatting; with 64 bytes at once a quarter of that |

Guessing has a price: where nothing repeats, it is wrong most of the time. `array`, 150,000 short values of random kinds,
is 13 % slower than with version 8, and `wide` 4 %.

Where Amy loses, each entry on its own line ([RESULTS.md](RESULTS.md)):

- yyjson is faster with random lengths of texts (0.82×) and with random spaces (`twitter-irregular` 0.83×,
  `citm_catalog-irregular` 0.91×).
- jsonxf and tidwall/pretty, which check nothing, are faster on some made files (0.77× to 0.99×), jsonxf also on
  `twitter-irregular` (0.95×). With a check in front of them, both are slower everywhere.
