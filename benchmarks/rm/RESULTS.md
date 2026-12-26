# Results

Made by `run.py --rip PATH`; [the README of amyrm](../../apps/rm/README.md) says what they mean. Apple M1 Max with 8 fast and 2 slow cores,
macOS 27.3, the disk inside of it (APFS), 26 December 2026, commit 66c9304 with `apps/rm` on top. `rip` is rip2 0.9.7. Every file has the same
few bytes. 10 rounds in turns, each with a new tree.

- `floor.c` is the least that a C program needs for the same calls with 4 threads. It shares whole folders, so for one folder it has one thread.
- `rip` copies the first time that it takes something out of a folder, and renames later. For it and for `--bury`, "the space is free" includes
  a second command that empties what they keep.
- Processor time is left out where a second process does the work, since it is not in the number.

## On a quiet computer (load 3)

### 1 file

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 2.8 (2.7) | 2.8 (2.7) | 1.9 (1.8) | 1.2 |
| `amyrm` | 4.1 (4.0) | 4.2 (4.1) |  | 1.9 |
| `amyrm --wait` | 4.1 (3.8) | 4.1 (3.8) | 3.0 (2.8) | 1.9 |
| floor.c, 4 threads | 3.1 (2.8) | 3.1 (2.8) | 1.9 (1.8) | 1.5 |
| `amyrm --bury` | 4.2 (4.0) | 8.6 (8.4) |  | 1.9 |
| rip, first time | 6.3 (6.0) | 11.9 (11.5) |  | 5.0 |
| rip, later | 4.8 (4.6) | 10.5 (10.1) |  | 4.9 |

### 100 files in 5 folders

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 9.1 (8.7) | 9.1 (8.7) | 8.0 (7.8) | 1.2 |
| `amyrm` | 5.9 (5.6) | 11.6 (11.3) |  | 2.0 |
| `amyrm --wait` | 10.6 (10.2) | 10.6 (10.2) | 9.5 (9.1) | 2.1 |
| floor.c, 4 threads | 6.0 (5.8) | 6.0 (5.8) | 9.9 (9.5) | 1.5 |
| `amyrm --bury` | 4.5 (4.2) | 15.9 (15.2) |  | 1.9 |
| rip, first time | 28.1 (26.3) | 40.5 (39.0) |  | 5.1 |
| rip, later | 4.8 (4.6) | 16.8 (16.4) |  | 4.9 |

### 1,000 files in 50 folders

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 90.3 (67.6) | 90.3 (67.6) | 87.1 (66.2) | 1.2 |
| `amyrm` | 7.8 (6.3) | 46.1 (36.1) |  | 2.0 |
| `amyrm --wait` | 48.9 (37.0) | 48.9 (37.0) | 133 (101) | 2.4 |
| floor.c, 4 threads | 39.8 (30.0) | 39.8 (30.0) | 130 (98.5) | 1.5 |
| `amyrm --bury` | 6.4 (4.8) | 61.9 (43.2) |  | 1.9 |
| rip, first time | 277 (212) | 384 (284) |  | 5.2 |
| rip, later | 6.1 (4.9) | 95.2 (72.2) |  | 4.9 |

### 10,000 files in 500 folders

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 948 (827) | 948 (827) | 938 (825) | 1.2 |
| `amyrm` | 9.4 (8.7) | 691 (610) |  | 2.0 |
| `amyrm --wait` | 565 (464) | 565 (464) | 1,965 (1,651) | 2.5 |
| floor.c, 4 threads | 492 (439) | 492 (439) | 1,772 (1,604) | 1.6 |
| `amyrm --bury` | 6.1 (5.5) | 532 (479) |  | 1.9 |
| rip, first time | 2,677 (2,530) | 3,563 (3,329) |  | 5.4 |
| rip, later | 7.2 (6.4) | 891 (774) |  | 4.9 |

