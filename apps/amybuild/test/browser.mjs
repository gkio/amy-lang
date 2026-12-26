// Drives headless Chrome over its DevTools protocol against `amybuild dev` and what `amybuild build` makes, on a copy of
// test/app. No packages.
//
//   node browser.mjs <amybuild program> [--times]
import { execFileSync, spawn } from 'node:child_process'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'

const program = path.resolve(process.argv[2])
const chrome = process.env.CHROME ?? [
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/usr/bin/google-chrome', '/usr/bin/chromium',
].find((file) => fs.existsSync(file))
if (!chrome) { console.log('skipped: no Chrome'); process.exit(0) }

const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'amybuild-'))
const root = path.join(temporary, 'app')
fs.cpSync(new URL('app', import.meta.url).pathname, root, { recursive: true })
fs.writeFileSync(path.join(temporary, 'secret.txt'), 'secret')
fs.cpSync(new URL('packages', import.meta.url).pathname, path.join(root, 'node_modules'), { recursive: true })
fs.writeFileSync(path.join(root, '.env'), 'HIDDEN=secret\nVITE_OPEN="open" # for all\n')
fs.symlinkSync(path.join(temporary, 'secret.txt'), path.join(root, 'link.txt'))
const file = (name) => path.join(root, name)
fs.mkdirSync(file('public/data'), { recursive: true })
// So large that it is copied without being read before.
const plain = 'as it is\n'.repeat(10000)
fs.writeFileSync(file('public/data/plain.txt'), plain)
fs.writeFileSync(file('public/between.js'), `window.log.push('between')\n`)
const write = (name, text) => fs.writeFileSync(file(name), text)

const running = []
const stop = () => { for (const child of running) child.kill('SIGKILL') }
process.on('exit', stop)

/** Starts a program and waits for a line of its output that matches. */
function start(command, args, expected) {
  const child = spawn(command, args, { stdio: ['ignore', 'pipe', 'pipe'] })
  running.push(child)
  return new Promise((resolve, reject) => {
    let text = ''
    child.log = () => text
    const read = (data) => {
      text += data
      const found = text.match(expected)
      if (found) resolve({ child, found })
    }
    child.stdout.on('data', read)
    child.stderr.on('data', read)
    child.on('exit', (code) => reject(new Error(`${command} ended with ${code}: ${text}`)))
  })
}

// So that whoever stops the test also stops the browser and the server.
process.on('SIGTERM', () => process.exit(1))
process.on('uncaughtException', (error) => {
  console.error(error, `\nThe server said:\n${server?.child.log().slice(-1500)}`)
  process.exit(1)
})

// Before anything is edited.
const kinds = { html: 'text/html', js: 'text/javascript', css: 'text/css' }
const builds = [['--no-minify'], []].map((flags, i) => {
  const out = path.join(temporary, `dist${i}`)
  execFileSync(program, ['build', root, '--out', out, '--page', 'index.html', '--page', 'forms/index.html', '--page', 'typed/index.html', '--page', 'short/index.html', '--page', 'waits/index.html', '--page', 'mocks/index.html', ...flags])
  assert.equal(fs.readFileSync(path.join(out, 'mockServiceWorker.js'), 'utf8'), '// The worker.\n')
  const short = fs.readFileSync(path.join(out, 'short/index.html'), 'utf8').match(/src="\/?(.*?)"/)[1]
  const run = (from) => execFileSync(process.execPath, ['--input-type=module', '-'], { input: fs.readFileSync(from), encoding: 'utf8' })
  assert.equal(run(path.join(out, short)), run(file('short/main.js')))
  assert.equal(fs.readFileSync(path.join(out, 'data/plain.txt'), 'utf8'), plain)
  // Rules that nobody can use are not there.
  const styles = fs.readdirSync(path.join(out, 'assets')).filter((name) => name.endsWith('.css')).map((name) => fs.readFileSync(path.join(out, 'assets', name), 'utf8')).join('')
  assert.deepEqual([styles.includes('box'), styles.includes('lonely')], [true, false])
  return http.createServer((request, response) => {
    const name = path.join(out, request.url.endsWith('/') ? `${request.url}index.html` : request.url)
    if (!fs.existsSync(name)) return response.writeHead(404).end()
    response.writeHead(200, { 'content-type': kinds[name.split('.').pop()] ?? 'text/plain' }).end(fs.readFileSync(name))
  }).listen(0, 'localhost')
})

