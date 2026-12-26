<p align="center">
  <img alt="Amy, a Jack Russell with a pink bandana and a blue helmet, holds a thumb up" src="../../assets/mascot/build.webp" height="220">
</p>

<h1 align="center">AmyBuild</h1>

<p align="center">
  Serves a web app while you write it, and builds it when it is done.<br>
  JavaScript, TypeScript, JSX, CSS, Sass and packages of npm. One program, nothing to configure, and your <code>vite.config.ts</code> works too.
</p>

<p align="center">
  <a href="#install">Install</a> &nbsp;·&nbsp;
  <a href="#use">Use</a> &nbsp;·&nbsp;
  <a href="#compared-with-the-others">Compared with the others</a> &nbsp;·&nbsp;
  <a href="#what-it-understands">What it understands</a> &nbsp;·&nbsp;
  <a href="#what-is-missing">What is missing</a> &nbsp;·&nbsp;
  <a href="#how-it-works">How it works</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/dev-dark.svg">
    <img alt="Bar charts. First page: AmyBuild 105 ms, Bun 166 ms, Rsbuild 395 ms, Vite 1,013 ms. From an edit to the changed page: AmyBuild 1.4 ms, Bun 2.7 ms, Rsbuild 74 ms, Vite 65 ms. Memory of the server: AmyBuild 26 MiB, Bun 115 MiB, Rsbuild 392 MiB, Vite 345 MiB." src="images/dev-light.svg">
  </picture>
</p>

<p align="center">
  <i>A React app with 1,000 components in TypeScript, in the same Chrome.</i>
</p>

## Install

