# AmyBuild

A development server for HTML, CSS and native JavaScript modules, written in Amy. Edits show in the browser without loading
the page again. This is the first milestone of [#45](https://github.com/gkio/amy-lang/issues/45); it does not build for
production yet.

```sh
amy build apps/amybuild/amybuild.amy -o amybuild
./amybuild dev my-app            # [--port 5173]
```

## What an edit does

| Changed | The page |
| --- | --- |
| a style sheet, also one that another `@import`s | loads that sheet again |
| a module that accepts itself, or that whoever imports it accepts | runs the new module, and keeps its state |
| a module that nobody accepts, a page, any other file | loads again |
| a module in an import cycle that a change has to go through | loads again |
| something broken: a syntax error, a missing import, a deleted file | stays, and shows where the problem is until it is gone |

```js
if (import.meta.hot) {
  import.meta.hot.accept('./greet.js', (greet) => show(greet.greet()))   // or accept() for the module itself
  import.meta.hot.dispose(() => clearInterval(timer))                    // before the new one runs
}
```

## What it does not do yet

TypeScript and JSX, packages of npm (`import "react"`), CSS imported by JavaScript, CSS modules, source maps, and
`amybuild build`, `preview` and `analyze`. Imports need `./`, `../` or `/`; `.js` and `/index.js` may be left out.

Only files below the folder are served, none that start with a dot, none through a link that leads outside, and only to
requests for `localhost` or `127.0.0.1`.

## How it works

| File | |
| --- | --- |
| `scan.amy` | what a script, a style sheet or a page imports, with [jsparse](../jsparse) for scripts |
| `graph.amy` | who imports whom, and what a change means; no files and no connections |
| `project.amy` | the files: which are served, what has changed, what a browser gets |
| `server.amy`, `websocket.amy` | HTTP and WebSocket |
| `client.amy` | the script in the page |

A changed module gets a new URL (`?v=1`), and so does every module between it and the one that accepts it. That way the
browser never has two instances of one module by accident.

The system tells the server that a file has changed (kqueue on macOS, inotify on Linux), and the server then asks for size
and time of each file that a browser has asked for, and reads those that differ. A file that is empty or gone is looked at a
second time, since an editor may be writing it. With 1,000 files, an idle server uses 2 % of one processor core.

## Measured

Against Bun 1.5.0 on the same generated app in the same headless Chrome, taking turns, on a busy M1 Max (load 13 to 30),
so small differences mean nothing. Median; 3 or 4 rounds of 100 edits each.

| | AmyBuild, 10 modules | Bun | AmyBuild, 1,000 modules | Bun |
| --- | ---: | ---: | ---: | ---: |
| JS edit to changed page | 3.0 ms | 4.6 ms | 2.4 ms | 2.5 ms |
| CSS edit to changed page | 3.1 ms | 3.2 ms | 2.2 ms | 1.7 ms |
| first page | 49 ms | 67 ms | 592 ms | 119 ms |
| memory | 2.9 MiB | 40 MiB | 4.8 MiB | 92 MiB |

The first page of a large app is where it loses: Bun sends one bundle, AmyBuild a file for each module.

`node benchmarks/amybuild/compare.mjs ./amybuild` repeats it, with Vite and Rsbuild as well.
