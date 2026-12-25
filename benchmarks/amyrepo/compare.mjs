// How long tools take to say which builds a change means, in turns: AmyRepo, Turborepo, Nx with and without its daemon, moon and
// pnpm. Each has its own copy of the same workspace, since some write into it. The answers are compared as well.
//
//   node compare.mjs <amyrepo program> <folder with node_modules> [--projects 1000] [--files 8] [--runs 20] [--only turbo,nx]
//                    [--cases cold,same,...] [--raw FILE.json]
//
// The folder has turbo, nx and @moonrepo/cli (`npm i turbo@2.11.17 nx@24.0.7 @moonrepo/cli@2.6.10`), and pnpm comes from the PATH.
// Bun is not here: it has no command that says what a change reaches. Nothing is built, so this is the time until the first
// task could start. It needs /usr/bin/time of macOS or GNU time, which counts memory and processor time.
import { execFileSync, spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { makeWorkspace, placesIn } from './workspace.mjs'

const argument = (name, usual) => process.argv.includes(name) ? process.argv[process.argv.indexOf(name) + 1] : usual
const amyrepo = path.resolve(process.argv[2])
const modules = path.resolve(process.argv[3], 'node_modules')
const size = Number(argument('--projects', 1000))
const runs = Number(argument('--runs', 20))
const temporary = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'planners-')))
const main = path.join(temporary, 'main')
const caches = path.join(temporary, 'amyrepo-cache')
const isMac = process.platform === 'darwin'
const program = (name) => path.join(modules, '.bin', name)

const made = makeWorkspace(main, size, Number(argument('--files', 8)))
const git = (root, ...words) => execFileSync('git', ['-c', 'user.name=x', '-c', 'user.email=x@localhost', '-c', 'core.hooksPath=/dev/null', '-c', 'commit.gpgsign=false', '-c', 'gc.auto=0', ...words], { cwd: root, stdio: ['ignore', 'pipe', 'ignore'] }).toString()

const { shared, middle } = placesIn(size)
// Whoever calls pnpm lets it add its own version to the lockfile. That happens once, before anybody compares anything with it.
execFileSync('pnpm', ['list', '-r', '--depth', '-1'], { cwd: main, stdio: 'ignore' })
git(main, 'commit', '-q', '--allow-empty', '-a', '-m', 'What pnpm writes')
fs.appendFileSync(path.join(main, middle, 'src/part1.ts'), 'export const last = 1\n')
git(main, 'commit', '-q', '-a', '-m', 'Edit one in the middle again')

/** Nx reads what is installed. This stands for it, so that it does not have to be installed for each project. */
function install(root) {
  const folder = path.join(root, 'node_modules')
  fs.mkdirSync(folder)
  for (const name of fs.readdirSync(modules)) if (!name.startsWith('.package')) fs.symlinkSync(path.join(modules, name), path.join(folder, name))
  fs.writeFileSync(path.join(folder, '.modules.yaml'), '{"hoistedDependencies":{},"layoutVersion":5}\n')
}

const quiet = { ...process.env, NX_NO_CLOUD: 'true', NX_TUI: 'false', NX_DAEMON: 'false', TURBO_TELEMETRY_DISABLED: '1', DO_NOT_TRACK: '1', AMYREPO_CACHE: caches, CI: '', NO_COLOR: '1' }
const forget = (root, ...folders) => { for (const one of folders) fs.rmSync(path.join(root, one), { recursive: true, force: true }) }
const folderNames = (list) => [...new Set(list)].sort()
const bare = (name) => name.replace('@fixture/', '')

