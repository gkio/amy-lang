<h1 align="center">PR Diff</h1>

<p align="center">
  Reads pull requests of GitHub, also those with a million lines.<br>
  Scrolling through 5,394 files stays at 120 pictures a second.
</p>

<p align="center">
  <img alt="PR Diff: the title of a pull request, the tree of its files, and two versions of a file side by side with colored code" src="images/window.png" width="820">
</p>

- **Two versions side by side** or below each other, with the words that changed and colors for the code.
- **The tree of files** with a filter, folders that close, and files that can be left out, such as `*.snap`.
- **All commits**, and the changes of only one of them.
- **Viewed** marks stay until the next time.

It is a new version of [gkio/pr-diff](https://github.com/gkio/pr-diff), which shows a web page in a Swift window.

## Install

You need macOS 14 or later, [Rust and `clang`](../../README.md#try-it), and [`gh`](https://cli.github.com), logged in once with `gh auth login`.

```sh
target/release/amy build --app apps/pr-diff/main.amy -o "PR Diff.app"
```

Without an app: `amy run apps/pr-diff/main.amy https://github.com/owner/name/pull/12`. A file with a diff works as well.

## Use

| | |
| --- | --- |
| ⌘L | goes to the address of a pull request |
| ⌘C | copies the chosen lines, only from the side where that began |
| Space, Page Down, ⌘↓ | go on by a page, or to the end |
| ⌥ and a click on the name of a file | closes or opens all files |
| The funnel | leaves files out by their names |
| The gear | side by side or not, long lines, all files open or closed |

## How fast it is

Both versions in turns on an M1 Max that was busy with other work, with the same saved diffs and windows of 900 by 632 points. Scrolling
goes on by 100 points for each picture, for 8 seconds.

| Before → now | [react#34106](https://github.com/facebook/react/pull/34106) | [TypeScript#51387](https://github.com/microsoft/TypeScript/pull/51387) | [bun#30412](https://github.com/oven-sh/bun/pull/30412) | [node#58070](https://github.com/nodejs/node/pull/58070) |
| --- | --- | --- | --- | --- |
| Files, lines added and removed | 12, 96 | 656, 567,542 | 2,188, 1,013,281 | 5,394, 623,178 |
| Pictures in 8 s | 447 → **950** | 188 → **1,009** | 163 → **959** | 62 → **1,026** |
| Half of them within | 17 → **8.3 ms** | 17 → **8.3 ms** | 41 → **8.3 ms** | 116 → **8.3 ms** |
| 99 % of them within | 26 → **8.3 ms** | 1,050 → **8.3 ms** | 118 → **9.4 ms** | 278 → **8.9 ms** |
| The slowest | 612 → **142 ms** | 2,135 → **81 ms** | 515 → **110 ms** | 278 → **124 ms** |
| A jump to the end | **0** → 8 ms | 2,041 → **8 ms** | 507 → **7 ms** | over 12 s → **8 ms** |
| Memory | 178 → **56 MB** | 1,060 → **111 MB** | 1,036 → **128 MB** | 1,151 → **137 MB** |
| Until there are lines | 948 → **232 ms** | 891 → **209 ms** | 3,600 → **204 ms** | 3,394 → **226 ms** |

One run each. For the three large ones, an earlier run of the version before had the same number of pictures and memory within 10 %. The time until there are lines counts
from the start of the program for this version, but for the one before only from when it had the diff. A display shows at most 120 pictures
a second, and the web page of the version before at most 60. The version before was measured a few minutes later for the last three, since its window was hidden the first time.

## How it gets a diff

`gh pr diff` refuses more than 300 files, so the version before could not open the three large ones above at all. This one takes the first that works:

1. **`github.com/…/pull/12.diff`** has all files, and the first are shown while the others still come. It needs no login, and so it only
   has public ones. Which repositories are private is remembered, so that they are asked only once.
2. **The interface of GitHub** through `gh`, for private ones with up to 300 files.
3. **`git`** for private ones with more: only the two commits without their files, and then those that differ, into a folder that is deleted afterwards.

| All files of | the version before | this one |
| --- | --- | --- |
| a private request, 86 files, 61,899 lines | 4.2 s: 1.4 s for the title, then 2.8 s | **1.5 s**, and 2.2 s the first time |
| react#34106 | not measured as a whole; `gh pr diff` alone 3.3 s | **2.0 s** |
| bun#30412 | refused | **3.8 s**, the first files after 2.0 s |

Title and commits come at the same time through another thread. GitHub gives at most 250 commits of a pull request.

## How it is made

| | |
| --- | --- |
| [`patch.amy`](patch.amy) | reads a diff while it comes, and keeps where lines are instead of copying them |
| [`view.amy`](view.amy) | the place of every file follows from numbers alone, so only what can be seen is read, colored and drawn |
| [`syntax.amy`](syntax.amy) | the colors, from [Amy Edit](../edit) |
| [`fetch.amy`](fetch.amy) | gets it from GitHub, see above |
| [`bench.amy`](bench.amy), [`speed.amy`](speed.amy) | `PRDIFF_BENCH=1 AMY_UI_BACKGROUND=1` measures the window, and `speed.amy` 4,000 places in a diff without one |

## What it does not do

- It only reads: no comments and no approval.
- It shows no pictures of the people, and no lines between the hunks.
- Colors begin anew at each hunk, so a comment that began above it looks like code.
- Lines longer than 20,000 bytes have no colors.
