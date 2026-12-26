# Files

Finds the files that a tool should look at: patterns, ignore files as in Git, and a walk on several threads. [AmyRepo](../amyrepo/README.md), [AmyCalls](../calls/README.md) and
[`apps/git`](../git/README.md) use it.

```ts
import { Ignores, listFiles } from "../files/walk"

const { files, unread } = try listFiles({ folder: "/work/shop", take: ["src/**/*.{ts,tsx}", "../shared/**"], leave: ["**/*.gen.ts"], ignoreFiles: [".jslintignore"] })

// For an editor, or a path that somebody names: take it, and say if it is ignored.
let ignores = try Ignores.of({ folder: "/work/shop" })
if (ignores.has("dist/a.js")) printError("dist/a.js is ignored")
```

`folder` is a whole path. The answer is in the order of the bytes, the same each time.

## Which files are read

| File | What it does |
| --- | --- |
| `.gitignore` | in each folder, from the top of the repository on, also above `folder` |
| `.git/info/exclude` | the weakest. In another worktree, the one of the shared repository |
| those in `ignoreFiles` | in each folder. A later name counts more, and all count more than Git's |

- **Not read:** the ignore file of the user (`core.excludesFile`), since a tool has to give the same answer on each computer.
- `git: false` turns the first two off. A repository inside of another has only its own rules.
- `node_modules` is only read with `packages: true`, and `.git` never. Links are left out: `links: true` lists them, and `follows: true` goes on where they lead. Circles end.
- Pipes, sockets and devices are never opened. A folder that cannot be read is in `unread`, and the rest goes on.
- Git ignores a file only if it does not have it yet. Here the rules count for files in the repository too.
- `fold: true` ignores the case, as Git does on most Macs.

`nearest.amy` finds the settings that count for a folder: the closest above it. Each folder is looked into once, and two kinds in one folder are a mistake.

## Patterns

`**`, `*`, `?`, `[a-z]`, `[[:alpha:]]`, `{a,b}`, `{1..3}`, `\`, and `?(a)`, `*(a)`, `+(a)`, `@(a|b)`, `!(a)`. A wrong one says where: `src/[a:5: this `[` has no `]``. The walk only reads
folders where something can fit, so `src/**/*.ts` never opens `docs`.

Compared with `fast-glob` on Vite, 23 of 24 sets of patterns find the same files. Of 1,178 pairs of a pattern and a path from the tests of oxc's `fast-glob`, 1,139 get the same answer as from `micromatch`. The others:

| Pattern | Here | `fast-glob`, `micromatch` |
| --- | --- | --- |
| `!(server\|build)*.ts` | finds `build.ts`, as Bash does, since `!(…)` can stand for nothing | does not |
| `!(a/b)` | is about one name | also goes over a `/` |
| `[!abc]` | none of these, as in a shell | `!` is one of them. Both know `[^abc]` |
| `foo[/]bar` | a class never fits a `/` | it does |
| `a/**` | what is in `a` | `a` too, which only matters if it is a file |
| `{**/a,**/b}` with `b` | fits | does not |
| a path that ends with `/`, or an empty one | never fits, and the walk never asks | sometimes |

## Speed

Files of a repository, median of 9 runs in turns, three times over, on an M1 Max. Only the sorted ones give the same answer each time.

| | Amy, sorted | `rg --files` | `rg --files --sort path` | `git ls-files -co` |
| --- | --- | --- | --- | --- |
| Vite, 3,125 files | **17 to 18 ms** | 20 to 21 | 35 to 38 | 37 to 42 |
| VS Code, 21,767 | **65 to 72 ms** | 68 to 70 | 168 to 171 | 140 to 152 |
| Linux, 98,357 | 109 to 113 ms | **104 to 111** | 353 to 420 | 248 to 286 |

Memory at Linux: 26 MB with the list, `rg` 21 to 23 without one, and 5 with `--sort`. Nearly all of the time is the system opening folders. Why it is built like this is in
[performance](../../docs/performance.md#files-are-found-from-one-pile-of-folders). Not measured on Linux.

## Files

| | |
| --- | --- |
| `walk.amy` | the walk, and single questions |
| `glob.amy` | patterns |
| `ignore.amy` | the rules of `.gitignore` |
| `nearest.amy` | the closest settings |
