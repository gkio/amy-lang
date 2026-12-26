# AmyRepo

Runs the tasks of a repository with many projects, and leaves out what is done already. It also says what a change means: which projects it
reaches, which tasks have to run, in which order, and why. It reads the settings of npm, pnpm, yarn, bun, Turborepo and Nx as they are, and writes nothing
into the repository but what your tasks write.

```sh
amyrepo run build                     # builds what is not done yet
amyrepo watch build                   # the same, and again whenever files change
amyrepo run dev                       # starts what never ends, and shows it on one screen
amyrepo affected -t build,test        # what has to run since main, and why
amyrepo why shop:build                # everything about one task
```

> [!NOTE]
> **This is an early stage** of [#118](https://github.com/gkio/amy-lang/issues/118). It runs scripts and `nx:run-commands` itself, and all other
> executors through the Nx that is installed. It installs no packages, has no generators and no releases, and does not spread one run over several computers.

| `build` in 300 projects | AmyRepo | Turborepo | Bun | pnpm | moon |
| --- | ---: | ---: | ---: | ---: | ---: |
| Nothing changed | 9 ms | 131 ms | 744 ms | 1,563 ms | 3,183 ms |
| One file edited | 50 ms | 157 ms | 738 ms | 1,473 ms | 3,183 ms |
| All outputs deleted | 53 ms | 193 ms | 762 ms | 1,526 ms | 3,279 ms |
| Everything has to run | 533 ms | 3,097 ms | 879 ms | 1,583 ms | 4,312 ms |

<sub>Medians in turns by [`running.mjs`](../../benchmarks/amyrepo/running.mjs) on an M1 Max that others used too: 7 runs, and for moon 3 in a round of its own, where AmyRepo needed 9, 51, 54 and 467 ms. Each build is a tiny script,
so this is what the tools need and not the builds. All wrote the same. Bun 1.5.0 (`bun run --filter`) and `pnpm -r run` keep no results and do all of it each time.</sub>

Only asking what has to run:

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
| `amyrepo run build,test` | runs these tasks and those that they need, but not what is done |
| `amyrepo watch build,test` | the same, and [again whenever files change](#again-when-files-change) |
| `amyrepo run build,test --dry-run` | which tasks that means, each behind those that it needs |
| `amyrepo graph --open` | the same as a page in the browser. With `--affected` it marks what a change reaches |
| `amyrepo prune shop --docker` | a copy with only `shop` and what it needs, see [below](#only-one-project-for-a-container) |
| `amyrepo affected` | which projects a change reaches, and why |
| `amyrepo affected -t build,test` | which tasks have to run, which are left out, and why |
| `amyrepo cache`, `amyrepo cache clean` | how much is kept of earlier runs, and forgetting it |
| `amyrepo serve` | keeps results for a team, see [below](#one-cache-for-a-team) |
| `amyrepo why shop:build` | why a task would run, what it waits for, what it writes, and where each of its settings is written |

- `--base REF` compares with the last commit that is also in `REF`. Without it, that is `defaultBase` in nx.json, or `main`. What is staged,
  not staged or not added yet counts as well. `--head REF` stops at a commit instead.
- `--projects tag:ui,!legacy-*` takes only some, by name, folder or tag. `--configuration production` picks a configuration.
- `--filter` takes only some as Turborepo and pnpm write it: `shop`, `./apps/*`, `[main]` for what changed since then, `shop...` with all that it needs, `...ui` with all
  that need it, `^` for these without the project itself, and `!docs` for all but this one. Several count together.
- `run --affected` runs only what a change since `--base` reaches.
- `run test -- --verbose` gives everything behind `--` to the commands of the tasks that you named. Other words are another result.
- `--bail` starts nothing more after something failed. Without it, only what needs the failed task is left out.
- `--parallel 4` runs so many tasks at the same time, instead of one for each processor. `--force` runs also what is done.
- `--screen` shows any run on the whole screen, and `--lines` shows only lines, also for tasks that never end.
- `--json` is for programs. Fields are only ever added, and `version` changes if one gets another meaning.
- What is wrong in a workspace is shown with the line that says it, on the output for errors. `--problems lines` has one line for each, `json` and `github` are for programs, see
  [problems](../problems/README.md#formats). In GitHub Actions, notes in the pull request come by themselves.
- It ends with 0, with 1 if a task failed, or if the workspace or the plan has a mistake, such as tasks that wait for each other, with 2 if it was called
  in a wrong way, and with 130 if somebody stopped it.

[`example`](example) is a small workspace to try it with.

### In a repository with Turborepo

There is nothing to set up: if there is a `turbo.json`, tasks mean what they mean there. That includes `extends`, `with`, `pkg#task` and `//#task`, `$TURBO_DEFAULT$`, `$TURBO_ROOT$`,
exclusions with `!`, variables with `*`, global dependencies, `envMode` and `persistent`. A key that AmyRepo does not know is named in the answer. AmyRepo decides itself what is done, so its
results are not those of Turborepo, and the first run builds everything.

### Tasks that never end

`dev`, `serve` and whatever is `persistent` or `continuous` go on until you stop them. A task that needs one starts when it is ready, which is when it
says one of the texts in `readyWhen`, and otherwise as soon as it runs. If only a test needs it, it ends behind that test.

In a terminal you see them on one screen: on the left all tasks with their state, on the right what the chosen one says.

| | |
| --- | --- |
| `↑` `↓`, or a click | choose a task |
| wheel, `page up`, `page down`, `g`, `G` | go through what it said. New lines move nothing while you read further up |
| drag with the mouse | copies what you mark |
| `y` | copies all that the task said |
| `/`, then `n` and `N` | finds a text further up and further down, and `esc` ends it |
| `enter`, then `ctrl-z` | type into it, and come back |
| `r` | start it again |
| `f` | only its output, on the whole width |
| `q` or `ctrl-c` | stop everything |

The last 50,000 lines of each task are kept, and lines that had no room in one row are copied as one. If you work over SSH or on Linux, your terminal puts the text into the clipboard. Most can do that (OSC 52), and in some
you have to allow it.

### Again when files change

`amyrepo watch build` runs what is not done, then waits for the system to say that a file changed, and runs only what depends on it. After an undo, the earlier result comes back instead. A task that is still
running with old files is stopped and starts again. Services stay up, so `amyrepo watch dev` builds the libraries behind a running `dev`. If a change makes another plan, such as a new project or another script, all of it starts anew.

On macOS each file that is watched is an open one. If there are more than the system allows, AmyRepo looks at the dates of all files once a second as well.

### Only one project, for a container

`amyrepo prune shop --docker` writes two folders into `out`: `json` has only what an installation reads, so that a container installs again only if that changed, and `full` has the source files. The
lockfile only has what is left. It is one that `npm ci`, and `pnpm`, `bun` and `yarn` with a frozen lockfile take as it is. If AmyRepo is not certain, the lockfile stays whole, and it says so.

```dockerfile
COPY out/json/ .
RUN npm ci
COPY out/full/ .
```

Without `--docker` everything is in one folder, and `--out` names another one than `out`. Files that belong to no project stay away, but for those at the top, in `patches` and in `.yarn`.

### What was built comes back

What a task wrote is kept in the cache folder, with what it said. If an output is deleted, or you go back to another branch or into another worktree, it comes back from there. On macOS the copies share
their space with the originals. What nobody used for the longest time is deleted, once there is more than `AMYREPO_CACHE_SIZE` allows (10 GB if you say nothing).

### One cache for a team

What one computer or the CI has built, no other one builds again. Any server for Turborepo's cache will do, and AmyRepo is one itself:

```sh
AMYREPO_TOKEN=<a long secret> amyrepo serve --address 0.0.0.0      # port 7171
```

| Variable | |
| --- | --- |
| `AMYREPO_REMOTE` | the address of the server. `TURBO_API` counts as well |
| `AMYREPO_TOKEN` | what it asks for, or `TURBO_TOKEN` |
| `AMYREPO_TEAM` | if the server wants one, or `TURBO_TEAM` and `TURBO_TEAMID` |
| `AMYREPO_SECRET` | signs what is sent, and refuses what is not signed with it. `TURBO_REMOTE_CACHE_SIGNATURE_KEY` counts as well |
| `AMYREPO_READ_ONLY=1` | takes results and sends none |
| `AMYREPO_SERVED` | where `amyrepo serve` keeps them |

- **Whoever may write there can put programs on the computers of all others.** So let only the CI write, or set `AMYREPO_SECRET`.
- `amyrepo serve` speaks HTTP without encryption. Put a server in front that knows HTTPS, before it leaves your own network.
- Results are sent when all tasks are done, also those before a `dev` that you stop. Larger ones than 512 MB stay where they are.
- Without an answer the run goes on alone, says so once, and does not ask again for a minute. It needs `curl`, which macOS has.
- Turborepo can use `amyrepo serve` too, but neither can read the results of the other.
- Results only fit computers with the same system and kind of processor.

## What it promises

**Nothing is left out unless it is known to be safe.** A plugin of Nx that AmyRepo does not know, settings that only running code could tell, a
clone without the history: each is named in the answer, and everything that it could touch counts as changed.

**A task is only left out if it is done.** It is if it succeeded before with the same command, settings, versions of the packages that it uses, input files, declared variables and tasks before it, and if all that
it wrote is still as it left it. For that, `cache` has to be on for it, as Nx has it, or it has to be in `turbo.json`: without either, everything runs each time. A task runs
again if one of its files changed while it ran, if it has inputs that nobody understands here, if one before it is not cached, or if it uses a package
from a folder that belongs to no project (`file:../other`). Nx does not look at that last one.

**Another version of a package** only counts for the projects that use it, also by way of others, and for all if the top of the workspace uses it. That goes for the lockfiles of npm, pnpm, bun and yarn. If one of them
cannot be read, or with Nx unless its `projectsAffectedByDependencyUpdates` is `auto`, all projects count as before.

**Other executors of Nx** run as `nx run` without the tasks before them and without Nx's cache, since AmyRepo looks after both. Starting Nx takes about half a second for each.

**Not looked at:** variables that nobody declared, besides `NODE_ENV`, files that Git ignores, what is in `node_modules` if the lockfile stays the same, and which versions of programs
are installed. `.env` files are not loaded. **Whole paths in outputs** come back as they were, also in another worktree or on another computer: declare such a
task with `cache: false`, as for Turborepo and Nx.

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

When tasks run:

1. **Nothing changed?** The dates that were just looked at are the same as when all of it was done. Then only the dates of the outputs are missing, and nothing is hashed.
2. **What a task depends on** is one number. What stands for a file in it is Git's own hash, which its index has. So only files that changed are opened, and nothing runs again after
   a commit.
3. **The longest way first.** Of all that could start, the task goes first that has the most work waiting behind it, as earlier runs took.
4. **No shell** for a command that needs none, and a thread for each program, since starting one takes the system some milliseconds. On macOS, `/bin/sh` only starts
   another shell under its own name, so that one is started at once.
5. **Ctrl-C** ends what runs, with all that it started. What is done stays done.

6. **Results** of up to 4 files and 64 KB are written behind each other into one file for the whole run. Larger ones are clones, so nothing is copied.

There is no daemon. You can delete the cache at any time, and `AMYREPO_CACHE=` with nothing behind it turns it off.

| File | |
| --- | --- |
| `main.amy`, `report.amy` | the commands, and what answers look like |
| `open.amy`, `stamp.amy`, `cache.amy` | what is still true from the last run |
| `facts.amy` | what files import, by their content, for all worktrees |
| `lock.amy`, `locked.amy`, `prune.amy` | which packages each project uses, and a copy with only some projects |
| `picture.amy`, `pack.amy` | the block of bytes, and how a workspace gets into it |
| `files.amy`, `glob.amy` | all files that Git would not ignore, by `.gitignore`, `.nxignore` and `.git/info/exclude`, with the rules and patterns of [`apps/files`](../files/README.md) |
| `workspace.amy`, `merge.amy`, `json.amy` | projects and their targets, and where each value is written |
| `infer.amy`, `config.amy` | targets that plugins of Nx would make, and settings written as code |
| `graph.amy`, `imports.amy` | who needs whom |
| `changes.amy`, `tracked.amy`, `index.amy` | what Git says is different, and its index |
| `inputs.amy`, `affected.amy`, `tasks.amy`, `filter.amy` | what a task reads, what a change reaches, which projects somebody means, and which tasks that is |
| `work.amy`, `keys.amy`, `runs.amy`, `hash.amy` | which tasks are done, also while files change |
| `execute.amy`, `command.amy`, `program.amy` | running the others |
| `turbo.amy`, `variables.amy` | what a `turbo.json` means, and which variables a task gets |
| `store.amy`, `outputs.amy` | what was built, and bringing it back |
| `remote.amy`, `serve.amy`, `sha256.amy` | sharing it with others |
| `plain.amy`, `screen.amy`, `vt.amy`, `typed.amy`, `clipboard.amy` | what a run looks like, as lines or on a screen |
| `page.amy`, `graph.html` | the graph in the browser |
