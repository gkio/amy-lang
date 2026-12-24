# Amy is 1.37× faster than before

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-dark.svg">
    <img alt="Bars with the time of each program now and before. The table below has the same numbers." src="../docs/images/compare-light.svg">
  </picture>
</p>

<p align="center">
  <i>Shorter is better. Apple M1 Max, 24 December 2026, 15 runs each, before and now in turns.<br>
  Before is <code>d5b5d03</code>, now is <code>bad732a</code>.</i>
</p>

## Against Bun, Rust, Blood, Go and Zig

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/compare-average-dark.svg">
    <img alt="Bars with how long each language takes, where Amy is 1: Bun 4.59, Rust 3.31, Blood 2.26, Go 3.91 and Zig 2.49. The table below has the same numbers." src="../docs/images/compare-average-light.svg">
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
  Bun 1.5.0, Rust 1.100.0, Blood 0.0.22, Go 1.26.4 and Zig 0.17.1 ran 3 times each.<br>
  The average is a geometric mean of these programs and not a general ranking.
  <a href="../BENCHMARKS.md#rules">Not every language does the same checks.</a></i>
</p>

<details>
<summary>The same numbers as a table</summary>

| | Before | Now | | Bun | Rust | Blood | Go | Zig |
| --- | ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| Counting words | 62.1 ms | 25.7 ms | 2.42× faster | 241 ms | 164 ms | 166 ms | 228 ms | 172 ms |
| Building 3 million texts | 94.2 ms | 42.5 ms | 2.22× faster | 261 ms | 229 ms | 111 ms | 273 ms | 186 ms |
| Searching and replacing | 157 ms | 74.3 ms | 2.11× faster | 198 ms | 255 ms | 83.2 ms | 256 ms | 668 ms |
| Multiplying matrices | 57.9 ms | 47.5 ms | 1.22× faster | 388 ms | 541 ms | 675 ms | 713 ms | 463 ms |
| Finding primes | 230 ms | 193 ms | 1.19× faster | 310 ms | 222 ms | 268 ms | 240 ms | 245 ms |
| Sorting numbers | 389 ms | 381 ms | 1.02× faster | 723 ms | 382 ms | 390 ms | 419 ms | 389 ms |
| Calling functions | 121 ms | 121 ms | same | 218 ms | 126 ms | 161 ms | 159 ms | 126 ms |
| Arithmetic | 137 ms | 137 ms | same | 499 ms | 141 ms | 196 ms | 201 ms | 138 ms |
| Printing 2 million lines | 40.5 ms | 41.2 ms | no clear change | 1490 ms | 1192 ms | 88.5 ms | 1142 ms | 43.4 ms |

</details>
