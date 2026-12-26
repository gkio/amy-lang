# What does a function use?

The largest program in Amy so far: 2,400 lines that read a JavaScript or TypeScript project and show what a function
uses, as a tree, or who uses it.

```sh
amy build apps/calls/main.amy -o calls
./calls vscode/src localize
./calls vscode/src localize --users --depth 2
./calls vscode/src --list
```

```
localize  vs/nls.ts:82:17
├─ _format  vs/nls.ts:24:10
│  ├─ ? message.replace()
│  ├─ isPseudo  vs/nls.ts:12:7
│  │  ├─ getNLSLanguage  vs/nls.messages.ts:17:17
│  │  ├─ document  vs/nls.ts:11:15
│  │  └─ ? .indexOf()
│  └─ ? result.replace()
└─ lookupMessage  vs/nls.ts:94:10
   └─ getNLSMessages  vs/nls.messages.ts:13:17
```

`?` marks a call whose function depends on the type of a variable, which this program does not know. It says so instead
of guessing. `--depth 2` ends the tree there, `file.ts:name` picks one of several with the same name, and `--list`
prints every use in the project as `file:line:column -> file:line:column`.

## How it works

| File | |
| --- | --- |
| `files.amy` | the files of the project, without what `.gitignore` and `.git/info/exclude` leave out, found by [`apps/files`](../files/README.md), and which of them an import means, by [`apps/resolve`](../resolve/README.md) |
| `scan.amy`, `names.amy` | splits a file into tokens; every name becomes a number |
| `parse.amy` | reads the whole syntax of JavaScript, TypeScript and JSX once, and notes who is declared where and who uses whom (`facts.amy`); there is no syntax tree |
| `links.amy` | connects the files, also through those that pass exports on |
| `tree.amy` | prints the tree |

## Is it right?

`compare.mjs` asks the TypeScript compiler where every name leads and compares. In the source of VS Code 1.105.0, with
4,655 files that TypeScript checks:

| | Uses |
| --- | ---: |
| the same | 259,053 |
| different | 302 |
| marked with `?` or left out, because it takes types to know | 15,255 |
| left out, because they name the fields of a type | 78 |

Of the 302, 246 lead to an `export import a = b`, and TypeScript says `b`; the others lead to a function in an object,
and TypeScript to its declaration in the type of that object. `crates/amy_cli/tests/calls` has a small project with the harder cases.

## How fast is it?

The whole source of VS Code, on an M1 Max; medians of 7 runs with `benchmarks/calls/run.py`:

| Program | Seconds | Processor seconds | Memory |
| --- | ---: | ---: | ---: |
| this one | 0.52 | 0.51 | 69 MiB |
| TypeScript 7.1.2, in Go | 0.49 | 3.48 | 956 MiB |
| tsrs 7.1.0, in Rust | 0.18 | 1.21 | 513 MiB |

The other two only read and parse here (`--noCheck`), but this is not the same work: they build a syntax tree, also of
the types of the language, and do not connect the functions. They use several cores and this program only one, since Amy
has no threads yet.
