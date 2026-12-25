# Amy Edit

A text editor in 2,400 lines of Amy: several cursors, colors for 19 languages, a small picture of the file, going to any
file, line or function, searching in all files, and a session that is there again after a restart, with everything that was
not saved.

```sh
amy build examples/edit/main.amy -o edit
./edit folder            # or files, or nothing for what was open the last time
amy build --dmg examples/edit/main.amy    # as an app with an icon: 1.7 MB, and 0.5 MB in the disk image
```

`⌘P` goes to a file, and `:120`, `@name` and `>command` in it to a line, a function or a command. That list also shows the
keys of all commands. Whoever holds `⌘` for a moment sees the numbers of the tabs. `⌘D` adds a cursor at the next place with the same word, `⌘` with a click anywhere, and `⌥` with a drag
chooses columns.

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

## What had to be improved

The first version was fast with every file that it was tried with, and froze within a minute when somebody used it. These are the
numbers of an M1 Max that was busy with other work, so look at how they relate:

| | Before | After | Why |
| --- | --- | --- | --- |
| typing over everything that was chosen | never came back | 0.1 ms | the picture was drawn with the cursors from before the key |
| memory after 9,600 steps of the cursor | 21.8 MB | 3.2 MB | the library kept a style for every place of the cursor, see `ARCHITECTURE.md` |
| one step of scrolling, instructions | 3.07 million | 0.79 million | the small picture was read anew each time, and each line was copied |
| 100 MB: indenting all of it | 37 s | 0.34 s | each line was looked for from the start of its piece |
| 100 MB: moving 64,344 cursors | 1.1 s | 19 ms | the same |
| 12 MB in one line: 140,000 cursors | more than 60 s | 14 ms | each cursor read all of the line |

With 100 MB, it opens in 19 ms, and a letter takes 0.1 ms, both without the time that the screen needs.

Known limits: a line above 20,000 bytes has no colors, and each byte is a column there. What is not saved is only written down
while it is open if it is below 10 MB; closing the window always keeps it.
