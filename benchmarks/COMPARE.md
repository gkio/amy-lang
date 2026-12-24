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

## Against Bun, Rust, Blood, Go and Zig

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-average-dark.svg">
    <img alt="Bars with how long each language takes, where Amy is 1: Bun 4.18, Rust 2.67, Blood 1.99, Go 3.25 and Zig 1.93. The table below has the same numbers." src="../docs/images/compare-average-light.svg">
  </picture>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-languages-dark.svg">
    <img alt="Bars with the time of each program in Amy and in Bun, Rust, Blood, Go and Zig. The table below has the same numbers." src="../docs/images/compare-languages-light.svg">
  </picture>
</p>

<p align="center">
  <i>Shorter is better, and each program has its own scale. This is Amy as <code>amy build</code> makes it.<br>
  Bun 1.5.0, Rust 1.101.0, Blood 0.0.22, Go 1.26.4 and Zig 0.17.1 ran 3 times each.<br>
  The average is a geometric mean of these programs and not a general ranking.
  <a href="../BENCHMARKS.md#rules">Not every language does the same checks.</a></i>
</p>

<details>
<summary>The same numbers as a table</summary>

| | Before | Now | | Amy | Bun | Rust | Blood | Go | Zig |
| --- | ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Building 3 million texts | 58.8 ms | 58.2 ms | no clear change | 58.1 ms | 426 ms | 205 ms | 133 ms | 298 ms | 224 ms |
| Finding primes | 160 ms | 158 ms | same | 159 ms | 294 ms | 183 ms | 177 ms | 188 ms | 249 ms |
| Counting words | 49.7 ms | 49.4 ms | no clear change | 49.2 ms | 230 ms | 178 ms | 167 ms | 208 ms | 174 ms |
| Multiplying matrices | 65.4 ms | 65.2 ms | same | 67.1 ms | 246 ms | 375 ms | 501 ms | 351 ms | 238 ms |
| Sorting numbers | 384 ms | 385 ms | same | 390 ms | 626 ms | 381 ms | 415 ms | 447 ms | 414 ms |
| Searching and replacing | 138 ms | 138 ms | no clear change | 137 ms | 232 ms | 326 ms | 142 ms | 234 ms | 506 ms |
| Arithmetic | 97.6 ms | 98.2 ms | no clear change | 98.4 ms | 410 ms | 98.7 ms | 158 ms | 179 ms | 98.9 ms |
| Calling functions | 78.4 ms | 79.5 ms | no clear change | 76.1 ms | 189 ms | 80.7 ms | 136 ms | 143 ms | 76.6 ms |
| Printing 2 million lines | 35.5 ms | 36.2 ms | no clear change | 35.7 ms | 2114 ms | 1205 ms | 85.4 ms | 1582 ms | 44.2 ms |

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
