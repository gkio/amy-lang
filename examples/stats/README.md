# System Status

What the computer does, in the menu bar of macOS: small bars with the load of the last 80 seconds and a number. A click brings a panel
down with the disk, the battery, the processors of the last five minutes and the apps that use them most, memory, and the network.

```sh
amy build examples/stats/main.amy -o stats
./stats
```

The gear chooses what stands in the menu bar, `⋮` has "Quit". All of it is asked for without any rights and without starting
another program. The buttons open the page of the system that can do something about it.

## How it is made

| | |
| --- | --- |
| `system.amy` | asks the kernel: load, processes, memory, network, battery, model |
| `history.amy` | the last five minutes in 29 bars. It never grows, and a night of sleep leaves a gap |
| `board.amy` | what is known, and how often it is worth asking. A thread writes, the panel reads |
| `panel.amy`, `sheet.amy` | shows the board. A button only says where to go, so tests need no window |
| `apple.amy`, `bell.amy` | symbols, icons and settings of macOS; a pipe that wakes the thread when the panel opens |
| `main.amy` | puts them together |

Only `main.amy` knows that there is a menu bar.

## What it costs

On an M1 Max that was busy with other work, with 804 processes of this user:

| | |
| --- | --- |
| one look at everything, once per second while the panel is open | 1.6 ms of processor time |
| the open panel with its motion | 0.62 s in 20 s, 3 % of one processor. `top -s 1` took 6.4 s in 26 s |
| the closed panel | one question every two seconds: less than 10 ms in 40 s. Each change of the sign adds 2 ms |
| memory | 40 MB open, 32 MB closed, nearly all of it from AppKit and Metal. Its own values are 0.2 MB |
| 1,000 and 4,000 looks | 203,723 and 205,135 bytes at most, and every allocation was freed |
| 1,000 and 4,000 painted pictures | 2,446,356 and 2,446,412 bytes at most |

What made it cheaper:

| | Before | After | Why |
| --- | --- | --- | --- |
| the open panel, 20 s | 1.31 s | 0.62 s | its height was set anew for each picture, because windows are whole points high and the content was not. And 60 pictures per second look the same here as 120 |
| one look, instructions | 9.6 million | 6.0 million | the kernel was also asked about processes of others, which do not tell |
| the closed panel, 30 s | up to 0.64 s | less than 10 ms | what moved when it was closed never came to rest, so the clock of the screen went on |
| memory while closed | 37 MB | 32 MB | the pictures of a panel that nobody sees are given back |

Compared once with the tools of macOS: the load with `top` (78.0 and 22.0 % against 77.8 and 22.2 %), memory with `vm_stat` (44.20 GB against
44.14), 20 seconds of network with `netstat` (350,645 bytes received against 355,164, which counted a moment longer), the battery with
`pmset`, and the size of the disk with `df`.

## What it does not say

- Processes of other users and of the system do not tell what they use without rights, so `WindowServer` is never among the apps.
- "Available" on the disk is what Finder says: with the caches that the system would empty. `df` said 37.1 GB where this says 43.1.
- There is no "Free Up" for memory, because emptying caches makes a Mac slower, and no speed test, because it would send something to
  somebody else.
