# AmyBuild

A development server for web apps in JavaScript, TypeScript, JSX and CSS, with packages of npm, written in Amy. Edits show in the browser without loading
the page again. It does not build for production yet: [#45](https://github.com/gkio/amy-lang/issues/45).

```sh
amy build apps/amybuild/amybuild.amy -o amybuild
./amybuild dev my-app            # [--port 5173]
```

## What an edit does

| Changed | The page |
| --- | --- |
| a style sheet of the page or of a script, also one that another `@import`s | gets the new rules |
| a React component or a hook | draws it again and keeps its state, unless its hooks are others now |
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

## What it understands

- **TypeScript and JSX**: `.ts`, `.mts`, `.cts`, `.tsx`, `.jsx`. Types are only removed, never checked. Enums, namespaces,
  `constructor(private a)` and `experimentalDecorators` work. From the closest `tsconfig.json` come `paths`, `baseUrl`,
  `target`, `useDefineForClassFields`, `jsxImportSource` and `extends`. Imports that only types need go away.
- **React Refresh**, without a plugin or package for it.
- **Packages** from every `node_modules` above the file, with `exports`, `imports`, `browser`, `module` and `main`, links of a
  workspace, and code for Node (`require`, `module.exports`). What only Node has, such as `fs`, is an empty object.
- `import "./a.css"`, `import data from "./a.json"`, and the address of any other file: `import logo from "./logo.svg"`.
  `?url` gives the address of every file, `?raw` its text.
- **CSS modules**, `a.module.css`: classes, ids and keyframes get names of their own, with `composes`, `:global` and `:local`.
- `import.meta.glob("./pages/**/*.{ts,tsx}", { eager, import, query })`, also with files that come later.
- `import.meta.env` with `VITE_…` from the `.env` files, `import.meta.hot`, `process.env.NODE_ENV`, and files in `public/`.

## What it does not do yet

Sass, `@value` in CSS modules, `?worker`, workers in TypeScript, columns in source maps, and `amybuild build`,
`preview` and `analyze`. No Vue or Svelte files, no `namespace A.B`, no `emitDecoratorMetadata`. A changed `tsconfig.json` or
`package.json` needs a new start.

Only files below the folder are served, none that start with a dot, none through a link that leads outside, and only to
requests for `localhost` or `127.0.0.1`. A file elsewhere, as in a workspace, is served only if a script imports it.

## How it works

A browser that has to ask for 1,000 files takes half a second for that alone. So it gets one script for the page, in which
each module is a function, and after an edit only the modules that changed, over a WebSocket. Nothing is minified, and every
line stays a line.

| File | |
| --- | --- |
| `types.amy` | makes JavaScript of TypeScript and JSX, and finds the components |
| `resolve.amy`, `glob.amy` | which file an import means, and which files a pattern |
| `css.amy` | gives the names in a CSS module to that file alone |
| `script.amy`, `scan.amy` | what a script, a style sheet or a page needs and offers, with [jsparse](../jsparse) for scripts |
| `link.amy`, `scope.amy` | makes a function of a module, finds circles, and says when an import leads nowhere |
| `graph.amy` | who imports whom, and what a change means; no files and no connections |
| `project.amy` | the files: which are served, what has changed, what a browser gets |
| `server.amy`, `websocket.amy` | HTTP and WebSocket |
| `client.amy` | the script in the page: runs the modules, and puts new ones in their place |

- The server starts reading before anybody asks, with all processors, and sends the page at once, while it still reads the
  rest.
- TypeScript becomes JavaScript as text: types turn into spaces, so lines and mostly columns stay, and the result is read
  again as JavaScript. Twice as much to read, but nobody else has to know what a type is. All 11,324 files of VS Code
  take 1.2 s of one processor.
- An import is a constant of the function, since whatever it comes from has run before. Only what changes later
  (`export let`), and what is in a circle, is looked up at each use.
- A module offers only what somebody imports. That made the first page a third faster to run. If an edit needs more, the
  module that is already running gives it, without running again.
- `import()` of a name that is only known in the browser asks the server, so that no module exists twice.
- The system says which file has changed (kqueue on macOS, inotify on Linux). A file that is empty or gone has to stay so
  for 50 looks, since a program may be about to write it.

`test/browser.mjs` runs `test/app/forms` twice, as AmyBuild sends it and as the browser loads the same files by itself. Both
have to do the same in the same order. TypeScript was compared with esbuild: of the files of VS Code, the 6,659 without enums,
decorators or fields in constructors are the same program, but for 8 where an import too many stays or fields are written
another way; the rest is run, not compared. 66 packages of npm (React, MUI, D3, Three, lodash, Apollo, ...) offer the same
names as in a bundle of esbuild.

## Measured

The same generated app in the same headless Chrome, taking turns, on a busy M1 Max (load 18 to 39), so small differences
mean nothing. Bun 1.5.0, Vite 8.4.6, Rsbuild 2.3.10; medians of 3 rounds with 25 to 30 edits each, and of 14 rounds with 12
edits for 10 modules, where Vite and Rsbuild are from a run of their own.

| 10 modules | AmyBuild | Bun | Vite | Rsbuild |
| --- | ---: | ---: | ---: | ---: |
| first page | 56 ms | 62 ms | 466 ms | 552 ms |
| JS edit to changed page | 1.4 ms | 3.4 ms | 68 ms | 65 ms |
| CSS edit to changed page | 1.6 ms | 2.3 ms | 67 ms | 67 ms |
| memory | 3.3 MiB | 39 MiB | 131 MiB | 205 MiB |

| 1,000 modules | AmyBuild | Bun | Vite | Rsbuild |
| --- | ---: | ---: | ---: | ---: |
| first page | 98 ms | 213 ms | 882 ms | 1,050 ms |
| JS edit to changed page | 1.6 ms | 5.4 ms | 67 ms | 95 ms |
| the same, slowest of 20 | 4.3 ms | 19 ms | 87 ms | 184 ms |
| CSS edit to changed page | 1.7 ms | 3.3 ms | 67 ms | 104 ms |
| memory | 9.4 MiB | 91 MiB | 250 MiB | 380 MiB |

| 10,000 modules | AmyBuild | Bun |
| --- | ---: | ---: |
| first page | 477 ms | 785 ms |
| JS edit to changed page | 1.6 ms | 3.6 ms |
| CSS edit to changed page | 1.5 ms | 2.5 ms |
| memory | 60 MiB | 553 MiB |

Of the first page with 10,000 modules, 0.15 s are the server, nearly all of it opening files.

The same with React components in TypeScript, where an edit goes through React Refresh. 2 rounds with 12 edits each, and one
with 6 edits for 10,000 modules:

| 1,000 components | AmyBuild | Bun | Vite | Rsbuild |
| --- | ---: | ---: | ---: | ---: |
| first page | 129 ms | 172 ms | 955 ms | 387 ms |
| edit of a component to changed page | 1.6 ms | 2.9 ms | 67 ms | 72 ms |
| CSS edit to changed page | 1.1 ms | 1.7 ms | 63 ms | 66 ms |
| memory | 19 MiB | 115 MiB | 334 MiB | 380 MiB |

| 10,000 components | AmyBuild | Bun |
| --- | ---: | ---: |
| first page | 749 ms | 1,044 ms |
| edit of a component to changed page | 2.6 ms | 3.6 ms |
| memory | 88 MiB | 633 MiB |

`node benchmarks/amybuild/compare.mjs ./amybuild` repeats it, with `--react` for the second part.
