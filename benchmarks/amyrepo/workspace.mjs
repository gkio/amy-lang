// Makes a workspace with many projects, the same each time, that AmyRepo, Nx, Turborepo and moon can all read.
//
//   node workspace.mjs <folder> <projects> [--files 8]
//
// A tenth of the projects stand alone, a tenth are chains of 50, a fifth are diamonds of four, and the rest are layers:
// each needs three or so of the layers below, and one of the three that nearly everybody uses. Each has a package.json with
// `build`, `test` and `lint`, some source files that import what it needs, a test and a readme. One in 20 is an app, and one in
// 40 makes a file that it then reads. All of it is in one commit, and a second one edits a project in the middle.
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'

/** Always the same numbers. */
function random(seed) {
  let state = seed
  return (limit) => {
    state = (state * 1103515245 + 12345) % 2147483648
    return Math.floor((state / 2147483648) * limit)
  }
}

/** What each project needs, as numbers of projects before it. */
export function needsOf(size) {
  const pick = random(7)
  const needs = []
  const shared = Math.min(3, size)
  for (let i = 0; i < size; i++) {
    const part = i % 10
    const block = Math.floor(i / 10)
    if (i < shared) needs.push([])
    else if (part === 0) needs.push([])
    // The one ten numbers before, up to 50 in a row.
    else if (part === 1) needs.push(block % 50 === 0 ? [] : [i - 10])
    else if (part === 2) needs.push([])
    else if (part === 3 || part === 4) needs.push([i - part + 2])
    else if (part === 5) needs.push([i - 2, i - 1])
    else {
      const own = new Set([pick(shared)])
      for (let k = 0; k < 3; k++) own.add(pick(i))
      needs.push([...own].filter((to) => to !== i).sort((a, b) => a - b))
    }
  }
  return needs
}

const nameOf = (i) => `p${String(i).padStart(5, '0')}`
const isApp = (i) => i % 20 === 19
const folderOf = (i) => `${isApp(i) ? 'apps' : 'packages'}/${nameOf(i)}`

/** Where some projects are that a benchmark edits: one that nearly everybody needs, and one in the middle. */
export const placesIn = (size) => ({ shared: folderOf(0), middle: folderOf(Math.floor(size / 2)) })

