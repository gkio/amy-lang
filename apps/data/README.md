# Data files

Reads JSON, JSON with comments and YAML 1.2 into one tree in which each value knows where it stands. For other programs to import: AmyRepo, AmyBrew and AmyCalls read their files with it.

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

## Checked against others

`benchmarks/data/conform.py`, `events.amy` and `damage.amy`:

- **yaml-test-suite:** all 402. The 307 valid ones give the expected events, with anchors, tags and the way each value is written, and the 95 wrong ones are refused.
- **JSONTestSuite:** all 95 files with `y_` are read, all 188 with `n_` refused.
- **Real files:** 6,988 of YAML from Linux, VS Code, Vite and Astro give the same as `yaml`, and 3,855 of JSON the same as `JSON.parse` and `jsonc-parser`, or are refused by both.
- **Damaged files:** 240,000 made from both suites and real files. None crashed it, also not with `--sanitize`, and every tree was whole.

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

Not here yet: AmyBuild still reads JSON as JavaScript. It changes over when its new names have landed.