const tools = {
  amyrepo: {
    words: (base) => [amyrepo, 'affected', '-t', 'build', '--base', base, '--json'],
    forget: () => fs.rmSync(caches, { recursive: true, force: true }),
    read: (text) => JSON.parse(text).tasks.filter((one) => one.cause !== 'before').map((one) => bare(one.project)),
    version: () => execFileSync('git', ['-C', import.meta.dirname, 'rev-parse', '--short', 'HEAD']).toString().trim(),
  },
  turbo: {
    words: () => [program('turbo'), 'run', 'build', '--affected', '--dry=json'], env: (base) => ({ TURBO_SCM_BASE: base }),
    forget: (root) => forget(root, '.turbo', 'node_modules/.cache/turbo'),
    // It lists what comes before as well, and does not say which is which.
    read: (text) => JSON.parse(text.slice(text.indexOf('{'))).packages.map(bare),
    version: () => execFileSync(program('turbo'), ['--version'], { env: quiet }).toString().trim(),
  },
  nx: {
    words: (base) => [program('nx'), 'affected', '-t', 'build', `--base=${base}`, '--graph=stdout'],
    forget: (root) => forget(root, '.nx'), // It lists what comes before as well.
    read: (text) => Object.values(JSON.parse(text.slice(text.indexOf('{'))).tasks.tasks).map((one) => bare(one.target.project)),
    version: () => JSON.parse(fs.readFileSync(path.join(modules, 'nx/package.json'))).version,
  },
  moon: {
    words: (base) => [program('moon'), 'query', 'affected', base, '--downstream', 'deep'],
    forget: (root) => forget(root, '.moon/cache'),
    read: (text) => Object.keys(JSON.parse(text).projects ?? {}),
    version: () => execFileSync(program('moon'), ['--version']).toString().trim(),
  },
  pnpm: {
    words: (base) => ['pnpm', 'list', '-r', '--depth', '-1', '--json', '--filter', `...[${base}]`],
    forget: () => {}, read: (text) => JSON.parse(text).map((one) => bare(one.name)).filter((one) => one !== 'fixture'),
    version: () => execFileSync('pnpm', ['--version'], { cwd: os.tmpdir() }).toString().trim(),
  },
}
tools.nxDaemon = { ...tools.nx, env: () => ({ NX_DAEMON: 'true' }), forget: (root) => { spawnSync(program('nx'), ['daemon', '--stop'], { cwd: root, env: { ...quiet, NX_DAEMON: 'true' } }); forget(root, '.nx') } }
const wanted = argument('--only', 'amyrepo,turbo,nx,nxDaemon,moon,pnpm').split(',')

/** One run, with its time, processor time and largest memory. The programs behind it, such as Git, count as well. */
function run(name, root, base) {
  const tool = tools[name]
  const report = path.join(temporary, 'time')
  const words = isMac ? ['-l', '-o', report] : ['-v', '-o', report]
  const start = process.hrtime.bigint()
  const done = spawnSync('/usr/bin/time', [...words, ...tool.words(base)], { cwd: root, env: { ...quiet, ...tool.env?.(base) }, maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'pipe'] })
  const ms = Number(process.hrtime.bigint() - start) / 1e6
  if (done.status !== 0) throw new Error(`${name} failed: ${done.error ?? done.stderr.toString().slice(0, 2000)}`)
  const text = fs.readFileSync(report, 'utf8')
  const number = (pattern) => Number(text.match(pattern)?.[1] ?? NaN)
  return isMac ? { ms, cpu: (number(/([\d.]+) user/) + number(/([\d.]+) sys/)) * 1000, memory: number(/(\d+)\s+maximum resident/) / 1e6, text: done.stdout.toString() }
    : { ms, cpu: (number(/User time.*: ([\d.]+)/) + number(/System time.*: ([\d.]+)/)) * 1000, memory: number(/Maximum resident.*: (\d+)/) / 1e3, text: done.stdout.toString() }
}

/** Adds something to a file, in place as an editor does it, and says how to take it back. */
const append = (root, file, text) => {
  const place = path.join(root, file)
  const old = fs.readFileSync(place)
  fs.writeFileSync(place, Buffer.concat([old, Buffer.from(text)]))
  return () => fs.writeFileSync(place, old)
}
// A branch with an edit in every twentieth project.
git(main, 'checkout', '-q', '-b', 'other')
const all = [...fs.readdirSync(path.join(main, 'packages')).map((one) => `packages/${one}`)]
for (let i = 0; i < all.length; i += 20) append(main, `${all[i]}/src/part2.ts`, 'export const other = 1\n')
git(main, 'commit', '-q', '-a', '-m', 'Edit many')
git(main, 'checkout', '-q', 'main')

// Each tool gets its own copy, and Git learns the new dates.
const roots = {}
for (const name of wanted) {
  roots[name] = path.join(temporary, name)
  execFileSync('cp', isMac ? ['-cR', main, roots[name]] : ['-a', '--reflink=auto', main, roots[name]])
  install(roots[name])
  git(roots[name], 'update-index', '-q', '--refresh')
}