// A page that names a script which is not there cannot be built.
write('lost.html', '<script type="module" src="./nowhere.js"></script>')
assert.throws(() => execFileSync(program, ['build', root, '--out', path.join(temporary, 'none'), '--page', 'lost.html'], { stdio: 'pipe' }), /nowhere\.js/)
fs.rmSync(file('lost.html'))

const serve = (port) => start(program, ['dev', root, '--port', String(port)], /localhost:(\d+)/)
let server
server = await serve(0)
const port = Number(server.found[1])

const browser = await start(chrome, ['--headless=new', '--remote-debugging-port=0', '--no-first-run', '--no-sandbox',
  // Otherwise a page behind another gets hardly any time while the computer is busy.
  '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', '--disable-background-timer-throttling',
  `--user-data-dir=${path.join(temporary, 'profile')}`, 'about:blank'], /DevTools listening on (ws:\S+)/)
const debugPort = new URL(browser.found[1]).port

async function openPage(site = `http://localhost:${port}`) {
  const target = await (await fetch(`http://127.0.0.1:${debugPort}/json/new?${encodeURIComponent(site)}`, { method: 'PUT' })).json()
  const socket = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((resolve) => { socket.onopen = resolve })
  const waiting = new Map()
  let next = 0
  socket.onmessage = (event) => {
    const message = JSON.parse(event.data)
    waiting.get(message.id)?.(message)
    waiting.delete(message.id)
  }
  return async (expression) => {
    const id = ++next
    const answer = new Promise((resolve) => waiting.set(id, resolve))
    socket.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, returnByValue: true, awaitPromise: true } }))
    // A page that loads again while it still waits for something may never answer.
    const { result } = await Promise.race([answer, sleep(8000).then(() => ({}))])
    if (result?.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description)
    return result?.result.value
  }
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
async function until(page, expression, expected) {
  let actual
  // Long, since other work on the computer can slow everything down. Only what never comes takes that long.
  for (const end = Date.now() + 30000; Date.now() < end; await sleep(10)) {
    // A page that is just being loaded again has no answer.
    actual = await page(expression).catch(String)
    if (actual === expected) return
  }
  console.error(`The page: ${await page(`location.href + ' ' + document.readyState + ' ' + document.body?.innerHTML.slice(0, 600)`).catch(String)}`)
  assert.equal(actual, expected, expression)
}

const text = (id) => `document.querySelector('#${id}')?.textContent`
const color = `getComputedStyle(document.querySelector('#out')).color`
const overlay = `document.querySelector('amybuild-overlay')?.textContent ?? ''`
const state = `[document.querySelector('#name').value, window.marker ?? 0].join()`
const snapshot = `[${text('out')}, ${text('self')}, ${text('cycle')}, ${color}].join('|')`

const page = await openPage()
/** Types into the input and leaves a mark that only survives without a reload. */
const mark = async () => {
  await until(page, `document.readyState`, 'complete')
  await until(page, `performance.getEntriesByType('resource').some((r) => r.name.includes('/@amybuild/'))`, true)
  // A page that connects after an edit loads again. A connection of our own is answered behind that of the page.
  await page(`new Promise((done) => { const own = new WebSocket('ws://' + location.host + '/@amybuild/socket/none'); own.onmessage = () => { own.close(); done() } })`)
  await page(`document.querySelector('#name').value = 'typed'; window.marker = 1`)
}
const kept = async () => assert.equal(await page(state), 'typed,1')

await until(page, text('out'), 'hello world')
await until(page, text('cycle'), 'a1b1')
await mark()