There is no download yet. You build [Amy](../../README.md#try-it) with Rust, and with it one file that needs nothing else:

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo build --release
target/release/amy build apps/amybuild/amybuild.amy -o ~/.local/bin/amybuild
```

> [!NOTE]
> **This is an early version**, tested with generated apps, 66 packages of npm and three React apps of one company with 4,200 to 4,800 modules
> each. It runs on macOS and Linux.

## Use

A project is a folder with an `index.html`, as for Vite:

```html
<div id="root"></div>
<script type="module" src="./src/main.tsx"></script>
```

```sh
amybuild dev                       # http://localhost:5173, or --port 3000
amybuild build                     # into dist
amybuild build my-app --out site   # another folder, another place
amybuild preview                   # shows what is in dist, as a server would
```

| `amybuild build` | |
| --- | --- |
| `--out dist` | where the result goes, below the project or anywhere with a `/` in front. Files of the last build that are none any more go, all others stay; without `node_modules`, or after they were deleted, nobody knows them: empty the folder yourself |
| `--base /shop/` | where it will stand on its server |
| `--page index.html` | once for each page, if there is more than one |
| `--sourcemap` | a map beside each script, so that errors show your own lines and names |
| `--mode staging` | reads `.env.staging` too, also for `dev` |
| `--env-dir ../..` | where the `.env` files are, if not beside the page, also for `dev` |
| `--env-prefix APP_` | which names the page may see instead of `VITE_…`; can be there many times, also for `dev` |
| `--no-minify` | to read what was made |
| `--lib src/index.ts` | a [library](#libraries-and-servers) instead of pages, with `--format es` (or `cjs`, `iife`, `umd`) and `--name Global` |
| `--ssr src/entry-server.tsx` | code [for Node](#libraries-and-servers) |
| `--manifest`, `--server-list` | lists for a server that writes the pages, in the form of Vite's `manifest.json` and `ssr-manifest.json` |
| `--license` | the licenses of all packages in the result |
| `--watch` | builds again after each change |
| `--config vite.config.ts`, `--no-config` | another [config](#a-config-of-vite), or none, also for `dev` |
| `--target safari14,chrome87` | the oldest browsers it is for, or a year such as `es2019`; see [older browsers](#older-browsers) |

`preview` takes `--out`, `--base`, `--port` and `--host`.

The files can go to any server. All but the pages have a hash of their content in the name, so browsers may keep them for ever.

### What an edit does

| Changed | The page |
| --- | --- |
| a React component or a hook | draws it again and keeps its state, unless its hooks are others now |
| a style sheet, also one that another `@import`s | gets the new rules |
| a module that accepts itself, or that whoever imports it accepts | runs the new module, and keeps its state |
| any other module, a page, any other file, or an import cycle on the way | loads again |
| something broken: a syntax error, a missing import, a deleted file | stays, and shows where the problem is until it is gone |

React needs no plugin for this. Everything else can say what to do, as in Vite:

```js
if (import.meta.hot) {
  // Or accept() for the module itself.
  import.meta.hot.accept('./greet.js', (greet) => show(greet.greet()))
  // Before the new one runs.
  import.meta.hot.dispose(() => clearInterval(timer))
}
```

## Compared with the others

**While you write.** The same app for all, with React components in TypeScript. An edit is the time until the page has changed.

| Components | | AmyBuild | Bun | Vite | Rsbuild |
| ---: | --- | ---: | ---: | ---: | ---: |
| **10** | first page | **45 ms** | 79 ms | 309 ms | 239 ms |
| | edit of a component | **1.5 ms** | 2.7 ms | 63 ms | 65 ms |
| | memory | **11 MiB** | 57 MiB | 196 MiB | 206 MiB |
| **1,000** | first page | **105 ms** | 166 ms | 1,013 ms | 395 ms |
| | edit of a component | **1.4 ms** | 2.7 ms | 65 ms | 74 ms |
| | edit of a style sheet | **1.1 ms** | 1.7 ms | 63 ms | 68 ms |
| | memory | **26 MiB** | 115 MiB | 345 MiB | 392 MiB |
| **10,000** | first page | **678 ms** | 983 ms | 7,480 ms | 2,059 ms |
| | edit of a component | **2.7 ms** | 3.9 ms | 71 ms | 235 ms |
| | memory | **120 MiB** | 633 MiB | 1,087 MiB | 1,079 MiB |

**When it is done.** The same apps, minified:

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/build-dark.svg">
    <img alt="Bar charts. Time of a build: AmyBuild 38 ms, Bun 42 ms, esbuild 62 ms, Rsbuild 273 ms, Vite 211 ms. Memory of a build: AmyBuild 27 MiB, Bun 73 MiB, esbuild 131 MiB, Rsbuild 244 MiB, Vite 195 MiB. Size of the result: AmyBuild 413 kB, Bun 405 kB, esbuild 482 kB, Rsbuild 498 kB, Vite 423 kB." src="images/build-light.svg">
  </picture>
</p>

| Components | | AmyBuild | Bun | esbuild | Vite | Rsbuild |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| **1,000** | time | **38 ms** | 42 ms | 62 ms | 211 ms | 273 ms |
| | memory | **27 MiB** | 73 MiB | 131 MiB | 195 MiB | 244 MiB |
| | size | 413 kB | **405 kB** | 482 kB | 423 kB | 498 kB |
| | size with gzip | 88.3 kB | 86.0 kB | 104.1 kB | **82.6 kB** | 87.0 kB |
| **10,000** | time | **285 ms** | 298 ms | 551 ms | 761 ms | 2,613 ms |
| | memory | **179 MiB** | 466 MiB | 973 MiB | 616 MiB | 913 MiB |
| | size | 2,203 kB | **2,196 kB** | 2,867 kB | 2,305 kB | 3,046 kB |
| | size with gzip | 268.5 kB | 267.0 kB | 417.2 kB | **214.3 kB** | 247.4 kB |

**Three real apps** of a private project with React, MobX, Sass and 4,200 to 4,800 modules each, which are built with Vite 8 otherwise, with their own
`vite.config.ts` and its plugins. Of 37 addresses in Chrome, all have the same elements, computed styles and requests as with Vite. Some pages of app 1 are painted
a little differently each time, also twice with the same build of Vite.

| | AmyBuild | Vite | Rsbuild |
| --- | ---: | ---: | ---: |
| build without anything from the last one | **537 to 584 ms** | 1,307 to 1,356 ms | 1,665 to 1,702 ms |
| the first one after it | **147 to 176 ms** | the same | 431 ms (app 1) |
| all later ones of app 1 | **94 ms** | the same | |
| memory of a build, first and again | **281 to 303, 118 to 150 MiB** | 900 to 955 MiB | 711 to 745 MiB |
| JavaScript and CSS with gzip, app 1 | **990.3 kB** | 1,005.0 kB | 1,052.8 kB |
| app 2 | **863.0 kB** | 880.5 kB | 946.1 kB |
| app 3 | **1,041.2 kB** | 1,118.2 kB | 1,092.9 kB |
| from the start of `dev` until app 1 is drawn, the first time | **995 ms** | 3,555 ms | |
| the same, again | **799 ms** | 3,166 ms | |
| memory of the server, again | **262 MiB** | 586 MiB | |

Medians of 3 to 5 runs in turns, load 7 to 9. The first build starts Node for the plugins. Bun has no Sass. With a plugin for that it builds app 1 in 554 ms, and
without any styles in 217 ms.

The time of a build is close to that of Bun. In the real apps the result is the smallest. In the first table it is **not**: that of Bun is up to
2 % smaller, and with gzip that of Vite is 6 to 20 % smaller. Each component there has functions that are called once with a number, and Vite
puts in what they return.

All tools took turns on an Apple M1 Max with macOS 27, with some other work going on. Medians: 1 to 3 rounds with 6 to 12 edits while
writing, and 7 or 4 builds. Bun 1.5.0, Vite 8.4.6, Rsbuild 2.3.10. `node benchmarks/amybuild/compare.mjs amybuild --react` repeats the first table.

## What it understands

| | `dev` | `build` |
| --- | :---: | :---: |
| TypeScript and JSX: `.ts`, `.mts`, `.cts`, `.tsx`, `.jsx`, with enums, namespaces, `import a = require()` and `export =` | ✓ | ✓ |
| Decorators and `accessor`: those of the language, or the old ones with `experimentalDecorators`, also with `emitDecoratorMetadata` | ✓ | ✓ |
| `paths`, `baseUrl`, `target`, `useDefineForClassFields`, `verbatimModuleSyntax`, `jsx` with all its settings and comments, `extends`, `references`, `include` and `files` of the closest `tsconfig.json` | ✓ | ✓ |
| Packages: `exports`, `imports`, `browser`, `module`, `main`, links of a workspace, and `require` | ✓ | ✓ |
| `import "./a.css"`, `@import`, and `url()` in style sheets | ✓ | ✓ |
| Sass, `a.scss`, `a.sass` and `a.module.scss`, with [nearly all](../sass#what-it-knows) of it | ✓ | ✓ |
| CSS modules, `a.module.css`, with `composes`, `:global`, `:local`, `@value`, also from another file, and names of containers | ✓ | ✓ |
| `@custom-media`, also from a file that is imported | ✓ | ✓ |
| [New CSS for older browsers](#style-sheets), with prefixes | as you wrote it | ✓ |
| `import logo from "./logo.svg"`, `import data from "./a.json"`, `?url`, `?raw` | ✓ | ✓, below 4 KiB in the script itself |
| `%VITE_NAME%` in the HTML | ✓ | ✓ |
| `virtual:msw` of [MSW](https://mswjs.io), and its worker | ✓ | ✓ |
| `import.meta.glob("./pages/**/*.{ts,tsx}", { eager, import, query })` | ✓ | ✓ |
| `import.meta.env` with `VITE_…` from the `.env` files and the environment, with `${NAME:-other}`, and `process.env.NODE_ENV` | ✓ | ✓ |
| Files in `public/` | ✓ | ✓ |
| Workers: `new Worker(new URL("./w.ts", import.meta.url))`, `?worker`, `?worker&inline`, `?sharedworker` | ✓ | ✓, each built by itself |
| `new URL("./a.png", import.meta.url)`, also with `${name}` in it, and `import(`./pages/${name}.js`)` | ✓ | ✓ |
| WebAssembly: `import { add } from "./a.wasm"`, and `?init` | ✓ | ✓ |
| `?inline` and `?no-inline` for style sheets and pictures | ✓ | ✓ |
| Less, Stylus, PostCSS and Tailwind, with the packages of your project | ✓, in Node | ✓, in Node |
| React Refresh and `import.meta.hot` | ✓ | gone |
| `import("./page")` | when the page asks for it, or at once with `--eager` | a file of its own |
| Only what is used: functions, single variables, members of `import * as`, also when another module sends it on, and CSS modules | all | ✓ |
| Several pages | ✓ | ✓, and what they share once |
| Code that nobody uses | stays | gone, statement by statement |
| Source maps | lines | lines, columns and names |

Types are only removed, never checked: that is what `tsc --noEmit` is for. What only Node has, such as `fs`, is an empty object, and AmyBuild says so.

A name that a file does not export is an error, with the line and what you may have meant: ``/src/a.js has no export `nope`. Did you mean `node`?``

### A config of Vite

If there is a `vite.config.ts` (or `.js`, `.mjs`, `.cjs`, …), AmyBuild follows it: the settings, `.env` files, aliases, the proxy, and **plugins**. That runs in
Node, beside AmyBuild, and only for what Amy cannot do itself:

| | |
| --- | --- |
| Without a config | Node is never started |
| Plugins that Amy replaces, such as `@vitejs/plugin-react`, `vite-tsconfig-paths`, `vite-plugin-svgr` | their own work is done in Amy or remembered |
| Vue, Svelte, Solid, Preact, MDX, Tailwind, PWA and others | their hooks run in Node: `resolveId`, `load`, `transform`, `transformIndexHtml`, `renderChunk`, `generateBundle`, `configureServer`, `hotUpdate`, `emitFile`, virtual modules and more |

What Node has answered is kept in `node_modules/.amybuild`, with the files that it depends on. If none of them has changed, the next build does not start Node at all.

A setting that AmyBuild does not know or follow is named when it starts, never passed over in silence.

### Libraries and servers

```sh
amybuild build --lib src/index.ts                                   # dist/index.js
amybuild build --lib src/index.ts --format cjs --format umd --name Shop
amybuild build --ssr src/entry-server.tsx --out dist/server         # for Node
amybuild build --server-list                                        # for the browser: which files each module needs
```

`build.lib` and `build.ssr` of a config do the same. For Node, packages stay `import`s that Node finds itself, but for linked ones and those in `ssr.noExternal`.
Packages are asked for `node` instead of `browser`, `import.meta.env.SSR` is `true`, and `process.env.NODE_ENV` stays.

### Older browsers

`build --target es2019` or `--target safari14,chrome87,firefox78` writes new syntax in the way these know, also in packages of npm. Without it, a
build is for Chrome and Edge 111, Firefox 114 and Safari 16.4, as with Vite.

- **Rewritten**, each only if one of the browsers lacks it: `?.`, `??`, `||=`, `**`, `...` in objects, `catch {}`, `async`, `for await`, fields, private names,
  `static {}`, `#a in b`, `using`, decorators, `1_000`, and the flags `s` and `v` of regular expressions. The oldest target is `es2015`.
- **A warning**, since it is read there but fails when it runs: `1n`, `\p{…}` and groups with a name.
- **An error** with the line and the browser: `await` outside of functions, `(?<=a)`, and what else has no other way.
- **Only syntax.** `fetch`, `Promise.any` or `[].at()` stay as they are, and so do `import()` and `import.meta`. For old browsers, load a polyfill.
- A function in a field can lose its `name`, and code in `eval` does not see private names. Both only where fields are rewritten.

### Style sheets

A build makes style sheets small and rewrites what is too new for the browsers of the project: nested rules, `@media (width >= 40rem)`, new colors,
`light-dark()`, logical properties, `:dir()`, `-webkit-` where it is needed, and none where it is not.

```sh
amybuild build                                            # what all browsers have known for 30 months, as in Vite
amybuild build --target safari15,chrome100,firefox100     # these and newer ones
amybuild build --target es2022 --css-target safari16.4    # others for style sheets than for scripts
amybuild build --css-names camelCase                      # styles.myButton for .my-button, also in dev
```

Names are `chrome`, `edge`, `firefox`, `safari`, `ios`, `opera`, `samsung`, `android` and `ie`, a year such as `es2022`, `baseline-widely-available`,
and `esnext` for no help at all. If you name some, a build warns of what they lack and what nothing can replace, such as `@container`. `--css-names` takes what
[`localsConvention`](https://vite.dev/config/shared-options.html#css-modules) of Vite takes. `--no-minify` only does what these browsers need.

**A page looks the same as before.** Computed styles stay the same to the letter, apart from how a color or a value in `@keyframes` is written (`#12345680` for
`color(srgb …)`), and a mix of known colors becomes one color for browsers that cannot mix. So a rule never moves over another one, a custom property keeps its spaces, since scripts can read it, and what is not understood stays where it is, with nothing merged over it.
In Chromium, all styles of all elements were the same before and after, for elements made from every selector of the first three files, in four windows
(wide, narrow and dark, right to left, print):

| Plain / gzip | as it comes | AmyBuild | Lightning CSS 1.33 | esbuild 0.28 |
| --- | ---: | ---: | ---: | ---: |
| Bootstrap 5.3.9 | 280.6 / 33.4 kB | **223.8 / 30.4 kB**, 4.3 ms | 230.6 / 30.6 kB, 5.1 ms | 232.6 / 30.8 kB, 11 ms |
| Bulma 1.0.4 | 763.9 / 69.0 kB | **681.0 / 66.1 kB**, 8.2 ms | 684.7 / 66.1 kB, 12.9 ms | 689.9 / 66.5 kB, 22 ms |
| 1,500 classes of Tailwind 4.3 | 246.3 / 21.1 kB | **212.8** / 20.8 kB, 3.3 ms | 218.5 / 20.8 kB, 4.8 ms | 214.1 / **20.6 kB**, 11 ms |
| the three apps above, CSS of all | | **583.5 / 104.2 kB** | 610.2 / 114.6 kB, in Vite | |

All are for the browsers that Vite 8 builds for. Times are the least of several times 25 rounds on a busy M1 Max. With gzip, Tailwind is
0.03 kB larger than with Lightning CSS and 0.25 kB larger than with esbuild. The spaces in custom properties are 0.09 kB of that.

For browsers without `:dir()`, the language of the page stands in for it, as in Lightning CSS: `dir="rtl"` alone does not count there. For those without `light-dark()`,
`color-scheme` has to stand in a style sheet, not only be set by a script.

**The tests of Lightning CSS** are the measure of what is still possible. `node apps/amybuild/csspairs.mjs` takes them from its source and builds each:

| Of 2,591 pairs | the same | as short | longer | different |
| --- | ---: | ---: | ---: | ---: |
| smaller (`minify_test`, `test`) | 893 | 188 | 837 | 69 |
| older browsers (`prefix_test`) | 133 | 27 | 137 | 184 |
| nested rules, `@custom-media` | 59 | 4 | 3 | 23 |
| CSS modules | 27 | 1 | 2 | 4 |

*Longer* is mostly what would change a computed style, or a number by its last digit: relative colors and `color-mix()` as a fixed color (300), `calc()`, `sin()` and
`round()` with several units, `translate3d()` as `translateX()`, `grid` and `border` made of parts that do not set all the same, and texts in custom
properties. *Different* is

- something else that works as well: `min-width: 40.001rem` for `width > 40rem`, since browsers without ranges know no `not` inside of a condition; `oklch()` behind
  a color of 1996 instead of `lab()`; `:dir()` stays for those who know it, with `:lang()` for the others; one prefix less or more, from newer tables;
- help for browsers from before 2013 (about 50), which is not there;
- `@nest` (11), which never came to any browser.

## What is missing

- **Style sheets:** source maps.
- **For servers:** running such code while you write (`ssrLoadModule` only gives a file to Node as it is), and `ssr.target: "webworker"`.
- **Vite as a library:** `createServer()`, `middlewareMode` and `environments`. So what is built on them needs Vite itself: Vitest, Storybook, and frameworks such as Nuxt,
  SvelteKit and Astro.
- **Older browsers:** `browserslist` is not read, only `--target`, `--css-target` and the same settings of a config. In CSS, nobody helps browsers from
  before 2013 (`-webkit-gradient`, `-ms-flexbox`), and `mask-border`, `@font-palette-values` and what `@layer`, `@container`, `@scope` and `:has()`
  do stay as you wrote them. There is no `@vitejs/plugin-legacy`.
- **Plugins:** those that want to change a style sheet after all others, such as UnoCSS in its usual mode, and `experimental.renderBuiltUrl`.
- **Commands:** `analyze`, and a file from the page with a mistake does not open in the editor.

What comes next: `analyze` ([#153](https://github.com/gkio/amy-lang/issues/153)), the other features ([#154](https://github.com/gkio/amy-lang/issues/154)), and faster, smaller builds ([#155](https://github.com/gkio/amy-lang/issues/155)).

**Addresses of a router.** Whoever opens `/people/7` while developing gets `index.html`, if there is no such file. On your own server, set up the same for what was built.

**A server behind it.** `dev` can send some paths on to another program on this computer. Settings from the `.env` files can stand in both, and what
is added there never reaches the page. If the address is an empty setting, nothing is sent on:

```sh
amybuild dev --proxy '/api/=$API_TARGET/v1/' --proxy-header '/api/=Authorization: Bearer $API_KEY'
```

These flags only know `http://` to `localhost` or an address such as `127.0.0.1:4300`. `server.proxy` of a config also does `https://`, WebSockets, `rewrite`
and `configure`. In a container, add `--host 0.0.0.0`.

The server answers only requests for `localhost` or `127.0.0.1`, with files below the folder: none that start with a dot, and none through a
link that leads outside. A file elsewhere, as in a workspace, is served only if a script imports it.

## How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/steps-dark.svg">
    <img alt="Two rows of four steps. From saving a file to the page: the system tells which file has changed; only that file is read again; one message takes the module to the page over a WebSocket; React draws it again and the state of the component stays. From a folder to files for a server: many files are read at once; only what is used stays; short names; few files with a hash in the name." src="images/steps-light.svg">
  </picture>
</p>

**One request instead of 1,000.** A browser that has to ask for each module takes half a second for that alone. So a page gets one script, in
which each module is a function, and after an edit only the modules that changed.

**Nobody waits for the slowest file.** The first version read files in generations: all that the page imports, then all that those import. Each
generation waited for its largest file, while nine processors had nothing to do. Now each file goes on as soon as it is here. That took the
build of 1,000 components from 44 to 33 ms.

**A file is opened only if it changed.** macOS needs ten times as long to open a file as to say when it was changed, and threads wait for
each other while they do it: 6,300 files take 55 ms, with any number of threads and in any language. So a build leaves the texts of all files
in one, `node_modules/.amybuild`, and the next one only asks for the dates. Size and date are not enough for that, since npm gives all files the
same date, so it also compares the change time, which no program can set. You can delete the folder at any time.

**Nobody asks twice what an import means.** Listing 1,400 folders and following links was most of the time of the only thread that knows the
project. All of that follows from what is in these folders. So the next run asks each of them, on all threads, whether it has changed, and if
none has, all answers of the last run still hold.

**Types turn into spaces.** So every line stays where you wrote it, and nothing after that has to know what a type is.

**A build sees one file.** All modules of a chunk share one scope, as if somebody had written them into one file. Only then is it known
which statements nobody needs, and the most used names get the shortest letters.

| File | |
| --- | --- |
| `types.amy` | makes JavaScript of TypeScript and JSX, and finds the components |
| `script.amy`, `scan.amy` | what a script, a style sheet or a page needs and offers, with [jsparse](../jsparse) for scripts |
| `style.amy`, `css.amy` | style sheets, and the names in CSS modules |
| `csstree.amy`, `cssvalues.amy`, `cssselect.amy`, `csscolors.amy` | a style sheet as rules, and its values, selectors and colors, each as short as it can be |
| `pack.amy` | the texts of the last run in one file |
| `resolve.amy`, `real.amy`, `glob.amy` | which file an import means, and which files a pattern |
| `memory.amy` | which files the imports of the last run meant, as long as that holds |
| `data.amy` | what type a file has, and small files as addresses |
| `env.amy` | the settings for `import.meta.env`: which files, which one wins, and what a page may see |
| [`apps/sass`](../sass) | Sass. What `@use` names is a module like any other: read once, watched, and all sheets are compiled at the same time |
| `project.amy`, `read.amy` | the files: reads them all at once, and knows what has changed |
| **`dev`** | |
| `page.amy`, `link.amy`, `scope.amy` | the one script of a page: makes a function of each module, and finds circles |
| `graph.amy` | who imports whom, and what a change means |
| `server.amy`, `websocket.amy`, `proxy.amy` | HTTP, WebSocket, and requests for other servers |
| `client.amy` | runs in the page, and puts new modules in the place of old ones |
| **`build`** | |
| `source.amy`, `names.amy` | what each statement of a module does, and which variable each name means |
| `bundle.amy` | what is needed, in which chunk, and under which name |
<<<<<<< ours
| `shrink.amy`, `print.amy` | shorter ways to write the same |
| `lower.amy`, `regex.amy`, `helpers.amy` | new syntax for browsers that lack it, and the functions that this needs |
| `cssmin.amy` | the same for style sheets: which rules and declarations can be one, and which are hidden by others |
| `csstargets.amy`, `browsers.amy` | what a browser lacks and how to say it in older CSS. `node browsers.mjs` makes the tables from [MDN](https://github.com/mdn/browser-compat-data) |
=======
| `print.amy` | one module of a chunk as text, with numbers for the names that others see |
| `minify.amy`, `ast.amy` | makes a tree of that text which can change, and text of the tree |
| `shrink.amy`, `fold.amy` | shorter ways to write statements and expressions |
| `write.amy` | the tree without spaces, and which names inside of functions can be the same |
| `keep.amy` | the small modules of the last build, for the next one |
>>>>>>> theirs
| `maps.amy`, `stamp.amy` | source maps, and the hashes in the names of files |
| `build.amy` | puts all of it together, and writes the files |
| `preview.amy` | shows them |

### What the minifier takes for granted

A program does the same as before, in the same order, unless it does one of these:

- It asks a function for its own text or name (`toString()`, `name`).
- It uses a `let`, `const` or `class` of the same module before its declaration and relies on the error. Between modules that need each other in a
  circle, that error stays, except for a constant such as `const a = 1`.
- It mixes big whole numbers with others (`1n + 1`) and relies on the error.
- It relies on what happens while a value turns into a text or a number, such as a `valueOf` that prints something, although nobody uses the result.
- It changes what the language itself offers, such as `Math.max` or `Array.prototype`, or uses `document.all`.
- It extends something that is no class and relies on the error.
- It has names with the letter `ꙮ` and a number behind it.

Browsers have to know `??=` and `?.`, as those of a build do anyway: Chrome 111 and Safari 16.4.

Most of these files are pure: text in, text out, no files. So many threads can work at once, and tests need no folders.

### How it is tested

- `csspairs.mjs` builds the style sheets in the tests of Lightning CSS, see [above](#style-sheets).
- 66 packages of npm, such as React, MUI, D3, Three, lodash and Apollo, are built with AmyBuild and with esbuild. Both results
  offer the same in Chrome, minified and not.
- `test/random.mjs` writes thousands of random programs, makes them small and runs both in Node. They must say the same in the same order. If
  one does not, it looks for the smallest program that shows it.
- An app with unusual imports runs as AmyBuild makes it and as the browser loads the same files by itself. Both do the same in the same
  order.
- 316 programs of esbuild's own tests are built for `es2015` to `es2021` and run in Node. All but 3 do the same as without a target. Of 14,470 programs of
  Test262, 8,171 need rewriting for `es2015`, and 97.9 % of these do the same afterwards. The others mostly count the steps of `yield*`, use `eval`, or ask
  for the names of functions.
- All of esbuild's `decorator-tests.ts` pass. 18 programs with old decorators, metadata, namespaces, enums and JSX do the same as after `tsc`, but for the order
  of some keys and types that only another file shows.
- The types in the source of VS Code, 11,324 files, are taken out in 1.2 s of one processor. Of the 6,659 files without enums, decorators
  or fields in constructors, all but 8 are the same program as from esbuild, and those keep an import too many or write fields another way. With
  old decorators and metadata, 15,013 of 15,014 files of a newer version become `es2022`. The other one uses the flag `v`, which that lacks.

```sh
amy test apps/amybuild
node apps/amybuild/test/browser.mjs ~/.local/bin/amybuild     # in a Chrome without a window
amy build apps/amybuild/test/minify.amy -o /tmp/minify && node apps/amybuild/test/random.mjs /tmp/minify 3000 1
```

`draw.py` draws the pictures above.
