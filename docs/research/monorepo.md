# Faster than Bun, pnpm, moon and Turborepo in a monorepo

What the fastest tools do, what they do for nothing, and what that means for [AmyRepo](../../apps/amyrepo/README.md). From 26 December 2026, with Bun 1.5.0, pnpm 12.30.1, Turborepo 2.11.17, moon 2.6.10 and Nx 24.0.7.

Marks: **[M]** measured here, **[E]** measured by somebody else, who is linked, **[S]** read in the source or the documentation, **[C]** a conclusion.

## In short

- **Nobody can be much faster when everything has to run.** Then nearly all of the time is in the programs that are started. Bun is close to that floor already **[M]**.
- **What counts is what does not run.** Bun and `pnpm -r run` keep no results, so they do all of it again **[S]**. moon and Turborepo keep them, and still work out again what each task depends on. AmyRepo asks for the dates of all files, compares one number, and is done.
- **Turborepo is the one to beat, not Bun.** It has no daemon any more for this, since that "provided no measurable performance benefit" **[S]**.
- **The floor of a run without work** is one question to the system for each file, about 10 ms for 12,000 places on an M1 Max, and 3 ms to start any program **[M]**. No factor of a thousand is left below that.

## What is left to gain, in this order

| | Step | Who gains | What is known |
| ---: | --- | --- | --- |
| 1 | **Done:** read `turbo.json`, and let a workspace without Nx say what can be kept | everybody without an `nx.json` | without it, AmyRepo ran everything each time there, as Bun does |
| 2 | **Done**, also for a team: keep outputs, and put them back when they are gone or on another branch | switching branches, new worktrees, CI | one `clonefile` for a whole folder: 40,014 files in 369 ms, and 3,789 one by one [E](https://github.com/appandflow/cow-clone). 20,000 files: 0.4 to 0.65 against 2.3 s [E](https://github.com/dills122/tadpole/issues/641) |
| 3 | **Done:** only the packages that a project uses count, and not the whole lockfile | whoever updates a package | Turborepo does it **[S]**. pnpm's own `pipeline` does not, and calls that a stand-in [S](https://github.com/pnpm/pnpm/blob/a950790d1bd0dff7d3daf337fc5c1efde326d487/pnpm/docs/cli/pipeline.md) |
| 4 | Stop where a task wrote the same as before, although its inputs changed | edits of comments and types in a library that many need | Go, ninja and Buck2 do it **[S]**. Nobody has published what it saves. Another runner [removed it](https://github.com/vznjs/vx) as rare in practice |
| 5 | **Done:** tasks that never end, such as `dev`, and what waits for them | `e2e`, `dev` | |
| 6 | **Done:** open no source file if `analyzeSourceFiles` is off ([#227](https://github.com/gkio/amy-lang/issues/227)) | first runs of such workspaces | opening the files is most of a first run **[M]** |
| 7 | Say in a millisecond that nothing has to be installed | every start of a script | small: pnpm needs 12 to 29 ms for that and Bun 9 to 41 [E](https://benchmarks-data.vlt.io/2026-12-25/babylon-cache+lockfile+node_modules.json) |
| 8 | Ask only for the dates that a command needs | `projects`, `graph` | `projects` needs no dates of source files, and they are most of its time **[C]** |

Installing packages is not on the list. There, the file system and the network are the limit: APFS lets one thread at a time change its metadata, so `clonefile` gets slower with more threads, 6,088 a second with one and 3,648 with eight [E](https://github.com/pnpm/pnpm/pull/14248). Whoever has Bun has most of what can be had.

## What the others do for nothing

- **Bun** reads all `package.json` files for each run, starts everything that is ready at once without a limit, and forgets the order behind a package that lacks the script **[S]**. In a circle it drops the order for all.
- **pnpm** starts four Git processes for each project to list the inputs of `pipeline`, hashes every input again, and copies outputs back although they are there [S](https://github.com/pnpm/pnpm/blob/a950790d1bd0dff7d3daf337fc5c1efde326d487/pnpm/crates/cli/src/cli_args/pipeline/cache/inputs.rs#L89-L446). `pnpm -r run` never looks into that cache.
- **Turborepo** makes the graph again, reads the lockfile, hashes all tasks, and opens three files for each one **[S]**. It starts each script through the package manager, which can cost more than the script: 202 ms of processor time for `npm run`, 4 ms for `bun run` [E](https://github.com/vznjs/vx).
- **moon** asks Git for the files and hashes each task **[S]**. Outputs that somebody edited pass as good.

## What other languages and tools taught us

| From | What | In AmyRepo |
| --- | --- | --- |
| ninja (C++), n2 (Rust) | compare dates, never contents, if nothing changed. n2 has [one number](https://neugierig.org/software/blog/2022/03/n2.html) for all of them | the first question of `run` |
| Git (C) | its index has the hash of each file, and its dates say whether that is still true | what a task depends on, without opening files |
| Bazel, Buck2, ninja | what has the longest way behind it goes first. 3,270 tasks: 220 instead of 302 s, where 218 is the best possible [E](https://github.com/vznjs/vx) | with the times of earlier runs |
| pnpm, from JavaScript to Rust | 431 → 20 ms if there is nothing to do, but only 7.1 → 4.3 s for a clean install [E](https://pnpm.io/benchmarks) | the language decides where nothing has to be done, and the system where much has to be |
| Watchman, Git's fsmonitor | a program that stays and watches needs a file of its own to know that it has heard everything. In July 2026, 484 of 545 such questions to Git's [ran out of time](https://ratatoskr.run/git/2026/07/17298318/t) with a million files | no daemon |

How to write programs in Amy that need little time and memory is another question, with its own answer: [performance.md](../performance.md).

## Tried, and not taken

- **FSEvents of macOS**, to ask what changed since the last run. It loses changes, see [performance.md](../performance.md#amyrepo-runs-tasks-and-mostly-does-not-118) **[M]**.
- **Dates by short paths** (`fstatat`, `chdir`, `getattrlistat`): as fast or slower **[M]**.
- **io_uring on Linux:** the system gives `statx` to threads of its own there **[S]**, about 30 % slower [E](https://github.com/iikachu/dirstats/pull/18). fanotify needs an administrator and keeps no history **[S]**.
- **Reflinks for small files on Linux:** slower than copying them, 2.0 against 1.2 s for an installation on XFS [E](https://github.com/lpm-dev/rust-client/pull/1266). This is for step 2.

## Wrong "done already": what has to be tested

Each of these was a bug in one of the others.

| Trap | Where it happened | AmyRepo |
| --- | --- | --- |
| A file changes while its task runs | [nx 37462](https://github.com/nrwl/nx/issues/37462) | tested |
| Only the executable bit changes | [nx 37459](https://github.com/nrwl/nx/issues/37459) | tested |
| A task fails or is left out, and counts as done | [moon 2775](https://github.com/moonrepo/moon/issues/2775) | tested |
| Somebody changed or deleted an output | moon **[S]** | tested |
| A task before it is not cached, and writes something else | [turbo 13788](https://github.com/vercel/turborepo/issues/13788) | it and what needs it run again. Tried by hand |
| What a link leads to changes | [turbo 14815](https://github.com/vercel/turborepo/issues/14815) | the file behind it counts. Tried by hand |
| A folder called `[id]` is read as a pattern | [turbo 14843](https://github.com/vercel/turborepo/issues/14843) | it was wrong here too: an edit in such a folder was missed. Fixed and tested |
| A package from a folder outside of the workspace | [turbo 14844](https://github.com/vercel/turborepo/issues/14844) | it was wrong here too. Now what uses it runs each time, and AmyRepo says why. Tested |
| Outputs with whole paths in them, used in another worktree | [turbo 13651](https://github.com/vercel/turborepo/issues/13651) | it can happen here as well. The task has to say `cache: false` |
| A stopped restore leaves half a file | [turbo 14837](https://github.com/vercel/turborepo/issues/14837) | the task only counts as done when all of it is back, so the next run brings it back again. A damaged result is not used, which is tested |