/** What happens before each run, which does not count, and what it is compared with. `before` returns how to undo it. */
let turn = 0
const cases = {
  cold: { base: 'HEAD~1', before: (root, name) => tools[name].forget(root) },
  same: { base: 'HEAD~1', before: () => {} },
  edit: { base: 'HEAD', before: (root) => append(root, `${middle}/src/part1.ts`, `export const edit${turn} = 1\n`) },
  import: { base: 'HEAD', before: (root) => append(root, `${middle}/src/part1.ts`, `import '@fixture/${turn % 2 ? 'p00001' : 'p00002'}'\n`) },
  newfile: { base: 'HEAD', before: (root) => { const file = path.join(root, middle, `src/new${turn}.ts`); fs.writeFileSync(file, 'export {}\n'); return () => fs.rmSync(file) } },
  shared: { base: 'HEAD', before: (root) => append(root, `${shared}/src/part1.ts`, `export const edit${turn} = 1\n`) },
  lockfile: { base: 'HEAD', before: (root) => append(root, 'pnpm-lock.yaml', `\n# ${turn}\n`) },
  switch: { base: 'HEAD~1', before: (root) => { git(root, 'checkout', '-q', 'other'); git(root, 'checkout', '-q', turn % 2 ? 'main' : 'other') } },
  worktree: {
    base: 'HEAD~1',
    before: (root, name) => { const tree = path.join(temporary, `${name}-tree`); git(root, 'worktree', 'add', '-q', '--detach', tree, 'main'); install(tree); return () => git(root, 'worktree', 'remove', '--force', tree) },
    root: (name) => path.join(temporary, `${name}-tree`),
  },
}
const chosen = argument('--cases', Object.keys(cases).join(',')).split(',')
const at = (list, share) => [...list].sort((a, b) => a - b)[Math.min(list.length - 1, Math.floor(list.length * share))]

const raw = {
  machine: `${os.cpus()[0].model}, ${os.cpus().length} threads, ${os.type()} ${os.release()}`, date: new Date().toISOString(), projects: size, edges: made.edges,
  files: Number(git(main, 'ls-files').split('\n').length - 1), versions: Object.fromEntries(wanted.map((name) => [name, tools[name].version()])), load: os.loadavg(), runs: {},
}
console.log(`${raw.machine}\n${size} projects, ${raw.edges} edges, ${raw.files} files, ${runs} runs in turns\n${JSON.stringify(raw.versions)}\n`)
console.log('case       tool        p50 ms   p95 ms   CPU ms      MB  projects')
for (const one of chosen) {
  const { base, before, root: rootOf } = cases[one]
  raw.runs[one] = Object.fromEntries(wanted.map((name) => [name, []]))
  const answers = {}
  // The first round only fills the caches.
  for (let round = 0; round <= runs; round++) {
    // Each tool is first once in a while.
    for (let k = 0; k < wanted.length; k++) {
      const name = wanted[(k + round) % wanted.length]
      if (one === 'worktree' && name === 'nxDaemon') continue
      turn = round
      const undo = before(roots[name], name)
      const { text, ...numbers } = run(name, rootOf ? rootOf(name) : roots[name], base)
      if (round > 0) raw.runs[one][name].push(numbers)
      if (round === runs) answers[name] = folderNames(tools[name].read(text))
      undo?.()
    }
  }
  for (const name of wanted) {
    const list = raw.runs[one][name]
    if (list.length === 0) continue
    const right = answers[name] && answers.amyrepo ? (answers[name].join() === answers.amyrepo.join() ? '' : answers.amyrepo.every((one) => answers[name].includes(one)) ? ' (and more)' : ' (another answer)') : ''
    console.log(`${one.padEnd(10)} ${name.padEnd(9)} ${at(list.map((x) => x.ms), 0.5).toFixed(1).padStart(8)} ${at(list.map((x) => x.ms), 0.95).toFixed(1).padStart(8)} ${at(list.map((x) => x.cpu), 0.5).toFixed(0).padStart(8)} ${Math.max(...list.map((x) => x.memory)).toFixed(1).padStart(7)}  ${answers[name]?.length ?? '-'}${right}`)
  }
  for (const name of wanted) git(roots[name], 'checkout', '-q', 'main')
}
if (argument('--raw')) fs.writeFileSync(argument('--raw'), JSON.stringify(raw))
if (wanted.includes('nxDaemon')) tools.nxDaemon.forget(roots.nxDaemon)
fs.rmSync(temporary, { recursive: true, force: true })
