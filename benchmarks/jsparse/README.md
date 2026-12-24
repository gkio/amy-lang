# Parsing JavaScript and TypeScript

`run.py` compares [jsparse](../../apps/jsparse) with other parsers, `conform.py` compares its trees with theirs.

```sh
python3 benchmarks/jsparse/run.py                             # builds everything with fixed versions and measures; needs macOS, Rust and Zig
python3 benchmarks/jsparse/run.py time memory report          # without building, less than a minute
python3 benchmarks/jsparse/run.py project "my project" ~/code # every file of a project; only totals are stored
python3 benchmarks/jsparse/run.py wrong                       # how many wrong programs each refuses
python3 benchmarks/jsparse/conform.py                         # all trees of Test262, TypeScript and acorn-jsx: 20 seconds, after a download of 3.5 GB
python3 benchmarks/jsparse/conform.py oxc ~/code              # real programs: the same trees as Oxc?
python3 benchmarks/jsparse/conform.py fuzz 60 ~/code          # damaged programs, with memory checks
```

**What is measured.** The text is in memory, the result is the complete tree. One process, one thread. Reading the file and
writing the tree as JSON are left out. SWC Next 0.12.0, Oxc 0.164.0 and SWC 48.1.1 are built with all optimizations for this processor
and use mimalloc, Yuku (commit 22cd821) is built with `ReleaseFast`; each uses its memory the way its authors do in their own
comparison. A run has 6 to 400 rounds, whose median counts, without the first two. The programs take turns, seven times, every second time in the
other order. The tables have the median of these, with half the distance between the quartiles behind it.

**The files** are the five that Yuku and Oxc compare themselves with. `run.py` checks that they are still the same.

## Results

