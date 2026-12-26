# Sass in Amy

Compiles style sheets in Sass (`.scss` and `.sass`) to CSS. [AmyBuild](../amybuild) uses it, and it can be used alone:

```sh
amy build apps/sass/sass.amy -o sass
./sass main.scss > main.css
./sass --load-path=node_modules main.scss > main.css
```

## How fast

550 style sheets of a private project, 513 kB, all in one process and on one thread, with reading the files. The best of 6 to 40 rounds on an
M1 Max that others used too, 25 December 2026, before the version with `@extend` and colors:

| | |
| --- | ---: |
| **Amy** | **14 ms**, of which 3.2 ms are not reading |
| [grass](https://github.com/connorskees/grass) (Rust) | 60 ms |
| Dart Sass 1.108, native (`sass-embedded`) | 262 ms |
| Dart Sass 1.108, JavaScript (`sass`) | 281 ms |

What it knows since then costs a little for sheets that do not need it. That version and this one in turns, three times the best of 40 rounds, 26 December 2026:

| | Before | Now |
| --- | ---: | ---: |
| 562 sheets of the same project | 12.7 to 13.1 ms | 14.4 to 14.6 ms |
| 140 sheets of Bootstrap, Bulma and Angular Material, four times each | 21.1 to 21.3 ms | 19.7 to 20.3 ms |
| 3 large sheets of plain CSS, 1.2 MB, with many `calc()` and `rgba()` that are calculated now | 5.1 to 5.4 ms | 7.1 to 7.4 ms |

## Why

- **No tree of the result.** Others build one, since a rule can move out of another one. But CSS wants flat rules in the order of the text, so it is
  enough to know which blocks are open. `output.amy` closes and opens what lies between those and the next property.
- **`@extend` only costs those who use it.** The output then remembers where each rule stands, and gets the selectors at the end.
- **Most values have no Sass in them.** The parser finds that out once (`isRaw`), and they stay a piece of the text up to the result.
- **A sheet is parsed once**, however many use it. It never changes afterwards, so all processors can compile with it at the same time.

## The files

| | |
| --- | --- |
| `sheet.amy` | a parsed sheet: small nodes in one list that point into the text |
| `parse.amy` | from a text to a sheet |
| `indented.amy` | from `.sass` to the same text with braces, on the same lines |
| `value.amy`, `number.amy`, `quote.amy`, `text.amy` | numbers, lists, maps, what operators make of them, and how they look in CSS |
| `color.amy` | colors, and the way from one space to another |
| `calc.amy` | `calc()`, `min()`, `clamp()` and so on |
| `functions.amy` | the functions of Sass itself |
| `selector.amy`, `selectors.amy` | `&`, rules inside of rules, and the functions of `sass:selector` |
| `extend.amy` | `@extend` |
| `media.amy` | queries inside of each other |
| `modules.amy` | the variables, functions and mixins of each file, and what it forwards |
| `output.amy` | the CSS, and which blocks of it are open |
| `compile.amy` | runs a sheet |
| `names.amy` | the files that `@use "a/b"` can mean |
| `address.amy` | `url()` from another folder |
| `sass.amy` | the command. Only this one touches files |

## What it knows

The whole language as Dart Sass 1.108.2 has it, in both syntaxes: `@use`, `@forward` with `as`, `show`, `hide` and `with`, `@import`, `@extend`, placeholders, `@content` with values and
`using`, `meta.load-css`, `@media` inside of each other, `calc()`, and the functions of `sass:color`, `sass:list`, `sass:map`, `sass:math`, `sass:meta`,
`sass:selector` and `sass:string`, also under their old names.

Bootstrap 5.3.9, Bulma 1.0.4 and 0.9.4 (`.sass`), Angular Material, USWDS, GOV.UK Frontend and Foundation become the same CSS as with Dart Sass, apart from spaces and
line breaks. Carbon does too, apart from an empty rule.

All 14,236 cases of [sass-spec](https://github.com/sass/sass-spec), compared with what Dart Sass 1.108.2 makes of them, since the cases are already ahead of it:

| | The language | Functions of the modules |
| --- | ---: | ---: |
| all | 5,281 | 8,955 |
| the same, or both refuse | 5,169 | 8,790 |
| the same only after both went through Lightning CSS | 43 | 98 |
| an error, since something is missing | 21 | 43 |
| other CSS | 33 | 18 |
| takes what Dart Sass refuses | 15 | 6 |

Against the expected results of the cases themselves, 4,993 and 8,113 are the same. An older version of this page counted only 3,219 of them.

**What is missing is an error with its line:** `meta.get-module()`, `meta.load()`, the mixin `meta.css`, and `meta.load-css()` with a name that is not written there in
quotes. There are no source maps, and the command only knows `--load-path`.

**Other CSS without an error** is left in rare places: some escapes in strings, units and names of rules such as `@\69 f`, functions with a vendor prefix and unusual signs in them, `if(css(...))` with unusual signs, the last digits of colors
far outside of their space, the order of selectors when rules extend each other in a circle, and `@media` directly in a step of `@keyframes`.

What is different on purpose:

- Only comments that start with `/*!` stay, and rules with nothing else in them go.
- Warnings about old syntax are not printed. `/` between variables divides, as in Dart Sass 1. Sass 2 will not, so `math.div(a, b)` is better.
- In AmyBuild, a `url()` counts from the file in which it stands, not from the sheet that uses that file. The command leaves it as it is.
