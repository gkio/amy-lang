# Formatting JSON

`run.py` compares [amyjsonfmt](../../examples/jsonfmt) with other formatters and libraries, `check.py` compares what they
write.

```sh
benchmarks/jsonfmt/run.py                    # everything, about 15 minutes on an idle Mac
benchmarks/jsonfmt/run.py build              # only downloads, builds and makes the files, all with fixed versions
benchmarks/jsonfmt/run.py memory report      # one part: memory, threads, command, held
```

Before anything is measured, the result of each program is compared with Amy's: ¹ has another layout, ² has other tokens,
which means that it changed numbers or texts. Only the same bytes get a ratio, which is the other program's time divided
by Amy's: 2.00× needs twice as long. Each program runs in a process of its own with one round, and with as many as fit
into 25 ms. The difference is what counts, so that starting and reading the file cost nothing. The programs take turns,
ten times, every second time in the other order, and the median counts. Cycles are those of the fast cores.

`checks nothing` means that the program accepts texts that are not JSON. Where the same program is there a second time
with a check in front, that one does the same work as Amy. A new process is measured from standard input to nowhere.

The files: three that most JSON libraries are compared with, as they are, without spaces, and with random spaces; a
large one with papers; and made ones, the same every time: a small configuration, numbers, texts with many escapes, 120
levels in each other, an object with 40,000 keys, an array with 150,000 entries, and texts of random length.