export function makeWorkspace(root, size, files = 8) {
  const needs = needsOf(size)
  const write = (file, text) => { const place = path.join(root, file); fs.mkdirSync(path.dirname(place), { recursive: true }); fs.writeFileSync(place, text) }
  const json = (file, value) => write(file, JSON.stringify(value, null, 2) + '\n')
  json('package.json', { name: 'fixture', private: true, packageManager: 'pnpm@12.30.1', workspaces: ['apps/*', 'packages/*'] })
  write('pnpm-workspace.yaml', 'packages:\n  - apps/*\n  - packages/*\n')
  write('.gitignore', 'node_modules\ndist\n.turbo\n.nx\n.moon/cache\n')
  json('nx.json', {
    namedInputs: { default: ['{projectRoot}/**/*'], production: ['default', '!{projectRoot}/**/*.test.ts'] },
    targetDefaults: {
      build: { dependsOn: ['^build'], inputs: ['production', '^production'], outputs: ['{projectRoot}/dist'], cache: true },
      test: { inputs: ['default', '^production'], cache: true }, lint: { cache: true },
    },
    analytics: false,
  })
  json('turbo.json', {
    tasks: {
      build: { dependsOn: ['^build'], inputs: ['$TURBO_DEFAULT$', '!**/*.test.ts'], outputs: ['dist/**'] },
      test: { dependsOn: [] }, lint: {}, dev: { cache: false, persistent: true },
    },
  })
  write('.moon/workspace.yml', 'projects:\n  - apps/*\n  - packages/*\nvcs:\n  defaultBranch: main\n')
  write('.moon/tasks/all.yml', "tasks:\n  build:\n    command: sh build.sh\n    deps: ['^:build']\n    inputs: ['src/**/*', '!src/**/*.test.ts', 'package.json']\n    outputs: ['dist']\n  test:\n    command: sh -c true\n")
  json('tsconfig.base.json', { compilerOptions: { module: 'esnext', moduleResolution: 'bundler', strict: true } })

  let lock = "lockfileVersion: '9.0'\n\nsettings:\n  autoInstallPeers: true\n  excludeLinksFromLockfile: false\n\nimporters:\n\n  .: {}\n"
  const order = needs.map((_, i) => i).sort((a, b) => (folderOf(a) < folderOf(b) ? -1 : 1))
  for (const i of order) {
    lock += `\n  ${folderOf(i)}:${needs[i].length ? '' : ' {}'}\n`
    if (needs[i].length) lock += '    dependencies:\n'
    for (const to of [...needs[i]].sort((a, b) => a - b)) lock += `      '@fixture/${nameOf(to)}':\n        specifier: workspace:*\n        version: link:${path.posix.relative(folderOf(i), folderOf(to))}\n`
  }
  write('pnpm-lock.yaml', lock)

  for (let i = 0; i < size; i++) {
    const at = folderOf(i)
    const makes = i % 40 === 7
    json(`${at}/package.json`, {
      name: `@fixture/${nameOf(i)}`, version: '1.0.0', private: true, main: 'src/index.ts',
      scripts: { build: 'sh build.sh', test: 'sh -c true', lint: 'sh -c true', ...(isApp(i) ? { dev: 'sleep 1000' } : {}) },
      dependencies: Object.fromEntries(needs[i].map((to) => [`@fixture/${nameOf(to)}`, 'workspace:*'])),
    })
    // moon only sees what a package.json needs with a plugin that it loads from the internet.
    write(`${at}/moon.yml`, needs[i].length ? `dependsOn: [${needs[i].map((to) => `'${nameOf(to)}'`).join(', ')}]\n` : 'dependsOn: []\n')
    json(`${at}/tsconfig.json`, { extends: '../../tsconfig.base.json', include: ['src'] })
    write(`${at}/build.sh`, `${makes ? 'mkdir -p src/made && echo "export const made = 1" > src/made/number.ts\n' : ''}mkdir -p dist && cat src/*.ts > dist/index.js\n`)
    const sources = Math.max(2, files - 4)
    for (let k = 1; k < sources; k++) {
      const own = needs[i].filter((_, n) => n % (sources - 1) === k - 1)
      write(`${at}/src/part${k}.ts`, own.map((to) => `import { value as v${to} } from '@fixture/${nameOf(to)}'\n`).join('')
        + `\n/** Part ${k} of ${nameOf(i)}. */\nexport function part${k}(count: number): number {\n  const all = [${own.map((to) => `v${to}`).join(', ')}] as number[]\n  return all.reduce((sum, one) => sum + one, count * ${k + 1})\n}\n`)
    }
    write(`${at}/src/index.ts`, Array.from({ length: sources - 1 }, (_, k) => `import { part${k + 1} } from './part${k + 1}'\n`).join('')
      + `\nexport const value: number = ${Array.from({ length: sources - 1 }, (_, k) => `part${k + 1}(${i})`).join(' + ')}\n`)
    write(`${at}/src/index.test.ts`, `import { value } from './index'\n\nif (value < 0) throw new Error('${nameOf(i)}')\n`)
    write(`${at}/README.md`, `# ${nameOf(i)}\n`)
    // `made` is written by the build, so nobody would find it in a fresh checkout.
    if (makes) write(`${at}/.gitignore`, 'src/made\n')
  }
  const git = (...words) => execFileSync('git', ['-c', 'user.name=fixture', '-c', 'user.email=fixture@localhost', '-c', 'core.hooksPath=/dev/null', '-c', 'commit.gpgsign=false', '-c', 'gc.auto=0', '-c', 'maintenance.auto=false', ...words], { cwd: root, stdio: ['ignore', 'pipe', 'inherit'] }).toString()
  git('init', '-q', '-b', 'main')
  git('add', '-A')
  git('commit', '-q', '-m', 'All projects')
  const middle = folderOf(Math.floor(size / 2))
  fs.appendFileSync(path.join(root, middle, 'src/part1.ts'), 'export const more = 1\n')
  git('commit', '-q', '-a', '-m', 'Edit one in the middle')
  return { projects: size, edges: needs.reduce((sum, own) => sum + own.length, 0) }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [folder, size] = [path.resolve(process.argv[2]), Number(process.argv[3])]
  if (fs.existsSync(folder)) throw new Error(`${folder} is there already`)
  const files = process.argv.includes('--files') ? Number(process.argv[process.argv.indexOf('--files') + 1]) : 8
  console.log(JSON.stringify(makeWorkspace(folder, size, files)))
}
