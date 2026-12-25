<p align="center">
  <img alt="Amy, a Jack Russell with a pink bandana, holds a pencil as tall as she is" src="../../assets/mascot/pencil.webp" height="230">
</p>

<h1 align="center">Amy Edit</h1>

<p align="center">
  A text editor for macOS that opens 100 MB in 19 ms.<br>
  Several cursors, 56 themes, colors for 19 languages, and nothing to set up.
</p>

<p align="center">
  <a href="#install">Install</a> &nbsp;·&nbsp;
  <a href="#use">Use</a> &nbsp;·&nbsp;
  <a href="#speed">Speed</a> &nbsp;·&nbsp;
  <a href="#what-it-cannot-do">Limits</a> &nbsp;·&nbsp;
  <a href="#how-it-is-made">How it is made</a>
</p>

<p align="center">
  <img alt="The window: on the left the files of a project with their icons and the folder edit open, on the right three tabs, a file with colored words, and a small picture of the whole file" src="images/window.webp" width="760">
</p>

- **Goes anywhere:** <kbd>⌘P</kbd> finds a file, a line, a function or a command.
- **Many cursors:** one for each place with the same word, or a column of them.
- **Searches in all files** while you type.
- **Looks as you like it:** 50 themes from VS Code, black and white, and an icon for each kind of file.
- **Loses nothing:** what was open is there again after a restart, also what you never saved.

## Install

You need macOS 14 or later, and [Rust and `clang`](../../README.md#try-it). There is no finished download yet, so build it from here:

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo build --release
target/release/amy build --dmg apps/edit/main.amy -o AmyEdit.dmg
open AmyEdit.dmg
```

Drag **Amy Edit** into Applications. The disk image is 0.7 MB, the app 2.2 MB. To start it from a terminal instead:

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
| <kbd>⌘K</kbd> <kbd>⌘T</kbd>, or the palette below | chooses a theme. The window shows each one while you go through the list |
| Hold <kbd>⌘</kbd> | shows the number of each tab: <kbd>⌘2</kbd> goes to the second |
| In the list of files | <kbd>↑</kbd> and <kbd>↓</kbd> go through it, <kbd>→</kbd> and <kbd>←</kbd> open and close a folder, <kbd>Space</kbd> opens a file |

### Themes

<img alt="The list of themes over the window, each with five dots in its colors on its own background" src="images/themes.webp" width="760">

**Amy** and **Black and white** follow the system, light or dark. The others are always the same: Dracula, One Dark Pro, Tokyo Night, Catppuccin,
Nord, Gruvbox, Solarized, GitHub, Monokai and 40 more, mostly the ones with the most installs in the marketplace of VS Code whose license allows it.
[NOTICE.md](NOTICE.md) names everybody who made them, and the icons.

## Speed

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/speed-dark.svg">
  <img alt="Bar charts for Amy Edit, Sublime Text and Zed. Until the window is there: 274, 444, 470 ms. Memory after the start: 89, 222, 167 MB. From a key to the screen: 16, 22, 26 ms. Processor time to open 10 MB: 0.18, 1.93, 5.01 s. 100 MB until the window is there: 285, 456, 1,297 ms. Instructions for a step of scrolling: 3.3, 11.6, 32.8 million." src="images/speed-light.svg">
</picture>

<details>
<summary>All numbers, and how they were measured</summary>

| | Amy Edit | Sublime Text | Zed | Runs of each |
| --- | --- | --- | --- | --- |
| Start with 92 KB: window | **274 ms** | 444 ms | 470 ms | 10, 6, 6 |
| Processor time | **180 ms** | 753 ms | 1,097 ms | |
| Memory | **89 MB** | 222 MB | 167 MB | |
| Start with 10 MB: window | **285 ms** | 474 ms | 576 ms | 2 |
| Processor time | **0.18 s** | 1.93 s | 5.01 s | |
| Memory | **100 MB** | 256 MB | 478 MB | |
| Start with 100 MB: window | **285 ms** | 456 ms | 1,297 ms | 2 |
| Processor time | **0.20 s** | 2.20 s | 4.17 s | |
| Memory | **191 MB** | 352 MB | 445 MB | |
| A letter: until it can be seen | **16 ms** | 22 ms | 26 ms | 6, 2, 2 |
| The slowest 5 % | **24 ms** | 33 ms | 34 ms | |
| Instructions | **6.0 M** | 32.2 M | 209 M | |
| A step of scrolling: until it can be seen | **15 ms** | 21 ms | 28 ms | 2 |
| Instructions | **3.3 M** | 11.6 M | 32.8 M | |
| Memory while scrolling | **114 MB** | 220 MB | 198 MB | |
| At rest, processor time in a second | 0.7 ms | **0.6 ms** | 20 ms | 1 |

Medians on an M1 Max with macOS 27 on 25 December 2026, in turns, while other work kept the computer busy: look at how they relate. Sublime Text is
build 4200, Zed 1.33.0. Each had an empty session, letters and lines of the same size, and the small picture at the right. Zed had its language
servers, Git and AI turned off, which the others do not have. The time is from the event to the picture, on a screen with 60 pictures a second.
Zed was never quite at rest, so its start was counted for 4 seconds. One of the runs of typing in Amy Edit took 2.5 times the instructions. That is not explained yet.

</details>

An empty window of macOS alone takes 724 of the 876 million instructions of a start. A file of 100 MB opens in 19 ms, and a letter takes 0.1 ms, both without the time that the screen needs. It was not always so: the first
version froze within a minute. These are the numbers of an M1 Max that was busy with other work, so look at how they relate:

| | Before | After | Why |
| --- | --- | --- | --- |
| typing over everything that was chosen | never came back | 0.1 ms | the picture was drawn with the cursors from before the key |
| memory after 9,600 steps of the cursor | 21.8 MB | 3.2 MB | the library kept a style for every place of the cursor, see `ARCHITECTURE.md` |
| one step of scrolling, instructions | 3.07 million | 0.79 million | the small picture was read anew each time, and each line was copied |
| 100 MB: indenting all of it | 37 s | 0.34 s | each line was looked for from the start of its piece |
| 100 MB: moving 64,344 cursors | 1.1 s | 19 ms | the same |
| 12 MB in one line: 140,000 cursors | more than 60 s | 14 ms | each cursor read all of the line |
| 10 MB that are not saved: letters later than 95 ms | up to 35 of 80 | none | what is open was written to the disk between two pictures |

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
| `themes.amy`, `icons.amy` | the colors in `themes.txt`, and the pictures in `icons/`, each unpacked when it is drawn for the first time |
| `project.amy`, `session.amy` | the files of a folder, and what was open |
| `app.amy`, `main.amy` | the window, and the threads that search and that write down what is open |

Only `view.amy`, `app.amy` and `main.amy` know that there is a window.
