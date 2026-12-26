# Resolve

Finds the file that a name in an `import`, `require` or `@import` means, as Node, bundlers and TypeScript do, and says why there is none. Many threads can ask at once.
[AmyCalls](../calls/README.md) uses it.

```ts
import { Answer, Resolver, Way, forBrowser } from "../resolve/resolve"
import { TypeRules } from "../resolve/types"
import { whyMissing } from "../resolve/why"

let resolver = new Resolver(forBrowser())
const found = resolver.find("/work/src/a.ts", "react", Way.Import)
if (found.answer == Answer.File) print(found.path)
else if (found.answer == Answer.Missing) print(whyMissing(resolver, "/work/src/a.ts", "react", Way.Import).message)

print(resolver.types("/work/src/a.ts", "react", Way.Import, {} as TypeRules).path)   // …/@types/react/index.d.ts
resolver.forget(["/work/node_modules/react"])                                        // it was changed on the disk
```

- `find` answers with a file without links in its path, a part of Node or Bun (`node:fs`), an address (`https://…`, `virtual:…`), `Empty` for `"browser": { "fs": false }`, or `Missing` with a
  `reason`. `query` has what stood behind the name, such as `?url`.
- `whyMissing` gives a [problem](../problems/README.md) with the place in the `package.json` that decided, and what helps.
- `trace` lists all files that an answer depends on, and all places where nothing was. If one of them changes, so can the answer: watch these, and pass what changed to `forget`.

## Which rules hold

| | `forNode()` | `forBrowser()` | `types` |
| --- | --- | --- | --- |
| like | Node 26 | Vite 8 | TypeScript 5.9, `bundler` or, with `isNode`, `nodenext` |
| `exports`, `imports`, own name, `*`, `null`, lists | yes | yes, also folders with `/` | yes, and the first target that has a file |
| conditions | `node`, `module-sync` | `browser`, `module`, `development` | `types`, with `types@>=5.0`; `node` with `isNode` |
| names without an ending, folders | only `require` | yes | yes, but not for `import` with `isNode` |
| `main`, `module`, `browser` | `main` | all three | `types`, `typings`, `typesVersions`, `main`, `@types` |
| `tsconfig.json`: `paths`, `baseUrl`, `rootDirs`, `extends`, `references`, `customConditions` | no | yes | yes, and `typeRoots`, `outDir` |

`import`, `require` or `style` is added by how a file asks. `Options` can change each of these, and has `alias`, `dedupe`, `keepsLinks`, `packages` (parts of the project that need no `node_modules`) and
`files` (a list instead of the disk). Each file gets the `tsconfig.json` that has it, also among those it refers to.

- **Left to the caller:** what a browser gets for `node:fs`, what a virtual name stands for, and that a missing package can be optional. Vite has an answer for each.
- **Not supported:** Yarn Plug'n'Play. The message says so, and how to turn it off.

## Is it right?

`benchmarks/resolve/compare.mjs` asks the originals about each import of three projects: Vite (pnpm), Playwright (npm) and Nx (`references` to 248 configs), 36,073 imports together.

| | Same | The others |
| --- | ---: | --- |
| Node 26.15 | 36,073 | |
| TypeScript 5.9.3, `nodenext` | 36,073 | |
| oxc-resolver, as Vite sets it | 36,027 | addresses, and 4 packages with the name of a part of Node, which come first here as in Vite |

TypeScript's own lists agree with the config of each of the 7,857 files.

## Speed

All imports of a project, the first time and once more. Milliseconds on an M1 Max, medians of runs in turns with oxc-resolver, in two rounds on a quiet computer:

| | Threads | Amy | Amy, `types` | oxc-resolver | Amy again | oxc-resolver again |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Vite, 4,373 | 1 | 28 to 30 | 35 to 36 | 36 to 38 | 1.6 to 1.8 | 4.2 to 4.5 |
| | 8 | 8.6 to 10.7 | 10.4 to 12.3 | 10.1 to 13.2 | 0.3 to 0.4 | 2.0 to 2.5 |
| Playwright, 7,272 | 1 | 16 to 19 | 14 to 16 | 22 to 24 | 3.0 to 3.2 | 6.2 to 6.5 |
| | 8 | 5.0 to 6.2 | 4.1 to 5.4 | 7.3 to 9.4 | 0.5 to 0.6 | 3.9 |
| Nx, 24,428 | 1 | 113 to 114 | 103 to 108 | 450 to 473 | 11.6 to 12.1 | 26.8 to 27.3 |
| | 8 | 34 to 35 | 32 | 75 to 81 | 1.7 to 1.8 | 8.5 to 8.8 |

A third round was disturbed by other programs: everything took longer, in the same order. Nx needs 33 MB, and 39 with oxc-resolver. `benchmarks/resolve/speed.amy` measures the first two columns.
