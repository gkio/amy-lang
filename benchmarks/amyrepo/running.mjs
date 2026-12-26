// How long tools take to run `build` in all projects, in turns: AmyRepo, Turborepo, Bun, pnpm and moon. Each has its own copy of the
// same workspace, and all of them run the same small script in each project. What they wrote is compared at the end.
//
//   node running.mjs <amyrepo program> <folder with node_modules> [--projects 300] [--runs 5] [--only amyrepo,turbo] [--cases same,edit,back]
//
// `cold`: nothing is kept and nothing was built. `same`: nothing changed since the last run. `edit`: one file in the middle changed.
// `back`: all that was built is deleted, and comes back from what the tool keeps.
// Bun and `pnpm -r run` keep nothing, so they run everything each time. The folder is the same as for `compare.mjs`.
import { execFileSync, spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { makeWorkspace, placesIn } from './workspace.mjs'

const argument = (name, usual) => process.argv.includes(name) ? process.argv[process.argv.indexOf(name) + 1] : usual
const amyrepo = path.resolve(process.argv[2])
const program = (name) => path.join(path.resolve(process.argv[3], 'node_modules/.bin'), name)
const size = Number(argument('--projects', 300))
const runs = Number(argument('--runs', 5))
const temporary = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'runners-')))
const main = path.join(temporary, 'main')
const caches = path.join(temporary, 'amyrepo-cache')
makeWorkspace(main, size)
const { middle } = placesIn(size)

// pnpm would install first, also below Turborepo. Without that, both are faster.
const env = { ...process.env, TURBO_TELEMETRY_DISABLED: '1', DO_NOT_TRACK: '1', NO_COLOR: '1', CI: '', AMYREPO_CACHE: caches, npm_config_verify_deps_before_run: 'false', pnpm_config_verify_deps_before_run: 'false' }
const tools = {
  amyrepo: { words: [amyrepo, 'run', 'build'], forget: () => fs.rmSync(caches, { recursive: true, force: true }) },
  turbo: { words: [program('turbo'), 'run', 'build', '--output-logs=errors-only'], forget: (root) => fs.rmSync(path.join(root, '.turbo'), { recursive: true, force: true }) },
  bun: { words: ['bun', 'run', '--filter', '*', 'build'] },
  pnpm: { words: ['pnpm', '-r', '--reporter=silent', 'run', 'build'] },
  moon: { words: [program('moon'), 'run', ':build'], forget: (root) => fs.rmSync(path.join(root, '.moon/cache'), { recursive: true, force: true }) },
}
const wanted = argument('--only', Object.keys(tools).join(',')).split(',')
const roots = Object.fromEntries(wanted.map((name) => [name, path.join(temporary, name)]))
for (const name of wanted) {
  execFileSync('cp', process.platform === 'darwin' ? ['-cR', main, roots[name]] : ['-a', '--reflink=auto', main, roots[name]])
  execFileSync('git', ['update-index', '-q', '--refresh'], { cwd: roots[name] })
}
const folders = ['apps', 'packages'].flatMap((one) => fs.readdirSync(path.join(main, one)).map((name) => `${one}/${name}`))
const outputs = (root) => folders.map((one) => { try { return fs.readFileSync(path.join(root, one, 'dist/index.js'), 'utf8') } catch { return 'missing' } }).join('\0')

function run(name) {
  const [first, ...words] = tools[name].words
  const start = process.hrtime.bigint()
  const done = spawnSync(first, words, { cwd: roots[name], env, stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 1 << 30 })
  if (done.status !== 0) throw new Error(`${name} failed: ${done.error ?? done.stderr.toString().slice(-2000)}`)
  return Number(process.hrtime.bigint() - start) / 1e6
}
const before = {
  cold: (name) => { tools[name].forget?.(roots[name]); for (const one of folders) fs.rmSync(path.join(roots[name], one, 'dist'), { recursive: true, force: true }) },
  same: () => {},
  back: (name) => { for (const one of folders) fs.rmSync(path.join(roots[name], one, 'dist'), { recursive: true, force: true }) },
  edit: (name, turn) => fs.appendFileSync(path.join(roots[name], middle, 'src/part1.ts'), `export const edit${turn} = 1\n`),
}

console.log(`${os.cpus()[0].model}, ${os.cpus().length} threads, ${size} projects, ${runs} runs in turns, load ${os.loadavg()[0].toFixed(0)}\n`)
console.log('case  tool        p50 ms   least    most')
for (const one of argument('--cases', 'cold,same,back,edit').split(',')) {
  const times = Object.fromEntries(wanted.map((name) => [name, []]))
  // The first round does not count, unless each round starts from nothing.
  for (let turn = one === 'cold' ? 1 : 0; turn <= runs; turn++) {
    for (let k = 0; k < wanted.length; k++) {
      const name = wanted[(k + turn) % wanted.length]
      before[one](name, turn)
      const ms = run(name)
      if (turn > 0) times[name].push(ms)
    }
  }
  const right = outputs(roots[wanted[0]])
  for (const name of wanted) {
    const list = times[name].sort((a, b) => a - b)
    console.log(`${one.padEnd(5)} ${name.padEnd(8)} ${list[list.length >> 1].toFixed(0).padStart(9)} ${list[0].toFixed(0).padStart(7)} ${list.at(-1).toFixed(0).padStart(7)}${outputs(roots[name]) === right ? '' : '  wrote something else'}`)
  }
}
fs.rmSync(temporary, { recursive: true, force: true })
