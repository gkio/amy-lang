// Development servers on the same app in the same headless Chrome, taking turns: how long until the server answers and the
// page shows, how long an edit takes to arrive, and what it costs in memory and processor time.
//
//   node compare.mjs <amybuild program> [--rounds 3] [--edits 100] [--modules 10,1000,10000] [--react]
//
// With --react, the modules are React components in TypeScript, and an edit goes through React Refresh. Vite, Rsbuild and React
// come from ~/.cache/amybuild-bench (`npm i vite@8.4.6 @rsbuild/core@2.3.10 react react-dom @vitejs/plugin-react
// @rsbuild/plugin-react` there), Bun from the PATH.
import { spawn, execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import net from 'node:net'
import path from 'node:path'

const argument = (name, usual) => process.argv.includes(name) ? process.argv[process.argv.indexOf(name) + 1] : usual
const amybuild = path.resolve(process.argv[2])
const rounds = Number(argument('--rounds', 3))
const edits = Number(argument('--edits', 100))
const sizes = argument('--modules', '10,1000,10000').split(',').map(Number)
const packages = path.join(os.homedir(), '.cache/amybuild-bench/node_modules')
const chrome = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
const temporary = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'devservers-')))
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

/** A tree of modules of about 1 KB below main.js, a module that main.js accepts, and a style sheet. */
function makeApp(folder, size, tool) {
  fs.mkdirSync(folder, { recursive: true })
  const write = (name, text) => fs.writeFileSync(path.join(folder, name), text)
  for (let i = 0; i < size; i++) {
    const children = [2 * i + 1, 2 * i + 2].filter((child) => child < size)
    const body = Array.from({ length: 12 }, (_, k) => `export function f${i}_${k}(a, b) { return a + b * ${k} }`).join('\n')
    write(`m${i}.js`, children.map((child) => `import { v${child} } from './m${child}.js'\n`).join('')
      + `export const v${i} = ${[`${1}`, ...children.map((child) => `v${child}`)].join(' + ')}\n${body}\n`)
  }
  write('greet.js', greeting(false, 'start'))
  write('style.css', '#out { color: rgb(0, 0, 0) }\n')
  const accept = tool === 'rsbuild'
    ? `if (import.meta.webpackHot) import.meta.webpackHot.accept('./greet.js', () => show(greet()))`
    : `if (import.meta.hot) import.meta.hot.accept('./greet.js', (module) => show(module.greet()))`
  write('main.js', `import { greet } from './greet.js'\nimport { v0 } from './m0.js'\n`
    // Rsbuild only watches a style sheet that a script imports.
    + (tool === 'rsbuild' ? `import './style.css'\n` : '')
    + `const show = (text) => { document.querySelector('#out').textContent = text + ' ' + v0 }\nshow(greet())\n${accept}\n`)
  // Rsbuild adds its script to the page itself.
  const script = tool === 'rsbuild' ? '' : '<script type="module" src="./main.js"></script>'
  const link = tool === 'rsbuild' ? '' : '<link rel="stylesheet" href="./style.css">'
  write('index.html', `<!doctype html>\n<html><head>${link}</head>\n<body><p id="out"></p>${script}</body></html>\n`)
  if (tool === 'vite') write('vite.config.mjs', 'export default {}\n')
  if (tool === 'rsbuild') {
    write('rsbuild.config.mjs', `export default { source: { entry: { index: './main.js' } }, html: { template: './index.html' }, dev: { lazyCompilation: false } }\n`)
  }
}