### 50,000 files in 2,500 folders

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 4,176 (4,024) | 4,176 (4,024) | 4,137 (3,969) | 1.2 |
| `amyrm` | 8.5 (7.8) | 3,776 (3,489) |  | 2.0 |
| `amyrm --wait` | 3,690 (3,400) | 3,690 (3,400) | 12,928 (12,192) | 2.6 |
| floor.c, 4 threads | 3,498 (3,126) | 3,498 (3,126) | 12,213 (11,350) | 1.6 |
| `amyrm --bury` | 6.3 (5.8) | 3,682 (3,482) |  | 1.9 |
| rip, first time | 14,134 (13,423) | 18,602 (17,462) |  | 6.3 |
| rip, later | 6.1 (5.6) | 4,164 (3,883) |  | 4.9 |

### 20,000 files in one folder

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 1,676 (1,564) | 1,676 (1,564) | 1,438 (1,388) | 3.6 |
| `amyrm` | 14.4 (12.2) | 1,706 (1,631) |  | 2.0 |
| `amyrm --wait` | 1,138 (1,093) | 1,138 (1,093) | 2,086 (1,969) | 2.2 |
| floor.c, 4 threads | 1,652 (1,475) | 1,652 (1,475) | 1,434 (1,295) | 1.5 |
| `amyrm --bury` | 11.8 (10.4) | 1,733 (1,627) |  | 1.9 |
| rip, first time | 5,397 (5,116) | 7,073 (6,822) |  | 5.0 |
| rip, later | 11.4 (10.7) | 1,922 (1,802) |  | 4.9 |

The background needs longer than `--wait` for one folder with 20,000 files, since APFS deletes these about 30 % slower after the folder was
renamed, whoever renames it: 2,282 instead of 1,742 ms with `--wait` (8 rounds in random order). Files that a Python script had written did
not show that, 1,859 and 1,828 ms. The reason is not known.

## How many threads

`amyrm --wait` with `AMY_WORKERS`, 7 rounds in turns, load 4 to 17. Milliseconds, and in brackets the processor time.

| Threads | 10,000 files in 500 folders | 50,000 in 2,500 | 20,000 in one folder |
| --- | ---: | ---: | ---: |
| `rm -rf` | 931 (929) | 8,137 (7,683) | 1,585 (1,423) |
| 1 | 970 (965) | 10,203 (9,103) | 1,557 (1,392) |
| 2 | 715 (1,377) | 6,834 (10,568) | 1,425 (2,185) |
| 3 | 574 (1,588) | 6,302 (11,968) | 1,078 (1,942) |
| **4** | **559 (1,953)** | **6,385 (13,122)** | **1,104 (2,053)** |
| 6 | 672 (2,942) | 5,958 (16,158) | 1,088 (2,079) |
| 8 | 911 (4,412) | 6,235 (19,678) | 1,105 (2,126) |

The computer did other work during the 50,000: everything took twice as long as above, `rm` too.

## A real `node_modules`

131,888 files, 18,342 folders and 6,231 links, 6.2 GB, made by `pnpm install`. One run each, on a busy computer (load 157 to 198), so only the
large differences mean something.

| Seconds | You can go on | The space is free |
| --- | ---: | ---: |
| `rm -rf` | 45.8 | 45.8 |
| `amyrm` | 0.05 | 16.7 |
| `amyrm --wait` | 14.4 | 14.4 |
| `amyrm --bury` | 0.03 | 17.0 |
| rip, first time | 145.4 | 178 |
| rip, later | 0.01 | 39.4 |

## On a busy computer (load 115 at the start, 29 at the end)

Other programs were compiling. Four threads then get more of the processor than one, so `amyrm` looks better here than it is. Trust the first
part. This run and the `node_modules` above used a build from a few hours before, with the same way of deleting.

### 1 file

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 10.6 (6.1) | 10.6 (6.1) | 3.3 (2.9) | 1.2 |
| `amyrm` | 17.1 (10.5) | 17.5 (11.2) |  | 1.9 |
| `amyrm --wait` | 15.3 (7.5) | 15.3 (7.5) | 4.9 (4.2) | 1.9 |
| floor.c, 4 threads | 16.2 (5.1) | 16.2 (5.1) | 3.9 (2.3) | 1.5 |
| `amyrm --bury` | 14.8 (8.0) | 26.4 (19.6) |  | 2.0 |
| rip, first time | 14.5 (11.1) | 34.5 (21.7) |  | 5.0 |
| rip, later | 16.6 (7.8) | 30.2 (19.7) |  | 4.9 |

