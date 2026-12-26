# Problems

Shows what is wrong in a file: to people, to CI and to other programs. A tool hands over problems with places in bytes. This module sorts them, works
out lines and columns, and prints them. [AmyRepo](../amyrepo/README.md) uses it, and [AmyBrew](../amybrew/README.md) its lines.

```
error unused-variable: `total` is never used
  ╭─ src/cart.ts:2:7
1 │ function sum(items) {
2 │   let total = 0
  ·       ^^^^^ declared here
3 │   return items.length
4 │ }
  ╰─ help: delete it, or start its name with _

1 error in 1 file
```

## Use

```ts
import { Format, planFor } from "../problems/plan"
import { Level, Problem } from "../problems/problem"
import { readFromDisk, show } from "../problems/show"

const problems: Problem[] = [{
  level: Level.Error, code: "unused-variable", message: "`total` is never used",
  file: "src/cart.ts", start: 28, end: 33, label: "declared here", help: "delete it, or start its name with _"
}]
const counts = show(problems, planFor(Format.Full), path => readFromDisk(path), part => { try { writeOutput(part) } catch { } })
quit(counts.errors > 0 ? 1 : 0)
```

- `problem.amy` says what a problem can have: more places, also in other files, a link, and changes that repair it.
- A tool that has a file in memory, such as an editor, gives its text with `read`. Many threads call it, and only for files that are shown.
- `planFor(format, "always", 2)` is for `--color=always` and the output for errors.
- `lines.amy` can be used alone: `lineOf(text, at)` for one question, `Lines` for many.

## Formats

| Name | For | What it looks like |
| --- | --- | --- |
| `full` | people | as above. At most 100, or `limit`; the last line counts all |
| `lines` | `grep`, editors, language models | `src/cart.ts:2:7: error unused-variable: … (help: …)` |
| `json` | programs | one object, see below |
| `github` | GitHub Actions | notes at the lines of a pull request |

In GitHub Actions, `full` adds the notes by itself. GitHub shows ten errors and ten warnings of each step. Another format gets a function in `formats.amy`
and a name in `plan.amy`.

**JSON:** `{"version":1,"problems":[…],"errors":1,"warnings":0,"notes":0}`. Fields are only ever added, and `version` changes if one gets another meaning. A problem has
`level` (`error`, `warning` or `note`) and `message`, and if they are known `code`, `file`, `label`, `help`, `link`, `start`, `end`, `line` (if only that is
known), `places` (`file`, `start`, `end`, `label`) and `fixes` (`title`, and `changes` with `start`, `end`, `text`). `start` and `end` have

| | |
| --- | --- |
| `offset` | bytes from the start of the file, from 0 |
| `line` | from 1. `\n`, `\r\n` and a `\r` alone end a line |
| `column` | characters, from 1, as in the other formats for people |
| `byteColumn`, `utf16Column` | bytes, and UTF-16 units as in JavaScript, LSP and GitHub, from 1 |

## What it takes care of

- **The same order each time**, by file and place, whoever found it first. What is reported twice is shown once.
- **Nothing in a file can command the terminal:** `ESC` is `␛`, and what hides or turns letters around is shown as `<U+202E>`.
- **Marks stand right** behind tabs, `日本` and emoji of several characters. `widths.py` makes the table from Unicode 18. Terminals differ for some emoji.
- **Long lines** are cut around the marks.
- **Color** only in a terminal. `FORCE_COLOR` counts before `NO_COLOR`, as in Node. Paths are links in iTerm2, WezTerm, kitty, Ghostty, Warp, Zed, Alacritty
  and those with VTE. VS Code finds `file:line:column` by itself.

## Speed

100,000 problems in 1,000 files of 25 KB, sorted and printed with the code around each into a file, 38 MB:

| | 10 threads | 1 thread | Peak of memory |
| --- | ---: | ---: | ---: |
| **This module** | 30 ms | 127 ms | 36 MB |
| [codespan-reporting](https://github.com/brendanzab/codespan) 0.13.1 | 103 ms | 461 ms | 10 MB |
| [annotate-snippets](https://github.com/rust-lang/annotate-snippets-rs) 0.12.18, as in rustc | 219 ms | 742 ms | 12 MB |

<sub>Medians of 3 rounds in turns on an M1 Max that others used too. The two in Rust get rayon, and 16 bytes for each problem with all texts as constants. Ours gets whole problems, which are 28 of the 36 MB.
annotate-snippets only gets the lines around. [How to run it](../../benchmarks/problems).</sub>

`lines` takes 22 ms, `json` 26, `github` 25, and `full` with a limit of 100 5 ms, since only files that are shown are read. The memory beyond the problems does not
grow with the files: 4,096 problems are put into text at a time, while the ones before are written.