/** The same with components: each module has one with types, state and children. */
function makeReact(folder, size, tool) {
  fs.mkdirSync(folder, { recursive: true })
  fs.symlinkSync(packages, path.join(folder, 'node_modules'))
  const write = (name, text) => fs.writeFileSync(path.join(folder, name), text)
  write('package.json', '{ "private": true, "type": "module" }\n')
  write('tsconfig.json', '{ "compilerOptions": { "target": "ES2022", "jsx": "react-jsx", "module": "ESNext", "moduleResolution": "bundler" } }\n')
  for (let i = 0; i < size; i++) {
    const children = [2 * i + 1, 2 * i + 2].filter((child) => child < size)
    const body = Array.from({ length: 8 }, (_, k) => `function f${i}_${k}<T extends number>(a: T, b: number = ${k}): number { return (a as number) + b * ${k} }`).join('\n')
    write(`m${i}.tsx`, `import { useState, type ReactNode } from 'react'\n` + children.map((child) => `import { C${child}, v${child} } from './m${child}'\n`).join('')
      + `interface Props${i} { label?: string; children?: ReactNode }\n${body}\n`
      + `export const v${i}: number = ${[`f${i}_0(1)`, ...children.map((child) => `v${child}`)].join(' + ')}\n`
      + `export function C${i}({ label = 'm${i}', children }: Props${i}) {\n  const [on, set] = useState<boolean>(false)\n`
      + `  return (\n    <div className={on ? 'on' : 'off'} title={label} onClick={() => set(!on)}>\n      ${children.map((child) => `<C${child} />`).join('')}{children}\n    </div>\n  )\n}\n`)
  }
  write('greet.tsx', greeting(true, 'start'))
  write('style.css', '#out { color: rgb(0, 0, 0) }\n')
  write('app.tsx', `import { Greet } from './greet'\nimport { C0, v0 } from './m0'\nexport function App() { return <><p id="out"><Greet /> {v0}</p><C0 /></> }\n`)
  write('main.tsx', `import { createRoot } from 'react-dom/client'\nimport { App } from './app'\nimport './style.css'\ncreateRoot(document.getElementById('root')!).render(<App />)\n`)
  const script = tool === 'rsbuild' ? '' : '<script type="module" src="./main.tsx"></script>'
  write('index.html', `<!doctype html>\n<html><head></head>\n<body><div id="root"></div>${script}</body></html>\n`)
  if (tool === 'vite') write('vite.config.mjs', `import react from '@vitejs/plugin-react'\nexport default { plugins: [react()] }\n`)
  if (tool === 'rsbuild') {
    write('rsbuild.config.mjs', `import { pluginReact } from '@rsbuild/plugin-react'\nexport default { plugins: [pluginReact()], source: { entry: { index: './main.tsx' } }, html: { template: './index.html' }, dev: { lazyCompilation: false } }\n`)
  }
}
const isReact = process.argv.includes('--react')
const greeting = (react, text) => react ? `export function Greet() { return <b>{'${text}'}</b> }\n` : `export const greet = () => '${text}'\n`

const all_tools = {
  amybuild: (folder, port) => [amybuild, ['dev', folder, '--port', port]],
  vite: (folder, port) => ['node', [path.join(packages, 'vite/bin/vite.js'), folder, '--port', port, '--strictPort', '--force', '--logLevel', 'warn']],
  rsbuild: (folder, port) => ['node', [path.join(packages, '@rsbuild/core/bin/rsbuild.js'), 'dev', '--port', port]],
  bun: (folder, port) => ['bun', ['./index.html', `--port=${port}`]],
}

const tools = Object.fromEntries(argument("--tools", Object.keys(all_tools).join()).split(",").map((name) => [name, all_tools[name]]))
const freePort = () => new Promise((resolve) => {
  const server = net.createServer().listen(0, () => { const { port } = server.address(); server.close(() => resolve(port)) })
})

/** Memory (MiB) and processor time (s) of a process and all below it. */
function usage(pid) {
  const all = execFileSync('ps', ['-axo', 'pid=,ppid=,rss=,time=']).toString().trim().split('\n').map((line) => line.trim().split(/\s+/))
  const ids = new Set([String(pid)])
  for (let i = 0; i < 5; i++) for (const [id, parent] of all) if (ids.has(parent)) ids.add(id)
  let memory = 0
  let time = 0
  for (const [id, , rss, spent] of all) {
    if (!ids.has(id)) continue
    memory += Number(rss) / 1024
    time += spent.split(':').reduce((sum, part) => sum * 60 + Number(part), 0)
  }
  return { memory, time }
}