### 100 files in 5 folders

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 18.5 (14.0) | 18.5 (14.0) | 12.3 (11.2) | 1.2 |
| `amyrm` | 20.1 (8.5) | 27.2 (17.1) |  | 2.0 |
| `amyrm --wait` | 21.0 (18.3) | 21.0 (18.3) | 14.1 (13.2) | 2.2 |
| floor.c, 4 threads | 18.5 (11.7) | 18.5 (11.7) | 14.2 (12.8) | 1.5 |
| `amyrm --bury` | 20.2 (9.2) | 44.9 (33.4) |  | 1.9 |
| rip, first time | 50.1 (37.2) | 83.4 (57.5) |  | 5.1 |
| rip, later | 12.4 (8.5) | 37.6 (27.2) |  | 5.0 |

### 1,000 files in 50 folders

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 112 (100) | 112 (100) | 95.6 (92.8) | 1.2 |
| `amyrm` | 15.0 (9.6) | 78.4 (60.8) |  | 2.0 |
| `amyrm --wait` | 71.1 (60.4) | 71.1 (60.4) | 128 (104) | 2.4 |
| floor.c, 4 threads | 61.1 (49.4) | 61.1 (49.4) | 117 (102) | 1.5 |
| `amyrm --bury` | 11.0 (8.7) | 85.2 (74.1) |  | 2.0 |
| rip, first time | 557 (406) | 680 (533) |  | 5.2 |
| rip, later | 10.6 (8.3) | 131 (112) |  | 4.9 |

### 10,000 files in 500 folders

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 2,527 (2,101) | 2,527 (2,101) | 871 (823) | 1.2 |
| `amyrm` | 16.9 (13.7) | 854 (781) |  | 2.0 |
| `amyrm --wait` | 920 (669) | 920 (669) | 967 (922) | 2.5 |
| floor.c, 4 threads | 760 (494) | 760 (494) | 892 (829) | 1.6 |
| `amyrm --bury` | 8.9 (7.7) | 943 (837) |  | 2.0 |
| rip, first time | 7,961 (6,391) | 10,506 (8,112) |  | 5.5 |
| rip, later | 14.5 (8.4) | 2,129 (1,861) |  | 5.0 |

### 50,000 files in 2,500 folders

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 9,999 (4,303) | 9,999 (4,303) | 4,181 (3,958) | 1.3 |
| `amyrm` | 16.1 (8.1) | 3,588 (2,083) |  | 2.1 |
| `amyrm --wait` | 3,997 (2,496) | 3,997 (2,496) | 4,587 (4,140) | 2.5 |
| floor.c, 4 threads | 3,402 (1,828) | 3,402 (1,828) | 4,508 (4,046) | 1.6 |
| `amyrm --bury` | 9.9 (6.2) | 3,915 (2,044) |  | 1.9 |
| rip, first time | 37,659 (15,008) | 47,028 (19,974) |  | 6.3 |
| rip, later | 14.4 (6.5) | 8,995 (4,901) |  | 4.9 |

### 20,000 files in one folder

| ms: median (least) | You can go on | The space is free | Processor | Memory in MiB |
| --- | ---: | ---: | ---: | ---: |
| `rm -rf` | 3,004 (1,740) | 3,004 (1,740) | 1,926 (1,462) | 3.7 |
| `amyrm` | 23.1 (12.0) | 1,487 (1,150) |  | 2.0 |
| `amyrm --wait` | 1,252 (854) | 1,252 (854) | 2,023 (1,540) | 2.3 |
| floor.c, 4 threads | 2,654 (1,867) | 2,654 (1,867) | 1,883 (1,478) | 1.5 |
| `amyrm --bury` | 15.2 (10.4) | 1,559 (1,234) |  | 1.9 |
| rip, first time | 8,653 (5,372) | 11,744 (7,377) |  | 5.1 |
| rip, later | 19.0 (10.9) | 3,010 (1,940) |  | 4.9 |

## Not measured

Linux. The program and its tests ran there in a virtual machine, but its speed was not measured. Also not measured: network and external disks,
and whether the background slows down other work.
