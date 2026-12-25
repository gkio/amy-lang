# Sass in Amy

Compiles style sheets in Sass (`.scss`) to CSS. [AmyBuild](../amybuild) uses it, and it can be used alone:

```sh
amy build apps/sass/sass.amy -o sass
./sass main.scss > main.css
```

## How fast

550 style sheets of a private project, 513 kB, all in one process and on one thread, with reading the files. The best of 6 to 40 rounds on an
M1 Max that others used too, 25 December 2026:

| | |
| --- | ---: |
| **Amy** | **14 ms**, of which 3.2 ms are not reading |
| [grass](https://github.com/connorskees/grass) (Rust) | 60 ms |
| Dart Sass 1.108, native (`sass-embedded`) | 262 ms |
| Dart Sass 1.108, JavaScript (`sass`) | 281 ms |

The CSS of all 550 means the same as that of Dart Sass: compared after both went through Lightning CSS.

## Why

- **No tree of the result.** Others build one, since a rule can move out of another one. But CSS wants flat rules in the order of the text, so it is
  enough to know which blocks are open. `into` in `compile.amy` closes and opens what lies between those and the next property.
- **Most values have no Sass in them.** The parser finds that out once (`isRaw`), and they stay a piece of the text up to the result.
- **A sheet is parsed once**, however many use it. It never changes afterwards, so all processors can compile with it at the same time.

## The files

| | |
| --- | --- |
| `sheet.amy` | a parsed sheet: small nodes in one list that point into the text |
| `parse.amy` | from a text to a sheet |
| `value.amy` | numbers, lists, maps, what operators and functions make of them, and how they look in CSS |
| `selector.amy` | `&`, and rules inside of rules |
| `compile.amy` | runs a sheet and writes the CSS |
| `names.amy` | the files that `@use "a/b"` can mean |
| `sass.amy` | the command. Only this one touches files |

## What it knows

Rules in rules, `&`, `#{}`, variables with `!default` and `!global`, `@use` with `as` and `with`, `@forward`, `@import`, `@mixin`, `@include`, `@content`,
`@function`, `@if`, `@each`, `@for`, `@while`, `@at-root`, `@error`, lists, maps, sums with units, and the usual functions of `sass:math`, `sass:map`, `sass:list`
and `sass:string`.

**What is missing is an error with its line:** `@extend`, functions that calculate with colors such as `darken()`, `@forward` with `as`, `show` or `hide`,
`@include` with `using`, and the indented syntax.

**It is not yet all of Sass.** Of 3,219 cases of [sass-spec](https://github.com/sass/sass-spec), without those for the functions of its modules:

| | Cases |
| --- | ---: |
| the same as Dart Sass, or both refuse | 1,476 |
| an error, since something is missing | 436 |
| other CSS, more than half of it since `calc()` is left to the browser | 612 |
| takes what Dart Sass refuses | 695 |

So a few rare combinations give other CSS without an error: settings for a module that comes through `@import`, a `%placeholder` in `:is()`, and units
such as `1/px/rad`.

What is different on purpose:

- **`/` between variables is an error.** Sass 1 divides there and Sass 2 does not. Write `math.div(a, b)`. `font: 12px/16px` stays what it is.
- **`calc()` is left to the browser**, which gets `calc(32px - 15px)` and not `17px`. Queries inside of each other stay so too, instead of becoming one with `and`.
- Only comments that start with `/*!` stay.
