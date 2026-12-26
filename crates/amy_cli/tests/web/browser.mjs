// Uses examples/ui/todo.amy as people do, in Chrome without a window, and compares what scene.amy draws there with what this computer
// draws. No packages.
//
//   node browser.mjs <folder of todo> <folder of scene> <folder of threads> [<what scene.amy printed here>]
import { spawn } from 'node:child_process'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'

const [todo, scene, threads, here] = process.argv.slice(2)
const chrome = process.env.CHROME ?? [
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/usr/bin/google-chrome', '/usr/bin/chromium',
].find((file) => fs.existsSync(file))
if (!chrome) { console.log('skipped: no Chrome'); process.exit(0) }

const sleep = (time) => new Promise((resolve) => setTimeout(resolve, time))
const kinds = { html: 'text/html', js: 'text/javascript', wasm: 'application/wasm' }
/// Only with these headers a page may have threads.
const isolated = { 'cross-origin-opener-policy': 'same-origin', 'cross-origin-embedder-policy': 'require-corp' }
const serve = (folder, headers = {}) => new Promise((resolve) => {
  const server = http.createServer((request, response) => {
    const name = path.join(folder, request.url === '/' ? 'index.html' : request.url)
    if (!fs.existsSync(name)) return response.writeHead(404).end()
    response.writeHead(200, { ...headers, 'content-type': kinds[name.split('.').pop()] ?? 'text/plain' }).end(fs.readFileSync(name))
  }).listen(0, '127.0.0.1', () => resolve(`http://127.0.0.1:${server.address().port}/`))
})

const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'amy-web-'))
// Computers without a graphics processor, as in CI, only draw with the second one.
const browser = spawn(chrome, ['--headless=new', '--enable-unsafe-swiftshader', '--remote-debugging-port=0', '--no-first-run', '--no-sandbox',
  '--disable-renderer-backgrounding', '--disable-background-timer-throttling', ...(process.env.CHROME_FLAGS?.split(' ') ?? []),
  `--user-data-dir=${profile}`, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] })
process.on('exit', () => { browser.kill('SIGKILL'); try { fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5 }) } catch {} })
process.on('SIGTERM', () => process.exit(1))
const port = await new Promise((resolve, reject) => {
  let said = ''
  browser.stderr.on('data', (data) => { const found = (said += data).match(/DevTools listening on ws:\/\/[^:]+:(\d+)/); if (found) resolve(found[1]) })
  browser.on('exit', (code) => reject(new Error(`Chrome ended with ${code}: ${said}`)))
})

async function open(site) {
  const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })).json()
  const socket = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((resolve) => { socket.onopen = resolve })
  const [waiting, printed] = [new Map(), []]
  let next = 0
  socket.onmessage = ({ data }) => {
    const { id, method, params, result, error } = JSON.parse(data)
    if (method === 'Runtime.consoleAPICalled') printed.push(...params.args.map((each) => String(each.value)))
    if (method === 'Runtime.exceptionThrown') printed.push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text)
    if (error) waiting.get(id)?.reject(new Error(error.message))
    waiting.get(id)?.resolve(result)
    waiting.delete(id)
  }
  const send = (method, params = {}) => new Promise((resolve, reject) => { waiting.set(++next, { resolve, reject }); socket.send(JSON.stringify({ id: next, method, params })) })
  const run = async (expression) => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true })
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description)
    return result.value
  }
  await send('Runtime.enable')
  await send('Page.enable')
  const size = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 2, mobile: false })
  await size(900, 640)
  // Counts the pictures that the page asks for, and the letters that it measures.
  await send('Page.addScriptToEvaluateOnNewDocument', { source: `window.asked = 0; const real = requestAnimationFrame; window.requestAnimationFrame = (then) => { asked++; return real(then) }
    window.measured = 0; const pen = OffscreenCanvasRenderingContext2D.prototype, measure = pen.measureText; pen.measureText = function (text) { measured += text.length; return measure.call(this, text) }` })
  await send('Page.navigate', { url: site })
  return { send, run, size, printed }
}

/** Waits until `what` gives `expected`, and says what it gave if it never does. */
async function soon(what, expected, said = 'not what was expected') {
  let got
  for (const until = Date.now() + 20000; Date.now() < until;) {
    got = await what()
    try { assert.deepEqual(got, expected); return } catch { await sleep(50) }
  }
  assert.deepEqual(got, expected, `${said}: ${JSON.stringify(got)} instead of ${JSON.stringify(expected)}`)
}

