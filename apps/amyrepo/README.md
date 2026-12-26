# AmyRepo

Says what a change means in a repository with many projects: which projects it reaches, which tasks have to run, in which order, and why.
It reads the settings of npm, pnpm, yarn, bun and Nx as they are. It runs nothing of the repository and writes nothing into it.

```sh
amyrepo affected -t build,test        # what has to run since main, and why
amyrepo why shop:build                # everything about one task
```

> [!NOTE]
> **This is a first stage** of [#118](https://github.com/gkio/amy-lang/issues/118). It plans and does not run tasks yet.

| 1,000 projects, 10,034 files | AmyRepo | pnpm | Turborepo | moon | Nx | Nx with its daemon |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| First run, nothing kept | 334 ms | 475 ms | 809 ms | 4,070 ms | 14,714 ms | 8,944 ms |
| Run again, nothing changed | 77 ms | 416 ms | 669 ms | 2,982 ms | 11,520 ms | 3,210 ms |
| One file edited | 154 ms | 583 ms | 995 ms | 3,468 ms | 9,086 ms | 3,940 ms |
| One file edited that a third of the projects need | 197 ms | 836 ms | 2,880 ms | 4,472 ms | | |
| A new worktree | 326 ms | 517 ms | 768 ms | 4,765 ms | | |

<sub>Time until `affected -t build` or its equivalent has answered. Medians of 15 runs in turns, for Nx of 4 in a round of its own, by
[`compare.mjs`](../../benchmarks/amyrepo/compare.mjs) on a virtual Linux server with 16 processors that others use too. The same work took up to six
times as long there from one run to the next, so only the order and large ratios count. This was before a new worktree could use what others know. pnpm, Turborepo and moon do not look for imports in source files, and miss a project that needs
another one without saying so in its package.json. Turborepo 2.11.17, Nx 24.0.7, moon 2.6.10, pnpm 12.30.1.</sub>

## Install

You build [Amy](../../README.md#try-it) with Rust, and with it one file that needs nothing else but Git:

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo build --release
target/release/amy build apps/amyrepo/main.amy -o ~/.local/bin/amyrepo
```

## Use

| | |
| --- | --- |
| `amyrepo projects` | what the workspace has: names, folders and targets |
| `amyrepo graph` | who needs whom, with the file and line that says so |
| `amyrepo run build,test --dry-run` | which tasks that means, each behind those that it needs |
| `amyrepo affected` | which projects a change reaches, and why |
| `amyrepo affected -t build,test` | which tasks have to run, which are left out, and why |
| `amyrepo why shop:build` | why a task would run, what it waits for, what it writes, and where each of its settings is written |

- `--base REF` compares with the last commit that is also in `REF`. Without it, that is `defaultBase` in nx.json, or `main`. What is staged,
  not staged or not added yet counts as well. `--head REF` stops at a commit instead.
- `--projects tag:ui,!legacy-*` takes only some, by name, folder or tag. `--configuration production` picks a configuration.
- `--json` is for programs. Fields are only ever added, and `version` changes if one gets another meaning.
- It ends with 0, with 1 if the workspace or the plan has a mistake, such as tasks that wait for each other, and with 2 if it was called in a
  wrong way.

[`example`](example) is a small workspace to try it with.

## What it promises

**Nothing is left out unless it is known to be safe.** A plugin of Nx that AmyRepo does not know, settings that only running code could tell, a
clone without the history: each is named in the answer, and everything that it could touch counts as changed.

**Settings written as code are read, not run.** `vite.config.ts` and others go through a small reader for what such files consist of.
What it cannot tell becomes "not known", never a guess.

## Compared with Nx

AmyRepo reads `project.json`, `package.json`, `nx.json` with `targetDefaults`, `namedInputs` and `pluginsConfig`, and makes the targets that the
plugins for Vite, Vitest, Storybook and Oxlint would make. It was compared with Nx 24.0.7, commit by commit:

| | the same | only Nx | only AmyRepo |
| --- | ---: | ---: | ---: |
| A real workspace with 51 projects, 79 commits: affected projects | 2,200 | 0 | 0 |
| The same: affected tasks | 5,930 | 0 | 0 |

In 60 random workspaces, each with several edits, it never left out what Nx would run. 35 had the same plans. In the other 25 it ran more, always for
one of the first two reasons here, which are on purpose:

- **Projects that need each other in a circle.** Nx loses what stands behind such a circle if a project in it has no such target. AmyRepo keeps it.
- **`paths` in the tsconfig that lead nowhere.** If such an entry changes, nobody knows any more who used it, so everything counts.
- **Imports.** Nx only looks into source files if the workspace has `@nx/js` or a package like it. AmyRepo always does, unless `analyzeSourceFiles` is off.
- **What was undone.** Nx adds up what was committed, staged and changed. AmyRepo compares the files as they are now, so what was undone is no change. Here it runs less.

`parity.py` makes this comparison for any workspace that has Nx installed, and prints only counts. `fuzz.py` makes the random ones.

**Not there yet:** targets for Vue's type check, `ciTargetName` of Vitest, Storybook for Angular, and all other plugins. Each is named when a workspace
uses it.

## How it works

1. **One picture.** All that is known, from files to graph, is one block of bytes: numbers and texts behind each other. Commands read it where it lies, and nothing is unpacked.
2. **One look at the dates.** The picture is kept in the cache folder of the user, `~/Library/Caches/amyrepo` or `~/.cache/amyrepo`. The next run asks the system
   for size and dates of all files, on four threads. macOS needs ten times as long to open a file as to tell its date.
3. **As little again as possible.** If only source files changed, these are read, and the graph is put together again if they import something else.
   If a name or a setting changed, the projects are made again from texts that are known.
   In a new worktree, what a source file imports is known by the hash of its content, which is in the index of Git, and the file stays closed.
4. **Git is asked last.** Its index has the dates of all files too. So AmyRepo compares the two itself, and only asks Git where they leave something open. What
   differs between two commits is kept until one of them is another one.
5. **From the change up.** Nx lists all inputs of each task and compares them with the change. AmyRepo starts at the files that changed and goes up the graph, once for
   each kind of input. So the work grows with the change, and not with tasks times projects.

There is no daemon. You can delete the cache at any time, and `AMYREPO_CACHE=` with nothing behind it turns it off.

| File | |
| --- | --- |
| `main.amy`, `report.amy` | the commands, and what answers look like |
| `open.amy`, `stamp.amy`, `cache.amy` | what is still true from the last run |
| `facts.amy` | what files import, by their content, for all worktrees |
| `picture.amy`, `pack.amy` | the block of bytes, and how a workspace gets into it |
| `files.amy`, `glob.amy` | all files that Git would not ignore |
| `workspace.amy`, `merge.amy`, `json.amy` | projects and their targets, and where each value is written |
| `infer.amy`, `config.amy` | targets that plugins of Nx would make, and settings written as code |
| `graph.amy`, `imports.amy` | who needs whom |
| `changes.amy`, `tracked.amy`, `index.amy` | what Git says is different, and its index |
| `inputs.amy`, `affected.amy`, `tasks.amy` | what a task reads, what a change reaches, and which tasks that means |
