# Changes to JavaScript, and source maps

Leads places in made JavaScript and CSS back to the file that somebody wrote: reads maps (version 3, [ECMA-426](https://tc39.es/ecma426/)), asks them in both directions, joins
those of several steps, writes one, and puts the places into stacks. And changes JavaScript and TypeScript: a tool says what goes where, and gets the new text with an exact map.

```ts
import { mapFor } from "../jsprint/address"
import { Maps } from "../jsprint/stack"
import { chained } from "../jsprint/steps"

const map = try mapFor(text, "/work/dist/app.js")   // what `//# sourceMappingURL=` says, or null
if (map != null) {
  const place = map.find(0, 18420)                  // { source: "/work/src/App.vue", line: 11, column: 4, name: "total" }
}

// The maps of two plugins, the first one first.
let broken: string[] = []
const whole = chained([{ plugin: "vue", map: first }, { plugin: "minify", map: second }], "/work/src/App.vue", mut broken)

let maps = Maps.of([["http://localhost:5173/", "/work/dist/"]])
print(maps.stack(error.stack))
```

## Changing code

```ts
import { Changes, write } from "../jsprint/change"

let changes = Changes.empty()
changes.code(tree, node, "$1 != null ? $1 : $2", [left, right])   // for `a ?? b`, with all changes in both parts
changes.moveBefore(tree, mock, firstImport)                       // a statement, in a line of its own
changes.replace(120, 125, "total")                                // by place, in bytes

const { text, map } = try write(tree, changes, { minify: true, path: "src/app.js" })
```

**By place**, as in `magic-string`: `replace`, `remove`, `before`, `after`, `wrap` and `move`. What is put in is written as it is.

- Two changes that overlap are an error that names both places (`OVERLAP`), unless one contains the other. If both have the same range, the later one is outside.
- At one place, first comes what was put `after` something, then what was moved there, then what was put `before` something, each in the order of the calls. Text at the edge of a range stays if the range is
  replaced, and goes along if it is moved.
- Moving something into itself, or to where nothing is left, is an error (`NO_PLACE`), so no code gets lost.

**By node**: `code` replaces an expression or a statement. The new code is read once and has to be right, or the program stops. `$1` can be used several times or not at all. All that the place needs is added:

- brackets, as in `(a, b)` as an argument, `(() => {})()`, `(-1) ** 2`, `(a ?? b) || c`, `(a?.b).c`, `new (a())()`, `({}).a` at the start of a statement, or `in` in the head of a `for`;
- braces for several statements behind `if`, and for an `if` in front of `else`; `{ a: b }` for `{ a }`, and `a as b` in imports and exports;
- a space between words or signs that would become one, and a `;` where a statement would go on with the one before.

Without `minify`, all that nobody changed stays as it was. With it, spaces and comments go, but not those of licences and `/* @__PURE__ */`. With `inPage`, `</script` in a text becomes `\x3C/script`; where that is not
possible, as in a tagged template, it is an error (`IN_PAGE`).

**The map** has a mark for each word and each group of signs, also in what was moved. New code leads to what it replaced, and names that changed are in it. `Pieces` makes one map for several texts behind each other, such as
those of a bundle. `Names.of(model).take("sum")` gives a name that clashes with nothing in the file.

Behind `as T`, `satisfies T` and `f<T>` brackets are added wherever something follows, also where they could be left out.

## Reading maps

**Lines and columns begin with 0**, as in the maps, and columns count UTF-16 units. Only the text of a stack begins with 1.

| | |
| --- | --- |
| `readMap(text, path)` | `sections`, `sourceRoot`, `ignoreList` and `)]}'` in front too. Paths of sources begin where the map is. A wrong map fails with `BAD_MAP`, its file and the place in `mappings` |
| `mapFor(text, path)` | the last comment that names a map: `data:`, or a file beside it. One in the network is not loaded |
| `map.find(line, column)` | the mark there or the closest one before it in the same line, or `null` |
| `map.made(source, line, column)` | the other way, for coverage and breakpoints. Sorts the marks the first time |
| `map.write(folder)` | the text of a map, with paths from `folder` on |
| `chained(steps, path, mut broken)` | one map for all steps. The name of the earliest step counts. After a step without a map nothing is known, and `broken` names its plugin once |
| `joinedMap(outer, inners, which)` | one step, with a map for each source |
| `Maps.stack(text)` | stacks of Node, Bun, browsers. Each map is read when a line needs it. Other lines stay as they are |

## Checked against others

- Written without spaces and read again, these give the same tree (`benchmarks/jsprint/conform.py`): all 47,812 programs of Test262, 39 of acorn-jsx, 13,579 files of TypeScript's tests, and 22,118 files of VS Code, Vite, Astro and packages
  of npm.
- 119 expressions in 142 places, as new code and as a part of new code, 123,352 in all (`benchmarks/jsprint/places.amy`): each time the program that one gets with brackets around the expression, and no brackets that are not needed.
- The maps of three files with up to 11,251 changes, 1.4 million marks: each leads to the same text on both sides or belongs to new code, says `@jridgewell/trace-mapping` (`benchmarks/jsprint/maps.amy`, `maps.cjs`).
- 10,000 random places in each direction in 9 maps of esbuild, TypeScript, Sass, Vite and the specification: all as in `@jridgewell/trace-mapping`.
- The 101 tests of [tc39/source-map-tests](https://github.com/tc39/source-map-tests): the 69 wrong maps are refused, the 32 others are read.
- Joined maps of two and three steps, 30,000 places: all as if one map were asked after the other. `@jridgewell/remapping` differs in 47 of them. There one step knows nothing, and it names the place before.

## Speed

Writing `typescript.js`, 9.1 MB, from its tree. Best of 10, three times in turns, M1 Max, one thread (`benchmarks/jsprint/speed.amy`).

| | Amy | Oxc's code generator |
| --- | --- | --- |
| As it was | **0.3 ms** | 15.7 to 16.7, in its own layout |
| As it was, with a map | **6.8 to 7.0 ms** | 32.4 |
| Without spaces | 12.0 ms | 11.8 to 11.9 |
| Without spaces, with a map | **18.2 to 18.3 ms** | 25.3 to 25.4 |
| 575 changes by node, without spaces, with a map | 24.4 to 24.9 ms | |

Beside the tree it takes 8 MB, mostly for the text, and 45 MB with a map. esbuild needs 262 ms without spaces and 349 with a map, but that includes reading the file and handing it over.

Reading maps: the one of `typescript.js`, minified by esbuild: 14.3 MB with 696,000 marks. Best of 8 to 15 runs, three times over, M1 Max.

| | Amy | `oxc_sourcemap` | `sourcemap` (Rust) | `trace-mapping`, `remapping` |
| --- | --- | --- | --- | --- |
| Read | 20.4 ms | **17.4 to 17.7** | 28.8 to 29.1 | 34.6 to 35.1 |
| Write | **9.5 ms** | 9.6 to 9.8 | 19.6 to 19.8 | |
| Sort for the way back | **9.0 ms** | | | 36.4 to 39.9 |
| Join with a second map, 726,000 marks | **12 to 14 ms**, 49 to 53 with reading both files | | | 239 to 255, without the JSON |

A mark takes 20 bytes, and 4 more for the way back. Joining both maps from files of 14.3 and 7.3 MB takes 83 MB at most.

Not here yet: AmyBuild still has its own printer and its own two ways to write maps. It changes over when its new names have landed.