// A style sheet that another one imports.
write('colors.css', '#out { color: rgb(255, 0, 0) }\n')
await until(page, color, 'rgb(255, 0, 0)')
await kept()

// A dependency that is accepted, and one below it.
write('greet.js', 'import { word } from "./words.js"\nexport const greet = () => word + " there"\n')
await until(page, text('out'), 'hello there')
await kept()
write('words.js', 'export const word = "hi"\n')
await until(page, text('out'), 'hi there')
await kept()

// A module that accepts itself.
write('self.js', 'document.querySelector("#self").textContent = "self 2"\nif (import.meta.hot) import.meta.hot.accept()\n')
await until(page, text('self'), 'self 2')
await kept()

// A syntax error is shown with its place, and goes away again.
write('words.js', 'export const word = "hi"\nexport const = 1\n')
await until(page, `(${overlay}).includes('/words.js:2:')`, true)
assert.equal(await page(text('out')), 'hi there')
write('words.js', 'export const word = "hey"\n')
await until(page, text('out'), 'hey there')
assert.equal(await page(overlay), '')
await kept()

// Many edits in a row end with the last one.
for (let i = 0; i <= 30; i++) { write('words.js', `export const word = "n${i}"\n`); await sleep(i % 3 * 4) }
await until(page, text('out'), 'n30 there')
await kept()

// A file that is deleted and comes back.
fs.renameSync(file('words.js'), file('away.js'))
await until(page, `(${overlay}).includes('/words.js was deleted')`, true)
fs.renameSync(file('away.js'), file('words.js'))
await until(page, overlay, '')
await kept()

// A file that is imported before it exists. Then the old name goes.
write('greet.js', 'import { word } from "./terms.js"\nexport const greet = () => word + " there"\n')
await until(page, `(${overlay}).includes('cannot resolve "./terms.js"')`, true)
write('terms.js', 'export const word = "new"\n')
await until(page, text('out'), 'new there')
await until(page, overlay, '')
await kept()
fs.rmSync(file('words.js'))
await sleep(100)
assert.equal(await page(overlay), '')
await kept()

// What no update can do loads the page again: a cycle, and a module that nobody accepts.
write('b.js', 'import { a } from "./a.js"\nexport const b = () => "b2"\nexport const back = () => a()\n')
await until(page, text('cycle'), 'a1b2')
await until(page, `window.marker ?? 0`, 0)
await mark()
write('main.js', fs.readFileSync(file('main.js'), 'utf8').replace('show(greet())', 'show(greet() + "!")'))
await until(page, text('out'), 'new there!')
await until(page, `window.marker ?? 0`, 0)

// After all of this, the page is what a fresh one is.
await mark()
write('greet.js', 'export const greet = () => "last"\n')
write('colors.css', '#out { color: rgb(0, 128, 0) }\n')
await until(page, text('out'), 'last')
await until(page, color, 'rgb(0, 128, 0)')
await kept()
const fresh = await openPage()
// The fresh page ran `main.js`, which adds the mark to the first greeting only.
await until(fresh, text('out'), 'last!')
assert.equal((await fresh(snapshot)).replace('last!', 'last'), await page(snapshot))

// An export that nobody wanted before, from a module that has a state and one that has none. Neither runs again.
await mark()
await until(page, `window.runs`, 1)
write('self.js', 'import { bump, runs } from "./state.js"\nimport { twice } from "./plain.js"\n'
  + 'document.querySelector("#self").textContent = "self " + twice(bump()) + runs\nif (import.meta.hot) import.meta.hot.accept()\n')
await until(page, text('self'), 'self 41')
assert.equal(await page(`window.runs`), 1)
await kept()

// A file in a folder that did not exist when it was imported, which only then comes.
write('greet.js', 'import { deep } from "./new/deep/file.js"\nexport const greet = () => deep\n')
await until(page, `(${overlay}).includes('cannot resolve "./new/deep/file.js"')`, true)
fs.mkdirSync(file('new/deep'), { recursive: true })
await sleep(20)
write('new/deep/file.js', 'export const deep = "deep"\n')
await until(page, text('out'), 'deep')
await until(page, overlay, '')
await kept()

