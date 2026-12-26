# Amy is as fast as before

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-dark.svg">
    <img alt="Bars with the time of each program now and before. The table below has the same numbers." src="../docs/images/compare-light.svg">
  </picture>
</p>

<p align="center">
  <i>Shorter is better. AMD EPYC 9V45 96-Core Processor, 24 December 2026, 15 runs each, before and now in turns.<br>
  Before is <code>71089cd</code>, now is <code>1edc0e9</code>.<br>
  Both have functions and loops at multiples of 64 bytes, so that code which only moved does not count as a change.</i>
</p>

How it compares with Rust, C++, Zig, Nim, Go and others is measured once in a while: [the page](https://gkio.github.io/amy-lang/languages.html).

<details>
<summary>The same numbers as a table</summary>

| | Before | Now | |
| --- | ---: | ---: | --- |
| Building 3 million texts | 58.8 ms | 58.2 ms | no clear change |
| Finding primes | 160 ms | 158 ms | same |
| Counting words | 49.7 ms | 49.4 ms | no clear change |
| Multiplying matrices | 65.4 ms | 65.2 ms | same |
| Sorting numbers | 384 ms | 385 ms | same |
| Searching and replacing | 138 ms | 138 ms | no clear change |
| Arithmetic | 97.6 ms | 98.2 ms | no clear change |
| Calling functions | 78.4 ms | 79.5 ms | no clear change |
| Printing 2 million lines | 35.5 ms | 36.2 ms | no clear change |

</details>

## Instructions

0 of 15 programs run more instructions than before, and 3 fewer. Before is <code>71089cd</code>. More instructions are not always slower, but worth a look.

| | Before | Now | |
| --- | ---: | ---: | ---: |
| Searching and replacing | 398.0 M | 400.1 M | same |
| Multiplying matrices | 1,587.7 M | 1,587.8 M | same |
| Counting words | 155.9 M | 155.9 M | same |
| Printing 2 million lines | 392.0 M | 392.0 M | same |
| Finding primes | 2,377.0 M | 2,377.0 M | same |
| Building 3 million texts | 623.2 M | 623.2 M | same |
| Sorting numbers | 1,371.8 M | 1,371.8 M | same |
| Calling functions | 1,343.2 M | 1,343.2 M | same |
| Arithmetic | 1,196.1 M | 1,196.1 M | same |
| Writing `canada` | 641.1 M | 641.1 M | same |
| Reading `canada` | 932.1 M | 931.5 M | same |
| Writing `twitter` | 27.8 M | 27.7 M | same |
| Writing `citm_catalog` | 48.8 M | 48.3 M | -1.1% |
| Reading `twitter` | 85.8 M | 83.4 M | -2.7% |
| Reading `citm_catalog` | 174.7 M | 163.6 M | -6.4% |