const running = new Set()
process.on('exit', () => { for (const child of running) child.kill('SIGKILL') })

const browser = spawn(chrome, ['--headless=new', '--remote-debugging-port=0', '--no-first-run',
  `--user-data-dir=${path.join(temporary, 'profile')}`, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] })
running.add(browser)
const debugPort = await new Promise((resolve) => browser.stderr.on('data', (data) => {
  const found = String(data).match(/DevTools listening on ws:\/\/[^:]+:(\d+)/)
  if (found) resolve(found[1])
}))

async function openPage() {
  const target = await (await fetch(`http://127.0.0.1:${debugPort}/json/new?about:blank`, { method: 'PUT' })).json()
  const socket = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((resolve) => { socket.onopen = resolve })
  const waiting = new Map()
  let next = 0
  socket.onmessage = (event) => {
    const message = JSON.parse(event.data)
    waiting.get(message.id)?.(message)
    waiting.delete(message.id)
  }
  const call = (method, params) => new Promise((resolve) => {
    waiting.set(++next, resolve)
    socket.send(JSON.stringify({ id: next, method, params }))
  })
  return {
    go: (url) => call('Page.navigate', { url }),
    run: async (expression) => (await call('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true })).result?.result?.value,
    close: () => fetch(`http://127.0.0.1:${debugPort}/json/close/${target.id}`),
  }
}

async function until(check, what, limit = 120000) {
  for (const end = performance.now() + limit; performance.now() < end; await sleep(2)) if (await check().catch(() => false)) return
  throw new Error(`timed out: ${what}`)
}

/** Writes and waits for the page to show it. Returns the times to the change and to the next frame. */
async function edit(page, file, text, seen) {
  // Looks again after every task of the page: not every server changes the DOM to change a style sheet.
  const changed = page.run(`new Promise((done) => { const channel = new MessageChannel()
    channel.port1.onmessage = () => (${seen}) ? done(1) : channel.port2.postMessage(0); channel.port2.postMessage(0) })`)
  const framed = page.run(`new Promise((done) => { const look = () => (${seen}) ? done(1) : requestAnimationFrame(look); requestAnimationFrame(look) })`)
  await sleep(15 + Math.random() * 20)
  const from = performance.now()
  fs.writeFileSync(file, text)
  const late = sleep(10000).then(() => { throw new Error(`no update: ${text}`) })
  await Promise.race([changed, late])
  const change = performance.now() - from
  await Promise.race([framed, late])
  return [change, performance.now() - from]
}

/** Servers of the first round, which go on to show what they do without work: all at once, since it hardly differs between
 * rounds and `ps` counts in steps of 10 ms. */
const idle = []
const end = (server) => { server.kill('SIGKILL'); running.delete(server) }

async function measure(tool, size, round) {
  const folder = path.join(temporary, `${tool}-${size}-${round}`)
  ;(isReact ? makeReact : makeApp)(folder, size, tool)
  const port = String(await freePort())
  const [command, args] = tools[tool](folder, port)
  const page = await openPage()
  const started = performance.now()
  const server = spawn(command, args, { cwd: folder, stdio: ['ignore', 'ignore', 'pipe'], env: { ...process.env, NODE_PATH: packages } })
  running.add(server)
  let errors = ''
  server.stderr.on('data', (data) => { errors += data })
  try {
    const site = `http://localhost:${port}/`
    await until(async () => { await new Promise((resolve, reject) => {
      const socket = net.connect(Number(port), 'localhost', () => { socket.end(); resolve() }).on('error', reject)
    }); return true }, `${tool} listens`)
    const ready = performance.now() - started
    const expected = `'start ${size}'`
    await page.go(site)
    await until(() => page.run(`document.querySelector('#out')?.textContent === ${expected}`), `${tool} shows the page`)
    const first = performance.now() - started
    await sleep(500)

    const scripts = [], styles = [], frames = []
    for (let i = 0; i < edits; i++) {
      const [change, frame] = await edit(page, path.join(folder, isReact ? 'greet.tsx' : 'greet.js'), greeting(isReact, `t${i}`),
        `document.querySelector('#out')?.textContent === 't${i} ${size}'`)
      scripts.push(change)
      frames.push(frame)
    }
    for (let i = 0; i < edits; i++) {
      const color = `rgb(${i % 250 + 1}, 7, 9)`
      const [change] = await edit(page, path.join(folder, 'style.css'), `#out { color: ${color} }\n`,
        `getComputedStyle(document.querySelector('#out')).color === '${color}'`)
      styles.push(change)
    }
    const now = usage(server.pid)
    const times = { ready: [ready], first: [first], scripts, frames, styles, memory: [now.memory] }
    if (round === 0) idle.push({ tool, server })
    return times
  } catch (error) {
    return { failed: `${error.message} ${errors.slice(-400)}` }
  } finally {
    if (!idle.some((one) => one.server === server)) end(server)
    await page.close()
  }
}

const at = (all, p) => { const sorted = [...all].sort((a, b) => a - b); return sorted[Math.floor(p * (sorted.length - 1))] }
const show = (value) => value < 10 ? value.toFixed(1) : value.toFixed(0)
const results = {}
for (const size of sizes) {
  for (let round = 0; round < rounds; round++) {
    for (const tool of Object.keys(tools)) {
      const one = await measure(tool, size, round)
      const all = (results[`${tool} ${size}`] ??= {})
      for (const [name, values] of Object.entries(one)) all[name] = [...(all[name] ?? []), ...[values].flat()]
      console.error(`${size} modules, round ${round + 1}, ${tool}: ${one.failed ?? `page ${show(one.first[0])} ms, edit ${show(at(one.scripts, 0.5))} ms`} (load ${os.loadavg()[0].toFixed(1)})`)
    }
    if (round > 0) continue
    const before = idle.map(({ server }) => usage(server.pid).time)
    await sleep(10000)
    idle.forEach(({ tool, server }, i) => { results[`${tool} ${size}`].idle = [(usage(server.pid).time - before[i]) * 10] })
    for (const { server } of idle.splice(0)) end(server)
  }
  console.log(`\n${size} modules\n\n| | ${Object.keys(tools).join(' | ')} |\n|---|${'---:|'.repeat(Object.keys(tools).length)}`)
  for (const [title, name, p] of [['server listens, ms', 'ready', 0.5], ['first page, ms', 'first', 0.5], ['JS edit p50, ms', 'scripts', 0.5],
    ['JS edit p95, ms', 'scripts', 0.95], ['JS edit p99, ms', 'scripts', 0.99], ['JS edit to frame p50, ms', 'frames', 0.5],
    ['CSS edit p50, ms', 'styles', 0.5], ['CSS edit p99, ms', 'styles', 0.99], ['memory, MiB', 'memory', 0.5], ['idle CPU, %', 'idle', 0.5]]) {
    const cells = Object.keys(tools).map((tool) => {
      const one = results[`${tool} ${size}`]
      return one.failed || !one[name] ? 'failed' : show(at(one[name], p))
    })
    console.log(`| ${title} | ${cells.join(' | ')} |`)
  }
}
fs.writeFileSync(path.join(os.tmpdir(), 'devservers-raw.json'), JSON.stringify(results))
browser.kill('SIGKILL')
await sleep(500)
fs.rmSync(temporary, { recursive: true, force: true, maxRetries: 5 })
process.exit(0)