// Every form of import and export does what it does in the browser itself, which reads the same files one by one.
const forms = await openPage(`http://localhost:${port}/forms/`)
await until(forms, `window.finished ?? 0`, 1)
const bundled = JSON.parse(await forms(`JSON.stringify(window.log)`))
assert.ok(bundled.length > 20)
await forms(`window.log = []; import('/forms/main.js').then(() => 0)`)
await until(forms, `window.finished`, 2)
const native = JSON.parse(await forms(`JSON.stringify(window.log)`))
assert.deepEqual(bundled, native)

// TypeScript, JSX, packages of npm and code for Node. The first six are what esbuild makes of `types.ts`.
const typed = await openPage(`http://localhost:${port}/typed/`)
await until(typed, `(${overlay}) + document.querySelector('#title')?.textContent`, 'typed typed')
const said = [
  15, 'square 4', true, 'square', ['extra', 'name', 'size', 'swapped', 'text'],
  ['field 3 undefined', 'method 3 object', 'parameter 3 number', 'class 1 undefined'],
  { 0: 'Small', 5: 'Large', 6: 'Huge', 7: 'Both', 9: 'More', Small: 0, Large: 5, Huge: 6, Name: 'name', Both: 7, More: 9 },
  'Huge', 2, ['one', 'two'], 'round', 3, { a: 1 }, 'function', 1,
  'default of old', '1,for browsers,undefined,common,8,true', 'MODULE_NOT_FOUND', ['code', 'default', 'early', 'said'], 'module inner', 'inner',
  'development', 'open', 'hidden', '{ "name": "typed" }\n', '/typed/shape.ts']
assert.deepEqual(JSON.parse(await typed(`JSON.stringify(window.log)`)), said)

// Names of a CSS module are only its own, and a glob finds what is there, also later.
const names = JSON.parse(await typed(`JSON.stringify(window.styles)`))
const own = (name) => names[name].split(' ')[0]
assert.deepEqual(Object.keys(names), ['box', 'in', 'out', 'late', 'turn'])
assert.match(names.box, /^box(_\w{5}) base_\w{5} wide$/)
assert.equal(await typed(`document.querySelector('style[data-amybuild="/typed/box.module.css"]').textContent`),
  `.${own('box')}:hover > .${own('in')}:not(.${own('out')}), .${own('box')} {   animation: 1s ${own('turn')} }\n`
  + `@media print { .${own('late')} { color: red } }\n@keyframes ${own('turn')} { 12.5% { left: 0.5em } }\n.wide .${own('in')} { content: ".text" }\n`)
// Scripts run in their places, the same one only once, and MSW gets the module that its plugin for Vite would make.
const mocks = await openPage(`http://localhost:${port}/mocks/`)
await until(mocks, `[document.title, ...window.log].join()`, 'open %VITE_NOBODY%,plain,inline,between,mocks at /mockServiceWorker.js,inline')
assert.equal(await (await fetch(`http://localhost:${port}/mockServiceWorker.js`)).text(), '// The worker.\n')
const pages = `window.pages().then((all) => JSON.stringify(all))`
assert.equal(await typed(pages), '[{"./pages/note.txt":"a note\\n"},["./pages/deep/two.js","two"],["./pages/one.ts","one"]]')
const drawn = '<h1 id="title">typed typed</h1><i id="a">a</i><i id="b">b</i><p id="text">two   words &amp; "more" in lines</p><b>many</b>'
assert.equal(await typed(`document.querySelector('main').innerHTML`), drawn)
assert.equal(await typed(`getComputedStyle(document.querySelector('#title')).color`), 'rgb(1, 2, 3)')

