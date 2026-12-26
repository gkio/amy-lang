# Language server

`amy lsp` tells an editor what is wrong in a file while you type, what a name is, where it comes from and what could
stand at the cursor. It needs no project file, never runs your program, and writes nothing.

## VS Code

Build Amy as in the [README](../README.md#try-it), then package and install the extension:

```sh
cd editors/vscode && npm ci && npm run package
code --install-extension ../../target/amy.vsix
```

It starts the `amy` in your `PATH`; `cargo install --path crates/amy_cli --locked` in the main folder puts it there. If yours is somewhere else, put its absolute path into the setting `amy.path`, such as
`/Users/me/amy-lang/target/release/amy`. Only your own settings count, not those of a folder. In a folder that you do not
trust, only colours and snippets work.

## Other editors

Any editor that speaks the [Language Server Protocol](https://microsoft.github.io/language-server-protocol/) can start
`amy lsp` for files that end in `.amy`, and talks to it over standard input and output. In Neovim 0.11:

```lua
vim.filetype.add({ extension = { amy = "amy" } })
vim.lsp.config("amy", { cmd = { "/absolute/path/of/amy", "lsp" }, filetypes = { "amy" } })
vim.lsp.enable("amy")
```

## If something does not work

- **Only colours, no errors.** Is the folder trusted? Does `amy lsp` start in a terminal? It then waits silently for
  input; end it with Ctrl+C. An older `amy` prints how it is used instead.
- **"Amy is not installed".** VS Code started from the Dock does not always see the `PATH` of your terminal. Set `amy.path`.
- **Strange answers after building Amy again.** The server is still the old one: run `Developer: Reload Window`.
- **"The compiler stopped unexpectedly" or "took too long".** That is a mistake in Amy, not in your file. The server
  goes on with the next change. In VS Code, the output panel `Amy` has the details.

## What it knows

Errors are those of `amy run`, at the same places. Since the compiler stops at the first mistake in most functions, more can
appear after one is fixed. Types, definitions and completion also work in a file with mistakes: whatever is wrong is left
out, and the rest is checked as usual.

It says nothing rather than something wrong:

- Names from the standard library have types, but no definition to go to.
- The keys in `{ name: "Ada" }` have no answers yet.
- In a generic function, the types are those it is called with, all of them. If nothing calls it, `T` is just `T`.
- `this` leads to the method it stands in.

There is no renaming, formatting or search for uses.

## How it works

One process listens. It holds the open texts and what is known about them, and never compiles. Others do that: usually
two, and up to four when there is a lot to do. They get one job after another, each with all open texts, and read the
other files from the disk.

```
editor ⇄ server.rs ⇄ documents.rs        one process, as long as the editor is open
              ⇅
          workers.rs ⇄ analysis.rs → the compiler up to the checker        two processes, now and then replaced
```

**Nothing is done twice, or without need.** That is how the servers for other languages are fast, and there are four parts to it here:

- *What a program imports stays checked.* All that the checker knows only grows: what a file adds comes after what was there
  before. So a process checks the imports once, then the file that is being edited, answers, and goes back to where
  only the imports were checked ([`keep.rs`](../crates/amy_checker/src/keep.rs)). The next version of the file costs only itself.
- *The standard library is taken to be right.* Only what it declares is read, not what its functions do, until a program
  uses generic code of it with types of its own. A test checks all of it. That halves the time to the first answer.
- *Questions about names are answered in advance.* After each check, the process sends what every name in the file means.
  Hover and definition only look it up. Any change to a file of the program throws that away.
- *Only the last text counts.* While someone types, a check starts when all edits that have arrived are made.

**What if that is not enough?** Then the job is done from nothing, as `amy run` does it: when a file that is imported has a mistake
itself, or when the program uses something of it in a way that changes how that has to be checked. The answer is the
same, only later. A test asks about every program in `crates/amy_cli/tests/cases`, whole and damaged, and compares all three ways.

**Why other processes?** The compiler never frees text and names, since it normally ends soon. It also works
recursively, and a program with 9,000 functions that call each other in long expressions overflows its stack, which
nothing in Rust can catch. A process solves both: after 2 MB of text, not counting the imports once, another one takes its place, and one that crashes or
takes too long costs one answer. Threads in one process would be as fast, but gone with the first overflow.

**Is an answer ever old?** Files that are open count as they are in the editor. Of other files, editors such as VS Code tell when they change
on the disk, and then the server looks at them again. For an editor that does not, it looks at them for each answer.

**What takes long?** One very large file, since all of the edited file is checked again. [The measurements](../benchmarks/lsp/README.md)
have the numbers.

**Errors come from the strict compiler, answers from a tolerant one.** It is the same code. When a question is asked, the
parser ends a statement at a mistake and goes on with the next, and the checker gives whatever is wrong the type `never`,
which fits everywhere.

**Which files are checked again?** Each open file is the start of a program. The check reports every file it read, and those it missed.
When one of them changes, the check starts over, and nobody waits for the old one. Errors are shown once all programs that read a file are done.

**Limits.** Four jobs run at once and 64 requests wait; the oldest beyond that gets an error. A job may take 10 seconds and
a message may have 64 MB.

`serde_json` is Amy's only dependency. The server reads JSON from programs that Amy does not control, with escapes, surrogates
and nesting that are easy to get wrong. The compiler itself does not use it.

## Tests

Most cases are one line in [`tests.rs`](../crates/amy_lsp/src/tests.rs): the program, `$0` for the cursor, and the answer.

```rust
hover("const n = 1\nprint(n$0)", "n: i64");
definition("let $[a$] = 1\nprint(a$0)");
completes("const label = \"Amy\"\nlabel.$0", &["length"]);
mistake("print($[x$])", "`x` is not defined");
```

| Command | |
| --- | --- |
| `cargo test -p amy_lsp tests::` | those cases, without starting a process |
| `cargo test -p amy_lsp cases::` | questions about all programs in `crates/amy_cli/tests/cases`, whole and damaged, and whether every way to an answer leads to the same; `AMY_QUESTIONS=10` asks more |
| `cargo test --test lsp` | whole conversations with `amy lsp` |
| `cd editors/vscode && npm run check && npm test` | the extension |
| `cd editors/vscode/test/grammar && npm install && npm test` | the colours, also of all real programs; [those on GitHub](github-highlighting.md) are others |
| `npm run package && npm run smoke -- $PWD/../../target/release/amy` | the packaged extension in a real VS Code with its own settings |

## What was learned from others

| Source | What it led to here |
| --- | --- |
| [LSP 3.17](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/) | lengths in bytes, UTF-16 positions, the order of a conversation, an answer to every request including cancelled ones |
| [rust-analyzer's architecture](https://rust-analyzer.github.io/book/contributing/architecture.html) | the parser never fails; only `server.rs`, `documents.rs` and `analysis.rs` know the protocol, and the compiler does not |
| [rust-analyzer's tests](https://github.com/rust-lang/rust-analyzer/blob/master/docs/book/src/contributing/style.md) | the program with `$0` in the test itself |
| [gopls' tests](https://github.com/golang/tools/blob/master/gopls/doc/contributing.md) | conversations that wait for a state instead of a time, and show what was said when they fail |
| [gopls' benchmarks](https://github.com/golang/tools/tree/master/gopls/internal/test/integration/bench) | a program from outside that waits for the right answer |
| [VS Code's guide](https://code.visualstudio.com/api/language-extensions/language-server-extension-guide) and [workspace trust](https://code.visualstudio.com/api/extension-guides/workspace-trust) | an extension that only starts the server, and no program chosen by a folder |
| [Rust](https://doc.rust-lang.org/rustc/tests/), [Go](https://pkg.go.dev/testing) and [Bun](https://bun.com/docs/test) tests | plain tests in a list, and one name to run a part of them |
| [typescript-language-server](https://github.com/typescript-language-server/typescript-language-server) and [Bun](https://bun.com/docs/runtime) | `--bun` is needed, or the server runs in Node; the benchmark looks at which processes really run |