Apple M1 Max, 24 December 2026. [What they mean](../../BENCHMARKS.md#parsing-javascript-and-typescript).

#### Parsing, with memory kept from the round before

|  | `typescript.js`, 8.21 MB | `checker.ts`, 3.10 MB | `lib.dom.d.ts`, 2.35 MB | `cal.com.tsx`, 1.06 MB | `react.js`, 0.07 MB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Amy | 13.62 ms ±1 % | 4.65 ms ±0 % | 1.41 ms ±0 % | 2.04 ms ±0 % | 84.5 µs ±1 % |
| Amy with `check` | 23.89 ms ±0 % | 8.15 ms ±1 % | 2.49 ms ±1 % | 3.64 ms ±0 % | 164.0 µs ±0 % |
| SWC Next | 14.00 ms ±2 % | 4.78 ms ±0 % | 1.56 ms ±0 % | 2.16 ms ±0 % | 80.2 µs ±1 % |
| Yuku | 15.38 ms ±0 % | 5.28 ms ±0 % | 1.98 ms ±0 % | 3.12 ms ±0 % | 96.1 µs ±0 % |
| Oxc | 21.74 ms ±1 % | 6.39 ms ±0 % | 2.55 ms ±0 % | 2.69 ms ±0 % | 116.3 µs ±1 % |
| SWC | 43.75 ms ±1 % | 13.84 ms ±0 % | 4.88 ms ±0 % | 6.72 ms ±0 % | 300.5 µs ±0 % |

#### Parsing, with new memory for each round

|  | `typescript.js`, 8.21 MB | `checker.ts`, 3.10 MB | `lib.dom.d.ts`, 2.35 MB | `cal.com.tsx`, 1.06 MB | `react.js`, 0.07 MB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Amy | 13.64 ms ±1 % | 4.65 ms ±1 % | 1.42 ms ±0 % | 2.04 ms ±0 % | 84.9 µs ±1 % |
| Amy with `check` | 23.94 ms ±0 % | 8.16 ms ±0 % | 2.48 ms ±0 % | 3.65 ms ±1 % | 165.0 µs ±0 % |
| SWC Next | 14.11 ms ±0 % | 4.76 ms ±0 % | 1.57 ms ±0 % | 2.17 ms ±0 % | 80.7 µs ±6 % |
| Yuku | 18.24 ms ±2 % | 6.24 ms ±0 % | 2.36 ms ±0 % | 3.60 ms ±1 % | 120.3 µs ±1 % |
| Oxc | 22.22 ms ±0 % | 6.39 ms ±0 % | 2.55 ms ±0 % | 2.69 ms ±0 % | 116.0 µs ±2 % |
| SWC | 43.97 ms ±3 % | 13.87 ms ±0 % | 4.88 ms ±0 % | 6.72 ms ±1 % | 301.0 µs ±0 % |

#### The first file of a new process

|  | `typescript.js`, 8.21 MB | `checker.ts`, 3.10 MB | `lib.dom.d.ts`, 2.35 MB | `cal.com.tsx`, 1.06 MB | `react.js`, 0.07 MB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Amy | 14.44 ms ±1 % | 5.03 ms ±1 % | 1.56 ms ±2 % | 2.25 ms ±1 % | 157.8 µs ±5 % |
| Amy with `check` | 24.71 ms ±2 % | 8.45 ms ±1 % | 2.66 ms ±1 % | 3.87 ms ±1 % | 258.8 µs ±2 % |
| SWC Next | 15.48 ms ±1 % | 5.36 ms ±0 % | 1.84 ms ±1 % | 2.67 ms ±2 % | 217.2 µs ±4 % |
| Yuku | 18.21 ms ±1 % | 6.44 ms ±1 % | 2.52 ms ±1 % | 3.86 ms ±1 % | 235.9 µs ±4 % |
| Oxc | 24.25 ms ±2 % | 7.27 ms ±1 % | 3.00 ms ±2 % | 3.30 ms ±1 % | 287.9 µs ±6 % |
| SWC | 50.20 ms ±4 % | 15.48 ms ±3 % | 5.52 ms ±1 % | 7.86 ms ±1 % | 496.2 µs ±3 % |

#### Freeing the tree

|  | `typescript.js`, 8.21 MB | `checker.ts`, 3.10 MB | `lib.dom.d.ts`, 2.35 MB | `cal.com.tsx`, 1.06 MB | `react.js`, 0.07 MB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Amy | 0.5 µs | 0.2 µs | 0.1 µs | 0.1 µs | 0.1 µs |
| Amy with `check` | 1.1 µs | 0.4 µs | 0.1 µs | 0.1 µs | 0.1 µs |
| SWC Next | 2.7 µs | 0.7 µs | 0.3 µs | 0.3 µs | 0.2 µs |
| Yuku | 362.7 µs ±6 % | 118.9 µs ±6 % | 74.0 µs ±1 % | 60.3 µs ±4 % | 6.7 µs ±2 % |
| Oxc | 62.6 µs ±6 % | 1.4 µs | 0.7 µs | 0.8 µs | 0.2 µs |
| SWC | 8.10 ms ±1 % | 2.41 ms ±0 % | 551.8 µs ±1 % | 1.05 ms ±2 % | 52.6 µs ±0 % |

#### The most memory, without the text

|  | `typescript.js`, 8.21 MB | `checker.ts`, 3.10 MB | `lib.dom.d.ts`, 2.35 MB | `cal.com.tsx`, 1.06 MB | `react.js`, 0.07 MB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Amy | 9.7 MiB | 3.4 MiB | 1.7 MiB | 1.6 MiB | 0.2 MiB |
| Amy with `check` | 10.0 MiB | 3.6 MiB | 1.7 MiB | 1.7 MiB | 0.2 MiB |
| SWC Next | 20.1 MiB | 6.5 MiB | 3.1 MiB | 4.1 MiB | 0.4 MiB |
| Yuku | 45.2 MiB | 15.0 MiB | 6.9 MiB | 7.1 MiB | 0.5 MiB |
| Oxc | 40.4 MiB | 12.4 MiB | 5.8 MiB | 6.2 MiB | 0.5 MiB |
| SWC | 76.7 MiB | 24.1 MiB | 9.1 MiB | 12.0 MiB | 1.0 MiB |

#### Every file of VS Code 1.105.0: 6,203 files, 77 MB

|  | time | MB/s | refused | most memory, with the text |
| --- | ---: | ---: | ---: | ---: |
| Amy | 154 ms | 502 | 5 | 24.9 MiB |
| Amy with `check` | 270 ms | 286 | 11 | 24.4 MiB |
| SWC Next | 158 ms | 488 | 7 | 30.8 MiB |
| Yuku | 189 ms | 408 | 7 | 59.1 MiB |
| Oxc | 202 ms | 382 | 7 | 45.4 MiB |
| SWC | 545 ms | 141 | 7 | 75.8 MiB |

#### Every file of a private project: 39,350 files, 653 MB

|  | time | MB/s | refused | most memory, with the text |
| --- | ---: | ---: | ---: | ---: |
| Amy | 1577 ms | 414 | 0 | 27.6 MiB |
| Amy with `check` | 2968 ms | 220 | 0 | 27.9 MiB |
| SWC Next | 1864 ms | 350 | 0 | 55.5 MiB |
| Yuku | 2010 ms | 325 | 0 | 51.0 MiB |
| Oxc | 2210 ms | 295 | 0 | 53.3 MiB |
| SWC | 6038 ms | 108 | 0 | 54.9 MiB |

#### Refused, of 4,802 wrong programs of Test262

|  | refused |
| --- | ---: |
| Amy | 2,711 |
| Amy with `check` | 4,584 |
| SWC Next | 2,798 |
| Yuku | 2,931 |
| Oxc | 2,909 |
| SWC | 3,121 |

For wrong programs, all parsers get files that end in `.js` and may take them for scripts or modules. `conform.py` tells which
it is, and then Amy finds 4,602.

## What is not the same

Trees, compared with [estree-conformance](https://github.com/oxc-project/estree-conformance) (commit 72f76c3), by the same rules as Oxc:

| | the same | |
| --- | ---: | --- |
| acorn-jsx | 39 of 39 | |
| Test262 | 47,812 of 47,812 | |
| Test262, wrong programs | 4,602 of 4,802 | the other 200 need scopes, such as a name that is declared twice: not covered |
| TypeScript | 10,311 of 10,315 | |

In these four of TypeScript, the expected tree is wrong:

- `extendedUnicodeEscapeSequenceIdentifiers.ts`, `unicodeEscapesInNames01.ts` and `unicodeEscapesInNames03.ts`: TypeScript
  loses the character behind an escape with braces in a name.
- `taggedTemplateNestedInvalidEscape.ts`: `\u{}` has no value.

Two others have the right tree from `parse`, but `check` refuses them, as no engine runs them: `jsdocThisTagWithThisParameter.ts` has a
parameter called `this` in JavaScript, and `topLevelVarHoistingCommonJS.ts` has `with` in a module, behind `@ts-ignore`.

**Wrong TypeScript programs.** Of 2,859 tests that a parser could refuse, `check` refuses 1,555 and Oxc's parser 1,336, all of them among
the 1,555. The others need scopes or types, or are wrong only in a comment for JSDoc.

**Real projects, compared with Oxc.** VS Code 1.105.0: 6,203 files, 4 differ, since they have two parameters with the same name in strict
code, which Oxc leaves to its second pass. A private project: 39,350 files, none differs.

**Damaged programs:** 467,900 in the last run, no crash and no access to memory that is not its own.

## What did not help

Percentages are the cycles for `typescript.js` compared with those of SWC Next, before and with the change. It is at 95 % now.

| Tried | Result |
| --- | --- |
| Finding the next token with masks of 64 bytes, with a table for each byte, or with a bitmap of a window | 31.8, 32.5 and 32.9 cycles for a token; names by a mask and the rest by a table need 26.9 |
| The same with a loop over the bytes of a name | 33.1 |
| Skipping the space in front of a token without a condition | 109 → 122 % |
| Skipping it at the end of the token before | 105 → 121 % |
| First an index of where all tokens start, as simdjson has it | 105 → 115 to 120 % |
| Words and signs in one way without conditions | 96 → 114 % |
| No counter for the depth | 3 % fewer instructions, the same time |
| Building small functions such as `leaf`, `close`, `accept` or `scan` into their callers | nothing that repeats |
| A copy of `next` in the 8 places that are run most | 1 to 2 % less time: taken. In more places, or in all of them: nothing more |
| Taking `?.`, templates, `!` and types out of the two busiest functions | nothing that repeats |
| Asking for `.` and `(` before the jump over a table that follows each value | nothing |
| In `check`: one condition for names and all other nodes instead of two | 3 to 4 % more for parsing and checking |
| Other settings of LLVM | 1 % at most |
| Building more functions into others in general | 3 to 10 % less time, but a program of 820 instead of 358 KB: not taken |
| Letting LLVM know from a run which way each condition goes | 82 to 91 % in four files, 76 % in `react.js`: Amy cannot do that yet, see [#31](https://github.com/gkio/amy-lang/issues/31) |

What helped in the language itself, for all programs: `amy_words`, `__rarely()` and `__inline()`, see
[ARCHITECTURE.md](../../ARCHITECTURE.md).