// What was built does the same, with all in few files that say in their names what is in them.
for (const built of builds) {
  const site = `http://localhost:${built.address().port}`
  const [plain, all, app, waits, mocked] = await Promise.all(['/', '/forms/', '/typed/', '/waits/', '/mocks/'].map((name) => openPage(site + name)))
  await until(waits, `window.finished ?? ''`, 'late ready,ready,2')
  await until(plain, `[${text('out')}, ${text('self')}, ${text('cycle')}].join('|')`, 'hello world|self 1|a1b1')
  assert.equal(await plain(color), 'rgb(0, 0, 255)')
  await until(all, `window.finished ?? 0`, 1)
  // As in other bundles, what has no name gets one, files are elsewhere, a path that only the browser knows leads nowhere, and
  // nothing goes on while one module waits.
  const same = (log) => log.filter((one) => !/^(names|url|computed|waits ends)/.test(one))
  assert.deepEqual(same(JSON.parse(await all(`JSON.stringify(window.log)`))), same(native))
  await until(app, `document.querySelector('main')?.innerHTML`, drawn)
  const log = JSON.parse(await app(`JSON.stringify(window.log)`))
  // A small file is in the script itself.
  assert.equal(log.pop(), `data:application/octet-stream;base64,${fs.readFileSync(file('typed/shape.ts')).toString('base64')}`)
  assert.deepEqual(log, said.slice(0, -1).map((one) => one === 'development' ? 'production' : one))
  assert.equal(await app(`getComputedStyle(document.querySelector('#title')).color`), 'rgb(1, 2, 3)')
  assert.equal(await app(`window.pages().then((all) => JSON.stringify(all))`), '[{"./pages/note.txt":"a note\\n"},["./pages/deep/two.js","two"],["./pages/one.ts","one"]]')
  assert.deepEqual(JSON.parse(await app(`JSON.stringify(Object.keys(window.styles))`)), ['box', 'in', 'out', 'late', 'turn'])
  await until(mocked, `[document.title, ...window.log.toSorted()].join()`, 'open %VITE_NOBODY%,between,inline,inline,mocks at /mockServiceWorker.js,plain')
  built.close()
}

// The finished app, as its server would hand it out: a page for each address that only its router knows, and nothing for a lost file.
const shown = await start(program, ['preview', root, '--out', path.join(temporary, 'dist1'), '--port', '0'], /localhost:(\d+)/)
const ask = (name, accept) => fetch(`http://localhost:${shown.found[1]}${name}`, { headers: { accept } })
const script = (await (await ask('/', 'text/html')).text()).match(/src="(.*?)"/)[1]
const answers = await Promise.all([ask(script, '*/*'), ask('/some/where', 'text/html'), ask('/assets/lost.js', '*/*')])
assert.deepEqual(answers.map((one) => [one.status, one.headers.get('cache-control')]), [[200, 'public, max-age=31536000, immutable'], [200, null], [404, null]])
shown.child.kill()

// Components, hooks and style sheets are replaced while the page goes on. Other hooks mean that the state cannot be kept.
await typed(`window.marker = 1`)
const change = (name, from, to) => write(name, fs.readFileSync(file(name), 'utf8').replace(from, to))
change('typed/item.tsx', '{label}</i>', '{label}!</i>')
await until(typed, `document.querySelector('#a').textContent`, 'a!')
change('typed/app.tsx', '<b>many', '<b>lots')
await until(typed, `document.querySelector('b').textContent`, 'lots')
change('typed/app.tsx', `{ label: 'b' }`, `{ label: 'c' }`)
await until(typed, `document.querySelector('#c')?.textContent`, 'c!')
// Of the file that the style sheet uses.
change('typed/_tone.scss', '3;', '4;')
await until(typed, `getComputedStyle(document.querySelector('#title')).color`, 'rgb(1, 2, 4)')
assert.deepEqual(JSON.parse(await typed(`JSON.stringify([window.refreshed, window.marker])`)), [['1,0', '1,0', '0,1'], 1])

