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
