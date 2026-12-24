# Amy is 1.36× faster than before

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-dark.svg">
    <img alt="Bars with the time of each program now and before. The table below has the same numbers." src="../docs/images/compare-light.svg">
  </picture>
</p>

<p align="center">
  <i>Shorter is better. AMD EPYC 9V74 80-Core Processor, 24 December 2026, 15 runs each, before and now in turns.<br>
  Before is <code>d5b5d03</code>, now is <code>0cfd03f</code>.</i>
</p>

## Against Bun, Rust, Blood, Go and Zig

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-average-dark.svg">
    <img alt="Bars with how long each language takes, where Amy is 1: Bun 4.46, Rust 2.81, Blood 2.00, Go 3.48 and Zig 1.93. The table below has the same numbers." src="../docs/images/compare-average-light.svg">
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
| Building 3 million texts | 185 ms | 72.1 ms | 2.56× faster | 531 ms | 279 ms | 171 ms | 408 ms | 221 ms |
| Counting words | 135 ms | 58.5 ms | 2.31× faster | 280 ms | 208 ms | 175 ms | 262 ms | 211 ms |
| Searching and replacing | 274 ms | 170 ms | 1.61× faster | 277 ms | 410 ms | 163 ms | 278 ms | 662 ms |
| Printing 2 million lines | 58.7 ms | 45.2 ms | 1.30× faster | 2909 ms | 1624 ms | 126 ms | 1974 ms | 53.9 ms |
| Calling functions | 104 ms | 90.6 ms | 1.15× faster | 251 ms | 104 ms | 160 ms | 197 ms | 104 ms |
| Finding primes | 220 ms | 208 ms | 1.06× faster | 467 ms | 247 ms | 226 ms | 298 ms | 341 ms |
| Multiplying matrices | 89.4 ms | 85.6 ms | 1.04× faster | 384 ms | 576 ms | 733 ms | 595 ms | 350 ms |
| Sorting numbers | 430 ms | 418 ms | 1.03× faster | 758 ms | 408 ms | 443 ms | 497 ms | 400 ms |
| Arithmetic | 112 ms | 113 ms | same | 422 ms | 113 ms | 177 ms | 181 ms | 113 ms |

</details>