// A mistake is shown in the line of the file, and a package that is missing until somebody installs it.
change('typed/item.tsx', 'label: string }', 'label: }')
await until(typed, `(${overlay}).includes('/typed/item.tsx:1:34')`, true)
change('typed/item.tsx', 'label: }', 'label: string }')
await until(typed, overlay, '')
change('typed/_tone.scss', '$blue)', '$green)')
await until(typed, `(${overlay}).includes('/typed/_tone.scss:2:33')`, true)
change('typed/_tone.scss', '$green)', '$blue)')
await until(typed, overlay, '')
change('typed/item.tsx', '\n', `\nimport { late } from 'late'\n`)
change('typed/item.tsx', '{label}!', '{late}')
await until(typed, `(${overlay}).includes('cannot resolve "late"')`, true)
fs.mkdirSync(file('node_modules/late'))
write('node_modules/late/index.js', 'export const late = "late"\n')
await until(typed, `document.querySelector('#a').textContent + (${overlay})`, 'late')

// A new file for a glob, and a new name in a CSS module, which whoever imports it has to hear of.
await typed(`window.marker = 1`)
write('typed/pages/three.ts', `export const page = 'three' as string\n`)
await until(typed, `window.marker ?? 0`, 0)
await until(typed, `${pages}.then((all) => all.includes('three'))`, true)
await mark()
change('typed/box.module.css', '.late', '.later')
await until(typed, `Object.keys(window.styles).join()`, 'box,in,out,later,turn')
// That loads all pages again, and one without its script could not wait for the next server.
await until(page, `window.marker ?? 0`, 0)
await mark()

// The server goes and comes back with other files.
server.child.kill()
await new Promise((resolve) => server.child.on('exit', resolve))
write('greet.js', 'export const greet = () => "again"\n')
server = await serve(port)
await until(page, text('out'), 'again!')

// Nothing outside, nothing hidden, and nobody else.
const status = (target, headers = {}) => new Promise((resolve, reject) =>
  http.get({ port, host: '127.0.0.1', path: target, headers }, (answer) => { answer.resume(); resolve(answer.statusCode) }).on('error', reject))
assert.equal(await status('/greet.js'), 200)
assert.equal(await status('/../secret.txt'), 404)
assert.equal(await status('/%2e%2e/secret.txt'), 404)
assert.equal(await status('/link.txt'), 404)
assert.equal(await status('/.env'), 404)
// Whoever wants a page gets the main one, whose router knows the address.
assert.equal(await status('/people/7', { accept: 'text/html,*/*' }), 200)
assert.equal(await status('/people/7'), 404)
assert.equal(await status('/%2eenv'), 404)
assert.equal(await status('/greet.js', { host: 'evil.example' }), 403)

if (process.argv.includes('--times')) {
  // The page in front, since one behind draws no frames.
  const times = { change: [], frame: [] }
  for (let i = 0; i < 200; i++) {
    const seen = fresh(`new Promise((done) => new MutationObserver((_, observer) => { observer.disconnect(); done(1) })
      .observe(document.querySelector('#out'), { childList: true }))`)
    const framed = fresh(`new Promise((done) => new MutationObserver((_, observer) => { observer.disconnect(); requestAnimationFrame(() => done(1)) })
      .observe(document.querySelector('#out'), { childList: true }))`)
    await sleep(20 + Math.random() * 10)
    const from = performance.now()
    write('greet.js', `export const greet = () => "t${i}"\n`)
    await seen
    times.change.push(performance.now() - from)
    await framed
    times.frame.push(performance.now() - from)
  }
  for (const [name, all] of Object.entries(times)) {
    all.sort((a, b) => a - b)
    const at = (p) => all[Math.floor(p * (all.length - 1))].toFixed(1)
    console.log(`write to ${name}, ${all.length} edits: p50 ${at(0.5)} ms, p95 ${at(0.95)} ms, p99 ${at(0.99)} ms`)
  }
}

console.log('ok')
stop()
// The other processes of Chrome write on for a moment.
for (let i = 0; i < 20 && fs.existsSync(temporary); i++) {
  await sleep(100)
  try { fs.rmSync(temporary, { recursive: true, force: true }) } catch {}
}
process.exit(0)
