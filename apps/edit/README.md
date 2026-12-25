<p align="center">
  <img alt="Amy, a Jack Russell with a pink bandana, holds a pencil as tall as she is" src="../../assets/mascot/pencil.webp" height="230">
</p>

<h1 align="center">Amy Edit</h1>

<p align="center">
  A text editor for macOS that opens 100 MB in 19 ms.<br>
  Several cursors, colors for 19 languages, and nothing to set up.
</p>

<p align="center">
  <a href="#install">Install</a> &nbsp;·&nbsp;
  <a href="#use">Use</a> &nbsp;·&nbsp;
  <a href="#speed">Speed</a> &nbsp;·&nbsp;
  <a href="#what-it-cannot-do">Limits</a> &nbsp;·&nbsp;
  <a href="#how-it-is-made">How it is made</a>
</p>

<p align="center">
  <img alt="The window: on the left the files of a project with the folder edit open, on the right three tabs, a file with colored words and five chosen lines, and a small picture of the whole file" src="images/window.webp" width="760">
</p>

- **Goes anywhere:** <kbd>⌘P</kbd> finds a file, a line, a function or a command.
- **Many cursors:** one for each place with the same word, or a column of them.
- **Searches in all files** while you type.
- **Loses nothing:** what was open is there again after a restart, also what you never saved.

## Install

You need macOS 14 or later, and [Rust and `clang`](../../README.md#try-it). There is no finished download yet, so build it from here:

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo build --release
target/release/amy build --dmg apps/edit/main.amy -o AmyEdit.dmg
open AmyEdit.dmg
```

Drag **Amy Edit** into Applications. The disk image is 0.5 MB, the app 1.7 MB. To start it from a terminal instead:

```sh
target/release/amy build apps/edit/main.amy -o edit
./edit folder            # or files, or nothing for what was open the last time
```

## Use

| | |
| --- | --- |
| <kbd>⌘P</kbd> | go to a file. With `:120` to a line, with `@name` to a function, and with `>` to a command. That list shows the keys of all commands |
| <kbd>⌘D</kbd> | one more cursor at the next place with the same word. <kbd>⌘</kbd> with a click puts one anywhere, <kbd>⌥</kbd> with a drag chooses columns |
| <kbd>⌘F</kbd>, <kbd>⇧⌘F</kbd> | find in this file, or in all |
| <kbd>⌘K</kbd> <kbd>M</kbd>, or a click on the language below | takes other colors, for a text that has no name yet or one that says nothing. It is remembered |
| Hold <kbd>⌘</kbd> | shows the number of each tab: <kbd>⌘2</kbd> goes to the second |
| In the list of files | <kbd>↑</kbd> and <kbd>↓</kbd> go through it, <kbd>→</kbd> and <kbd>←</kbd> open and close a folder, <kbd>Space</kbd> opens a file |

## Speed

A file of 100 MB opens in 19 ms, and a letter takes 0.1 ms, both without the time that the screen needs. It was not always so: the first
version froze within a minute. These are the numbers of an M1 Max that was busy with other work, so look at how they relate:

| | Before | After | Why |
| --- | --- | --- | --- |
| typing over everything that was chosen | never came back | 0.1 ms | the picture was drawn with the cursors from before the key |
| memory after 9,600 steps of the cursor | 21.8 MB | 3.2 MB | the library kept a style for every place of the cursor, see `ARCHITECTURE.md` |
| one step of scrolling, instructions | 3.07 million | 0.79 million | the small picture was read anew each time, and each line was copied |
| 100 MB: indenting all of it | 37 s | 0.34 s | each line was looked for from the start of its piece |
| 100 MB: moving 64,344 cursors | 1.1 s | 19 ms | the same |
| 12 MB in one line: 140,000 cursors | more than 60 s | 14 ms | each cursor read all of the line |

## What it cannot do

There are no extensions, no Git and no language server yet. A line above 20,000 bytes has no colors, and each byte is a column
there. What is not saved is only written down while it is open if it is below 10 MB; closing the window always keeps it.

## How it is made

| | |
| --- | --- |
| `buffer.amy` | the text, in pieces of 64 KB: a change copies one of them, however large the file is |
| `document.amy` | cursors, changes, undo. Every change goes through `_apply`, which returns what takes it back |
| `letters.amy` | which column a letter is in, without asking the font |
| `syntax.amy` | one reader for all languages, each of which is a line in a table. It remembers what every 128th line begins in |
| `view.amy` | draws the lines that can be seen, and handles the keys and the pointer |
| `project.amy`, `session.amy` | the files of a folder, and what was open |
| `app.amy`, `main.amy` | the window, and the thread that searches |

Only `view.amy`, `app.amy` and `main.amy` know that there is a window.
