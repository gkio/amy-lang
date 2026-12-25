<p align="center">
  <img alt="Amy, a Jack Russell with a pink bandana, listens with a stethoscope" src="../../assets/mascot/stethoscope.webp" height="230">
</p>

<h1 align="center">System Status</h1>

<p align="center">
  How your Mac is doing, one click away in the menu bar.<br>
  While it is closed, it needs less than 10 ms of the processor in 40 seconds.
</p>

<p align="center">
  <a href="#install">Install</a> &nbsp;·&nbsp;
  <a href="#use">Use</a> &nbsp;·&nbsp;
  <a href="#what-it-costs">What it costs</a> &nbsp;·&nbsp;
  <a href="#what-it-does-not-say">Limits</a> &nbsp;·&nbsp;
  <a href="#how-it-is-made">How it is made</a>
</p>

<p align="center">
  <img alt="The panel: 29 GB of storage available, a battery at 72 %, a chart with the load of the processors of the last four minutes, memory used and free, the speed of the Wi-Fi, and two other disks with their free space" src="images/panel.webp" width="380">
</p>

- **Free space** of the Mac and of every disk that is plugged in.
- **Memory** used and free, and whether it gets tight.
- **The processors** of the last four minutes, and the three apps that use them most.
- **Battery and network:** how long it lasts, and how fast it is just now.

## Install

You need macOS 14 or later, and [Rust and `clang`](../../README.md#try-it). There is no finished download yet, so build it from here:

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo build --release
target/release/amy build --dmg apps/stats/main.amy -o SystemStatus.dmg
open SystemStatus.dmg
```

Drag **System Status** into Applications and open it. Small bars with the load of the last 80 seconds appear in the menu bar: click them.

It asks for no permission, and sends nothing anywhere.

## Use

| | |
| --- | --- |
| The gear | chooses which number stands in the menu bar: load, memory, network, free storage or none |
| `⋮` | opens Activity Monitor or "About This Mac", and quits |
| The buttons | open the page of System Settings that can do something about it |

## What it costs

On an M1 Max that was busy with other work, with 804 processes of this user:

| | |
| --- | --- |
| one look at everything, once per second while the panel is open | 1.6 ms of processor time |
| the open panel with its motion | 0.62 s in 20 s, 3 % of one processor. `top -s 1` took 6.4 s in 26 s |
| the closed panel | one question every two seconds: less than 10 ms in 40 s. Each change of the sign adds 2 ms, and free storage there 11 ms per minute and disk |
| battery, plug, connection and disks | nothing until macOS says that one of them changed |
| memory | 40 MB open, 32 MB closed, nearly all of it from AppKit and Metal. Its own values are 0.2 MB |
| 1,000 and 4,000 looks | 203,723 and 205,135 bytes at most, and every allocation was freed |
| 1,000 and 4,000 painted pictures | 2,446,356 and 2,446,412 bytes at most |

What made it cheaper:

| | Before | After | Why |
| --- | --- | --- | --- |
| the open panel, 20 s | 1.31 s | 0.62 s | its height was set anew for each picture, because windows are whole points high and the content was not. And 60 pictures per second look the same here as 120 |
| one look, instructions | 9.6 million | 6.0 million | the kernel was also asked about processes of others, which do not tell |
| the closed panel, 30 s | up to 0.64 s | less than 10 ms | what moved when it was closed never came to rest, so the clock of the screen went on |
| asking for the disks, once per minute | 21.5 ms | 10.8 ms | macOS takes 11 ms per disk to say what it could empty, and was asked twice about the first |
| memory while closed | 37 MB | 32 MB | the pictures of a panel that nobody sees are given back |

Compared once with the tools of macOS: the load with `top` (78.0 and 22.0 % against 77.8 and 22.2 %), memory with `vm_stat` (44.20 GB against
44.14), 20 seconds of network with `netstat` (350,645 bytes received against 355,164, which counted a moment longer), the battery with
`pmset`, and the size of the disk with `df`.

## What it does not say

- Processes of other users and of the system do not tell what they use without rights, so `WindowServer` is never among the apps.
- Disks that Finder hides are not in the list, nor are images that are full, as most downloads are.
- "Available" on the disk is what Finder says: with the caches that the system would empty. `df` said 37.1 GB where this says 43.1.
- There is no "Free Up" for memory, because emptying caches makes a Mac slower, and no speed test, because it would send something to
  somebody else.

## How it is made

| | |
| --- | --- |
| `system.amy` | asks the kernel: load, processes, memory, network, battery, model |
| `history.amy` | the last five minutes in 29 bars. It never grows, and a night of sleep leaves a gap |
| `board.amy` | what is known, and how often it is worth asking. A thread writes, the panel reads |
| `panel.amy`, `sheet.amy` | shows the board. A button only says where to go, so tests need no window |
| `apple.amy`, `bell.amy` | symbols, icons and settings of macOS; a pipe that wakes the thread when the panel opens, or when `changed` of `"ui"` says that a battery, a connection or a disk did |
| `main.amy` | puts them together |

Only `main.amy` knows that there is a menu bar.
