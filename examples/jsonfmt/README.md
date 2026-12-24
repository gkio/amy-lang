# amyjsonfmt

Formats JSON, written in Amy. It changes the spaces between the parts of a text and nothing else: keys stay in their
order, also those that occur twice, and numbers and texts stay as they were written.

```sh
amy build examples/jsonfmt/main.amy -o amyjsonfmt
amyjsonfmt data.json                 # each entry on a line of its own, as JSON.stringify(value, null, 2)
amyjsonfmt --width 80 data.json      # as much on a line as fits, as Oxfmt does
amyjsonfmt --biome 80 data.json      # the same with the rules of Biome
curl … | amyjsonfmt                  # without a file, from standard input
amyjsonfmt --write *.json            # changes these files, several at once; with --width and --biome as well
```

The result goes to standard output, with line feeds and one of them at the end. If the input is not JSON, nothing is
written, the exit status is 1, and standard error has the reason with its line and column.

Only `--write` changes files, on all processors or as many threads as `AMY_WORKERS` says. One that is not JSON or cannot be
written stays as it was, and the others are still formatted. Files keep their permissions and links, and those that are
formatted already are not touched. What a longer result adds is written first, so that a full disk is noticed while the old
text is still there. Only if the program is killed or the computer stops in the middle of writing, a file can be left with
a part of both.

In a program: `format(text, { width: 80, biome: false })` in `parallel.amy` returns the texts that make up the result.
`expand(text)` and `wrap(text, 80)` do the same on one thread and return one text.

| File | |
| --- | --- |
| `main.amy` | the command |
| `parallel.amy` | cuts long texts into parts and formats them on all processors |
| `files.amy` | formats files in place, several at once |
| `expand.amy`, `wrap.amy` | the two layouts; each goes through the text once and needs no tree |
| `index.amy` | where all parts of a text start, 64 bytes at a time; for `expand.amy` |
| `scan.amy` | where the parts of a JSON text end, and what is wrong with it |
| `write.amy` | what both layouts write |
| `widths.amy` | how many columns characters take |

## What it accepts

RFC 8259 in UTF-8, and nothing else: no comments, no commas at the end, no mark at the start. Where the RFC leaves a
choice (`check.py suite` lists what that means for each file of JSONTestSuite):

- Numbers of any size and precision are accepted, since they are only copied.
- `\uD800` without its other half is accepted, since it is only copied. Bytes that are not UTF-8 are errors.
- Keys that occur twice stay.
- More than 1024 objects and arrays in each other are an error. Each level makes every line inside of it longer, so a
  small text could fill the memory without a limit.

The result is at most about as long as the input plus two spaces for each level on each line. In the layouts with a
width, a text can be read again if it does not fit on the line, in the worst case half as often as the line has columns.

## Where the layouts differ from others

- `--width` does what Oxfmt 0.84.0 does, `--biome` what Biome 2.6.12 does, but both leave numbers as they are, while
  those write `1.0E+5` as `1.0e5` or in a similar way.
- Prettier 3.10.3 keeps empty lines in a few more places than Oxfmt, for example in front of a comma.
- Oxfmt counts one column less for a letter pair of Khmer with a sign between them, and for symbols such as ⌚ followed by
  the mark that they shall not be a picture (U+FE0E).
