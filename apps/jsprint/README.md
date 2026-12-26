# Source maps

Leads places in made JavaScript and CSS back to the file that somebody wrote: reads maps (version 3, [ECMA-426](https://tc39.es/ecma426/)), asks them in both directions, joins
those of several steps, writes one, and puts the places into stacks. The printer for JavaScript (#278) will live here too.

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

- 10,000 random places in each direction in 9 maps of esbuild, TypeScript, Sass, Vite and the specification: all as in `@jridgewell/trace-mapping`.
- The 101 tests of [tc39/source-map-tests](https://github.com/tc39/source-map-tests): the 69 wrong maps are refused, the 32 others are read.
- Joined maps of two and three steps, 30,000 places: all as if one map were asked after the other. `@jridgewell/remapping` differs in 47 of them. There one step knows nothing, and it names the place before.

## Speed

The map of `typescript.js`, minified by esbuild: 14.3 MB with 696,000 marks. Best of 8 to 15 runs, three times over, M1 Max.

| | Amy | `oxc_sourcemap` | `sourcemap` (Rust) | `trace-mapping`, `remapping` |
| --- | --- | --- | --- | --- |
| Read | 20.4 ms | **17.4 to 17.7** | 28.8 to 29.1 | 34.6 to 35.1 |
| Write | **9.5 ms** | 9.6 to 9.8 | 19.6 to 19.8 | |
| Sort for the way back | **9.0 ms** | | | 36.4 to 39.9 |
| Join with a second map, 726,000 marks | **12 to 14 ms**, 49 to 53 with reading both files | | | 239 to 255, without the JSON |

A mark takes 20 bytes, and 4 more for the way back. Joining both maps from files of 14.3 and 7.3 MB takes 83 MB at most.
