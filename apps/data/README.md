# Data files

Reads JSON, JSON with comments and YAML 1.2 into one tree in which each value knows where it stands, and changes single values without touching the rest. For other programs to import: AmyRepo, AmyBrew and AmyCalls read their files with it.

```ts
import { readYaml } from "../data/yaml"

const data = readYaml(try readFile("pnpm-workspace.yaml"))
if (data.mistakes.length > 0) print(data.said())      // line 3, column 1: a tab cannot indent
const second = data.at(["packages", 1])               // 0 if there is none
print(data.text(second))                              // apps/*
print(data.start(second))                             // the byte where it stands
```

`readJson(text)` follows the standard, and `readJson(text, WITH_COMMENTS)` also takes comments and commas at the end, as in `tsconfig.json`. For known fields, `JSON.parse<T>` of the standard library is faster and simpler.

- **Values:** `kind`, `text`, `number`, `isTrue`, `items`, `pairs` and `get`. Numbers keep their text, so `1.10` and `9007199254740993` stay what they are. A text without escapes is a part of the file and no copy.
- **Places:** `start` and `end` in bytes, for keys too. `apps/problems` turns them into lines and columns and shows them. All comments are in `comments`.
- **Mistakes:** JSON goes on where it is clear what was meant, and names up to 100. YAML stops at the first one. The tree is whole in both cases, with what was understood.
- **The same key twice** is no mistake. `doubles()` names both places, and `get` takes the last one, as JavaScript does.
- **YAML:** `on`, `yes` and `no` are texts. An alias leads to its node, which is never copied, and one that contains itself is a mistake. `merged(node)` has the keys with those of `<<`, which nobody else sees. `style`, `anchor` and `tag`
  say how a value was written, and `source` has its signs, such as `|-`.
- **Depth:** nothing calls itself, so a million `[` cannot crash it.

One thing is allowed that YAML forbids, since `yaml`, js-yaml and many files do it: the last bracket can stand in the column of its key.

## Changing values

```ts
import { replaceFile } from "fs"
import { Edit } from "../data/edit"

let edit = try Edit.yaml(try readFile(path))          // or Edit.json(text), Edit.json(text, WITH_COMMENTS)
try edit.set(["catalog", "react"], "^19.0.0")
try replaceFile(path, try edit.done())
```

Comments, order, indent, quotes, empty lines and line ends stay. With this file:

```yaml
packages:
  - 'apps/*'
  - 'tools/*' # small ones

catalog:
  # must stay at 18
  react: ^18.0.0 # see #12
  vite: ^8.0.0
```

| Change | What is different |
| --- | --- |
| `set(["catalog", "react"], "^19.0.0")` | `react: ^19.0.0 # see #12` |
| `set(["catalog", "typescript"], "^7.0.0", { isSorted: true })` | `typescript: ^7.0.0` between `react` and `vite` |
| `set(["catalog", "zod"], "4", { behind: "react" })` | `zod: '4'` behind `react`, with quotes, since it is a text |
| `put(["overrides"], "{\"left-pad\": \"1.3.0\"}")` | an empty line, `overrides:` and `left-pad: 1.3.0` at the end. `put` takes any value as JSON |
| `insert(["packages", 1], "\"docs\"")` | `- 'docs'` between the two, with quotes like its neighbours |
| `remove(["catalog", "react"])` | the line and the comment above it are gone |
| `rename(["catalog", "vite"], "rolldown")` | `rolldown: ^8.0.0` in the same place |

- **Any number of changes, in any order.** `done` writes them all at once. If they change nothing, it returns the same bytes.
- **`put` on a value that is there** only changes what differs, so the comments in the rest of it stay.
- **An alias:** what others use through `*name` is not changed. The error `SHARED` names both places. Giving the alias itself another value is fine.
- **Never a broken file:** `done` reads its result again and compares every value with what was wanted. If anything differs, it fails with `NOT_POSSIBLE` and names the place.
- **`replaceFile`** of the standard library swaps the file as a whole, so nobody ever sees half of it. Its rights and links stay.

## Checked against others

`benchmarks/data/conform.py`, `events.amy` and `damage.amy`:

- **yaml-test-suite:** all 402. The 307 valid ones give the expected events, with anchors, tags and the way each value is written, and the 95 wrong ones are refused.
- **JSONTestSuite:** all 95 files with `y_` are read, all 188 with `n_` refused.
- **Real files:** 6,988 of YAML from Linux, VS Code, Vite and Astro give the same as `yaml`, and 3,855 of JSON the same as `JSON.parse` and `jsonc-parser`, or are refused by both.
- **Damaged files:** 240,000 made from both suites and real files. None crashed it, also not with `--sanitize`, and every tree was whole.
- **Changes:** `edits.amy` makes 860,000 in both suites and all real files up to 60 KB. A value set to itself gives the same bytes, and another text only changes the lines of its value. Then keys and items are added and removed, also many at once. One
  of these was refused: with two `|+` texts in a row, the second cannot go while something new comes right behind it.

## Speed

Best of 20, three times in turns, M1 Max, one thread (`benchmarks/data/speed.amy`). Node, Bun and js-yaml: best of 5 to 10. `yaml`: best of 3, once.

| | Six `package-lock.json` in one, 6.8 MB | `pnpm-lock.yaml` of Nx, 2.1 MB | A source map with 5 MB of source text |
| --- | --- | --- | --- |
| **Amy** | **2.8 to 2.9 ms** | **3.4 ms** | 6.1 ms |
| simd-json 0.14, tape | 3.8 | | 5.2 to 5.4 |
| sonic-rs 0.5 | 4.0 | | **3.4** |
| Bun 1.5 | 10.7 to 10.8 | 15.6 to 15.7 | |
| Node 26, `JSON.parse` | 17.1 to 17.7 | | |
| serde_json 1.0 | 18.6 to 18.7 | | 4.0 |
| saphyr 0.0.6 | | 29.4 to 29.7 | |
| js-yaml 5.6 | | 31.8 to 36.5 | |
| `yaml` 2.9 | | 550 | |

No single `package-lock.json` of 5 MB was at hand, so these are six real ones in one object. They do not all do the same: `JSON.parse`, serde_json, js-yaml and Bun make values and forget the places, and `yaml` keeps every space.

A value takes 16 bytes. The lockfiles need 8 MB and 2 MB beside their text, in 10 allocations. Where a text is full of escapes, sonic-rs and serde_json are faster. JSON with comments or mistakes takes a slower way, about 650 MB in a second.

One change, with reading the file, writing it and checking the result (`benchmarks/data/edit.amy`, best of 20 to 2,000, three times):

| | Vite's `package.json`, 3 KB | Vite's `pnpm-workspace.yaml`, 2 KB | The 6.8 MB of JSON | The 2.1 MB of YAML |
| --- | --- | --- | --- | --- |
| **Amy** | **5 µs** | **11 µs** | **11 ms** | **9 ms** |
| `JSON.parse` and `JSON.stringify`, which lose the layout | 7 to 8 | | 31 to 33 | |
| jsonc-parser 3.3, without a check | 27 | | 83 to 86 | |
| `yaml` 2.9 | | 422 to 430 | | |

Not here yet: AmyBuild still reads JSON as JavaScript. It changes over when its new names have landed.
