# Amy is 1.01× slower than before

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-dark.svg">
    <img alt="Bars with the time of each program now and before. The table below has the same numbers." src="../docs/images/compare-light.svg">
  </picture>
</p>

<p align="center">
  <i>Shorter is better. AMD EPYC 9V45 96-Core Processor, 24 December 2026, 15 runs each, before and now in turns.<br>
  Before is <code>0cfd03f</code>, now is <code>71089cd</code>.</i>
</p>

## Against Bun, Rust, Blood, Go and Zig

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-average-dark.svg">
    <img alt="Bars with how long each language takes, where Amy is 1: Bun 4.09, Rust 2.60, Blood 1.93, Go 3.23 and Zig 1.94. The table below has the same numbers." src="../docs/images/compare-average-light.svg">
  </picture>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-languages-dark.svg">
    <img alt="Bars with the time of each program in Amy, in Amy before, and in Bun, Rust, Blood, Go and Zig. The table below has the same numbers." src="../docs/images/compare-languages-light.svg">
  </picture>
</p>

<p align="center">
  <i>Shorter is better, and each program has its own scale.<br>
  Bun 1.5.0, Rust 1.101.0, Blood 0.0.22, Go 1.26.4 and Zig 0.17.1 ran 3 times each.<br>
  The average is a geometric mean of these programs and not a general ranking.
  <a href="../BENCHMARKS.md#rules">Not every language does the same checks.</a></i>
</p>

<details>
<summary>The same numbers as a table</summary>

| | Before | Now | | Bun | Rust | Blood | Go | Zig |
| --- | ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| Printing 2 million lines | 39.4 ms | 36.3 ms | 1.08× faster | 2146 ms | 1254 ms | 88.3 ms | 1714 ms | 54.8 ms |
| Sorting numbers | 394 ms | 388 ms | no clear change | 622 ms | 375 ms | 410 ms | 431 ms | 416 ms |
| Searching and replacing | 142 ms | 141 ms | no clear change | 239 ms | 331 ms | 142 ms | 250 ms | 529 ms |
| Counting words | 49.7 ms | 49.1 ms | no clear change | 230 ms | 175 ms | 167 ms | 213 ms | 178 ms |
| Arithmetic | 98.8 ms | 98.8 ms | same | 410 ms | 98.8 ms | 156 ms | 180 ms | 99.3 ms |
| Calling functions | 80.4 ms | 80.5 ms | same | 190 ms | 80.6 ms | 137 ms | 143 ms | 76.9 ms |
| Multiplying matrices | 64.4 ms | 66.1 ms | 1.03× slower | 263 ms | 385 ms | 512 ms | 357 ms | 241 ms |
| Building 3 million texts | 60.0 ms | 65.6 ms | 1.09× slower | 429 ms | 209 ms | 135 ms | 312 ms | 236 ms |
| Finding primes | 160 ms | 176 ms | 1.10× slower | 294 ms | 182 ms | 178 ms | 198 ms | 253 ms |

</details>