// ---- the todo app ----
{
  const { send, run, size, printed } = await open(await serve(todo))
  const tasks = () => run(`[...document.querySelectorAll('[role=checkbox]')].map((each) => (each.ariaChecked === 'true' ? 'x ' : '') + each.ariaLabel)`)
  const field = () => run(`(() => { const a = document.activeElement; return a.tagName === 'TEXTAREA' ? [a.value, a.selectionStart, a.selectionEnd] : a.tagName })()`)
  const middle = (part) => run(`(() => { const all = [...document.querySelectorAll('[role]')].filter((each) => ${part}); const b = all[0].getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2] })()`)
  const click = async (part) => {
    const [x, y] = await middle(part)
    for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: 1 })
  }
  const key = async (key, code, windowsVirtualKeyCode, text) => {
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode, text })
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode })
  }
  const first = ['Water the plants', 'Run five kilometers', 'Pick new colors for the cover', 'x Draw everything with the GPU', 'x Style windows with real CSS']
  await soon(tasks, first, `nothing opened: ${printed.join('\n')}`)

  await click(`each.role === 'textbox'`)
  for (const letter of 'Tea ') await key(letter, '', 0, letter)
  // As an input method for Japanese does it: what is not chosen yet is a part of the text already.
  await send('Input.imeSetComposition', { text: 'にほ', selectionStart: 2, selectionEnd: 2 })
  await soon(field, ['Tea にほ', 6, 6])
  await send('Input.insertText', { text: '日本' })
  await soon(field, ['Tea 日本', 6, 6])
  await key('Enter', 'Enter', 13, '\r')
  await soon(tasks, ['Tea 日本', ...first])
  await soon(field, ['', 0, 0])

  await click(`each.role === 'checkbox'`)
  await soon(tasks, ['x Tea 日本', ...first])
  // With the keyboard, from the field on: the second of the three views is what is left to do.
  const focused = () => run(`document.activeElement.ariaLabel`)
  for (const name of ['All', 'Active']) {
    await key('Tab', 'Tab', 9)
    await soon(focused, name)
  }
  await key(' ', 'Space', 32, ' ')
  await soon(tasks, first.slice(0, 3))

  const wide = () => run(`(() => { const c = document.querySelector('canvas'); return [c.width, c.height] })()`)
  await soon(wide, [1800, 1280])
  const [before] = await middle(`each.role === 'button' && each.ariaLabel.includes('Add')`)
  await size(600, 500)
  await soon(wide, [1200, 1000])
  await soon(async () => (await middle(`each.role === 'button' && each.ariaLabel.includes('Add')`))[0], before - 300)

  // At rest nothing asks for a picture, as no cursor blinks in a button.
  await sleep(1000)
  const asked = await run('asked')
  await sleep(1000)
  assert.equal(await run('asked'), asked, 'pictures at rest')
  assert.deepEqual(printed, [])
}

// ---- long texts ----
{
  const { send, run, printed } = await open(await serve(todo))
  const input = `[...document.querySelectorAll('[role=textbox]')][0]`
  await soon(() => run(`!!${input}`), true, `nothing opened: ${printed.join('\n')}`)
  const [x, y] = await run(`(() => { const b = ${input}.getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2] })()`)
  for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 })
  await soon(() => run('document.activeElement.tagName'), 'TEXTAREA')
  /** How many letters are measured until a text that was typed is shown. */
  const measured = async (text) => {
    await run('measured = 0')
    await send('Input.insertText', { text })
    await soon(async () => await run('measured') > 0, true)
    await sleep(500)
    return run('measured')
  }
  // A word without spaces, as all of a paragraph in Chinese is. Measured from its start for each letter, it would be two million.
  assert.ok(await measured('水'.repeat(2000)) < 100000, 'a long word is measured again and again')
  // More different words than are kept, and then one more letter.
  await measured(` ${[...Array(21000).keys()].join(' ')} `)
  assert.ok(await measured('x') < 1000, 'words that are still shown are measured again')
  assert.deepEqual(printed, [])
}

// ---- threads ----
for (const [headers, button, said] of [
  [isolated, 'Close', ['6 done at the end']], [isolated, 'Fail', ['error a task fails']],
  // Without threads, the tasks begin when the window is closed.
  [{}, 'Close', ['6 done at the end']],
]) {
  const { send, run, printed } = await open(await serve(threads, headers))
  const names = () => run(`[...document.querySelectorAll('[role=button]')].map((each) => each.ariaLabel)`)
  await soon(names, [`${headers === isolated ? 6 : 0} done, 4 sums`, 'Close', 'Fail'], `nothing opened: ${printed.join('\n')}`)
  const [x, y] = await run(`(() => { const b = [...document.querySelectorAll('[role=button]')].find((each) => each.ariaLabel === '${button}').getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2] })()`)
  for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 })
  await soon(async () => printed.join('').trim().split('\n'), said)
  await soon(names, [])
}

// ---- the pictures ----
{
  const { printed } = await open(await serve(scene))
  const pictures = (text) => text.split('\n').filter((line) => /^\d+ \d+ [0-9a-f]+$/.test(line)).map((line) => {
    const [width, height, points] = line.split(' ')
    return { size: `${width}x${height}`, points: Buffer.from(points, 'hex') }
  })
  await soon(async () => printed.join('').length > 6e6 || printed.map((text) => text.slice(0, 300)), true)
  const drawn = pictures(printed.join('\n'))
  const own = here ? pictures(fs.readFileSync(here, 'utf8')) : []
  own.forEach(({ size, points }, i) => {
    assert.equal(drawn[i].size, size)
    let far = 0
    for (let at = 0; at < points.length; at += 4) if ([0, 1, 2].some((c) => Math.abs(points[at + c] - drawn[i].points[at + c]) > 32)) far++
    const share = far / (points.length / 4) * 100
    console.log(`picture ${i + 1}: ${share.toFixed(3)} % of the points look different`)
    // Each system draws letters in its own way.
    assert.ok(share < (i < 2 ? 0.1 : 3), `picture ${i + 1} looks different`)
  })
}
process.exit(0)
