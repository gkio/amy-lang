// What a config of Vite says, without Vite: finds the file, runs it, and fills in what it does not say.
import { existsSync, readFileSync, realpathSync, statSync } from 'node:fs'
import * as nodeModule from 'node:module'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const NAMES = ['js', 'mjs', 'ts', 'cjs', 'mts', 'cts'].map((end) => 'vite.config.' + end)
export const ASSETS = /\.(?:apng|bmp|png|jpe?g|jfif|pjpeg|pjp|gif|svg|ico|webp|avif|cur|jxl|mp4|webm|ogg|mp3|wav|flac|aac|opus|mov|m4a|vtt|woff2?|eot|ttf|otf|webmanifest|pdf|txt)(?:\?.*)?$/i

export const normalizePath = (file) => path.posix.normalize(process.platform === 'win32' ? file.replace(/\\/g, '/') : file)
const isObject = (value) => Object.prototype.toString.call(value) === '[object Object]'
export const list = (value) => value === undefined || value === null ? [] : Array.isArray(value) ? value : [value]

// ---- what `import … from 'vite'` gives a config, so that nobody has to load all of Vite for it ----

export const defineConfig = (config) => config

export function mergeConfig(defaults, overrides, isRoot = true) {
  if (typeof defaults === 'function' || typeof overrides === 'function') throw new Error('Cannot merge config in form of callback')
  return merged(defaults, overrides, isRoot ? '' : '.')
}
function merged(defaults, overrides, at) {
  const all = { ...defaults }
  for (const key in overrides) {
    const value = overrides[key]
    if (value === undefined || value === null) continue
    const old = all[key]
    if (old === undefined || old === null) { all[key] = value; continue }
    if (key === 'alias' && (at === 'resolve' || at === '')) { all[key] = mergeAlias(old, value); continue }
    if (key === 'assetsInclude' && at === '') { all[key] = [].concat(old, value); continue }
    if (key === 'noExternal' && (old === true || value === true)) { all[key] = true; continue }
    if (at === 'server' && key === 'hmr' && typeof value === 'boolean') { all[key] = value; continue }
    if (key === 'plugins' && at === 'worker') { all[key] = () => [...list(old()), ...list(value())]; continue }
    if (key === 'allowedHosts' && at === 'server' && (old === true || value === true)) { all[key] = true; continue }
    if (Array.isArray(old) || Array.isArray(value)) { all[key] = [...list(old), ...list(value)]; continue }
    all[key] = isObject(old) && isObject(value) ? merged(old, value, at ? at + '.' + key : key) : value
  }
  return all
}
export const aliases = (value) => Array.isArray(value) ? value.flat().filter(Boolean) : Object.entries(value ?? {}).map(([find, replacement]) => ({ find, replacement }))
export function mergeAlias(a, b) {
  if (!a) return b
  if (!b) return a
  return isObject(a) && isObject(b) ? { ...a, ...b } : [...aliases(b), ...aliases(a)]
}

/* As dotenv and dotenv-expand do it. */
const LINE = /^\s*(?:export\s+)?([\w.-]+)(?:\s*=\s*?|:\s+?)(\s*'(?:\\'|[^'])*'|\s*"(?:\\"|[^"])*"|\s*`(?:\\`|[^`])*`|[^#\r\n]+)?\s*(?:#.*)?$/gm
export const envFiles = []
export function loadEnv(mode, folder, prefixes = 'VITE_') {
  if (mode === 'local') throw new Error('"local" cannot be used as a mode name because it conflicts with the .local postfix for .env files.')
  const own = list(prefixes)
  const parsed = {}
  if (folder !== false) for (const name of ['.env', '.env.local', `.env.${mode}`, `.env.${mode}.local`]) {
    const file = path.join(folder, name)
    envFiles.push(file)
    if (!existsSync(file) || !statSync(file).isFile()) continue
    for (const [, key, raw = ''] of readFileSync(file, 'utf8').replace(/\r\n?/g, '\n').matchAll(LINE)) {
      let value = raw.trim()
      const quote = value[0]
      value = value.replace(/^(['"`])([\s\S]*)\1$/gm, '$2')
      if (quote === '"') value = value.replace(/\\n/g, '\n').replace(/\\r/g, '\r')
      parsed[key] = value
    }
  }
  if (parsed.NODE_ENV && process.env.VITE_USER_NODE_ENV === undefined) process.env.VITE_USER_NODE_ENV = parsed.NODE_ENV
  const filled = {}
  const fill = (text, seen) => text.replace(/(\\)?\$(?:\{([\w.]+)(?::?-((?:[^{}]|\{[^{}]*\})*))?\}|([\w.]+))/g, (all, escaped, long, other, short) => {
    if (escaped) return all.slice(1)
    const name = long ?? short
    const value = seen.includes(name) ? undefined : process.env[name] ?? (name in parsed ? fill(parsed[name], [...seen, name]) : undefined)
    return value || (other !== undefined ? fill(other, seen) : value ?? '')
  })
  for (const key of Object.keys(parsed)) filled[key] = fill(parsed[key], [key])
  const env = {}
  for (const [key, value] of Object.entries(filled)) if (own.some((prefix) => key.startsWith(prefix))) env[key] = value
  for (const key in process.env) if (own.some((prefix) => key.startsWith(prefix))) env[key] = process.env[key]
  return env
}

const LEVELS = { silent: 0, error: 1, warn: 2, info: 3 }
export function createLogger(level = 'info', options = {}) {
  if (options.customLogger) return options.customLogger
  const told = new Set()
  const say = (type, text) => { if (LEVELS[logger.level ?? level] >= LEVELS[type]) (type === 'info' ? console.log : console.error)(options.prefix && type !== 'info' ? options.prefix + ' ' + text : text) }
  const logger = {
    level, hasWarned: false,
    info: (text) => say('info', text),
    warn: (text) => { logger.hasWarned = true; say('warn', text) },
    warnOnce: (text) => { if (!told.has(text)) { told.add(text); logger.warn(text) } },
    error: (text) => { logger.hasWarned = true; say('error', text) },
    clearScreen() {},
    hasErrorLogged: () => false,
  }
  return logger
}

/** A glob as a regular expression, with the rules of picomatch that filters use. */
/* Whether a file must not leave this computer. */
function denied(globs) {
  const all = list(globs).map((one) => new RegExp(globRegExp(one.includes('/') ? one : `**/${one}`).source, 'i'))
  return (file) => all.some((one) => one.test(file))
}

export function globRegExp(glob) {
  let out = ''
  let depth = 0
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i]
    if (c === '*') {
      if (glob[i + 1] === '*') {
        while (glob[i + 1] === '*') i++
        if (glob[i + 1] === '/' && (i < 2 || glob[i - 2] === '/' || glob[i - 2] === undefined)) { i++; out += '(?:[^/]*/)*?' } else out += '.*?'
      } else out += '[^/]*?'
    } else if (c === '?') out += '[^/]'
    else if (c === '{') { depth++; out += '(?:' } else if (c === '}' && depth) { depth--; out += ')' } else if (c === ',' && depth) out += '|'
    else if (c === '[') {
      const end = glob.indexOf(']', i + 2)
      if (end < 0) out += '\\['
      else { out += '[' + glob.slice(i + 1, end).replace(/^!/, '^') + ']'; i = end }
    } else if (c === '(' && /[@+*?!]/.test(glob[i - 1] ?? '')) out += '('
    else if ('@+!'.includes(c) && glob[i + 1] === '(') {
      const end = glob.indexOf(')', i)
      const inside = globRegExp(glob.slice(i + 2, end).replace(/\|/g, ',').replace(/^(.*)$/, '{$1}')).source.slice(1, -1)
      out += c === '!' ? '(?!' + inside + ')[^/]*?' : inside + (c === '+' ? '+' : '')
      i = end
    } else out += c.replace(/[\\^$.|+()[\]{}/]/, '\\$&')
  }
  return new RegExp('^' + out + '$')
}

/** One pattern of a filter. Texts count from `root`, unless they start with `*` or are a whole path. */
export function patternOf(one, root) {
  if (one instanceof RegExp) return one
  const glob = normalizePath(root === false || path.isAbsolute(one) || one.startsWith('**') ? one : path.posix.join(normalizePath(path.resolve(root ?? '')).replace(/[-^$*+?.()|[\]{}]/g, '\\$&'), one))
  const made = globRegExp(glob.replace(/\\([-^$*+?.()|[\]{}])/g, (_, c) => '\u0001' + c.charCodeAt(0) + ';'))
  return new RegExp(made.source.replace(/\u0001(\d+);/g, (_, code) => '\\' + String.fromCharCode(code)))
}
export const createFilter = (include, exclude, options) => {
  const ins = list(include).map((one) => patternOf(one, options?.resolve))
  const outs = list(exclude).map((one) => patternOf(one, options?.resolve))
  const hits = (one, id) => { one.lastIndex = 0; return one.test(id) }
  return (id) => {
    if (typeof id !== 'string' || id.includes('\0')) return false
    const own = normalizePath(id)
    return !outs.some((one) => hits(one, own)) && (ins.length === 0 || ins.some((one) => hits(one, own)))
  }
}

export function searchForWorkspaceRoot(current, root = current) {
  for (let at = current; ; at = path.dirname(at)) {
    if (['pnpm-workspace.yaml', 'lerna.json'].some((name) => existsSync(path.join(at, name)))) return at
    try { if (JSON.parse(readFileSync(path.join(at, 'package.json'), 'utf8')).workspaces) return at } catch {}
    if (path.dirname(at) === at) return root
  }
}

const shim = { defineConfig, mergeConfig, mergeAlias, loadEnv, normalizePath, createLogger, createFilter, searchForWorkspaceRoot }
globalThis.__amybuildVite = shim

// ---- running the file ----

/** Files that the config is made of: if one changes, it means something else. */
/* Whether the config would say the same again as long as `sources` and the names of `asked` stay as they are. */
export const steady = { is: true }
export const asked = new Set()
/* These differ in every window of a terminal, and mean nothing for a page. */
const FLEETING = /^(?:_|SHLVL|PWD|OLDPWD|TERM.*|COLORTERM|FORCE_COLOR|NO_COLOR|COLUMNS|LINES|WINDOWID|SSH_.*|TMUX.*|ITERM.*|.*SESSION.*|CLAUDE.*|VSCODE.*|npm_(?!package_|lifecycle_).*|NODE_COMPILE_CACHE|__CF.*|XPC_.*|LaunchInstanceID|SECURITYSESSIONID)$/
export function watchEnv() {
  const real = process.env
  /* `{...process.env}` asks for each name right after all of them. Only then it does not matter if it is one of those. */
  let spread = []
  const note = (name) => {
    if (typeof name !== 'string') return
    const isSpread = spread[0] === name
    if (isSpread) spread.shift()
    if (!isSpread || !FLEETING.test(name)) asked.add(name)
  }
  process.env = new Proxy(real, {
    get: (all, name) => { note(name); return all[name] },
    has: (all, name) => { note(name); return name in all },
    ownKeys: (all) => { const names = Reflect.ownKeys(all); spread = [...names]; return names },
  })
  return () => { process.env = real }
}
const WATCHED = ['fs', 'fs/promises', 'child_process', 'http', 'https', 'net', 'dns', 'worker_threads']
const READS = new Set(['readFileSync', 'readFile', 'existsSync', 'statSync', 'lstatSync', 'stat', 'readdirSync', 'readdir', 'realpathSync', 'accessSync', 'access'])
globalThis.__amybuildWatched = (name) => {
  const real = process.getBuiltinModule('node:' + name)
  return new Proxy(real, { get(all, key) {
    const value = all[key]
    if (typeof value !== 'function') return value
    return function (...given) {
      if (name.startsWith('fs') && READS.has(key) && (typeof given[0] === 'string' || given[0] instanceof URL)) sources.add(given[0] instanceof URL ? fileURLToPath(given[0]) : path.resolve(given[0]))
      else steady.is = false
      return new.target ? new value(...given) : value.apply(all, given)
    }
  } })
}

export const sources = new Set()

function hook(root) {
  if (!nodeModule.registerHooks) return
  const isOwn = (url) => url?.startsWith('file:') && !url.includes('/node_modules/')
  nodeModule.registerHooks({
    resolve(spec, context, next) {
      /* What a config reads by itself belongs to what it follows from. */
      const plain = spec.replace(/^node:/, '')
      if (isOwn(context.parentURL) && WATCHED.includes(plain)) return { url: `amybuild:watched/${plain}`, format: 'module', shortCircuit: true }
      if (isOwn(context.parentURL) && /^[@\w]/.test(spec) && !spec.includes(':')) {
        const found = (() => { try { return next(spec, context).url } catch { return '' } })()
        const at = found.lastIndexOf('/node_modules/')
        if (at >= 0) sources.add(fileURLToPath(found.slice(0, at)) + '/node_modules/' + decodeURIComponent(found.slice(at + 14)).split('/').slice(0, found[at + 14] === '@' ? 2 : 1).join('/') + '/package.json')
      }
      if (spec === 'vite' && isOwn(context.parentURL)) {
        const text = readFileSync(fileURLToPath(context.parentURL), 'utf8')
        const names = [...text.matchAll(/import\s+(type\s+)?([^'";]*?)\s*from\s*['"]vite['"]/g)].filter((one) => !one[1]).map((one) => one[2])
        const known = names.every((one) => /^\{[^}]*\}$/.test(one) && one.slice(1, -1).split(',').map((name) => name.trim()).filter((name) => name && !name.startsWith('type ')).every((name) => name.split(/\s+as\s+/)[0] in shim))
        let installed = true
        if (!known || !/import\s*\(\s*['"]vite|require\(/.test(text)) try { next(spec, context) } catch { installed = false }
        if (known || !installed) return { url: 'amybuild:vite', format: 'module', shortCircuit: true }
      }
      try { return next(spec, context) } catch (error) {
        /* Without an ending, or with that of what it will be. */
        if (!/^\.{0,2}\//.test(spec) || !isOwn(context.parentURL)) throw error
        const base = fileURLToPath(new URL(spec, context.parentURL))
        const tries = [base.replace(/\.([cm]?)js$/, '.$1ts'), ...['.ts', '.mts', '.js', '.mjs', '.cts', '.cjs', '.tsx', '.json', '/index.ts', '/index.js', '/index.mjs'].map((end) => base + end)]
        const found = tries.find((file) => file !== base && existsSync(file))
        if (!found) throw error
        return next(pathToFileURL(found).href, context)
      }
    },
    load(url, context, next) {
      if (url.startsWith('amybuild:watched/')) {
        const name = url.slice(17)
        const names = Object.keys(process.getBuiltinModule('node:' + name)).filter((one) => /^[a-zA-Z_$][\w$]*$/.test(one) && one !== 'default')
        return { format: 'module', shortCircuit: true, source: `const all = globalThis.__amybuildWatched('${name}'); export default all; export const { ${names} } = all` }
      }
      if (url === 'amybuild:vite') return { format: 'module', shortCircuit: true, source: `export const { ${Object.keys(shim)} } = globalThis.__amybuildVite` }
      if (isOwn(url)) sources.add(fileURLToPath(url))
      const given = next(url, context)
      if (!isOwn(url) || given.source == null || !given.format?.startsWith('module')) return given
      const text = String(given.source)
      if (/Date\.now|new Date|[^.\w]Date\(|Math\.random|randomUUID|[^.\w]fetch\(|performance\.now/.test(text)) steady.is = false
      if (!/\b__(?:dir|file)name\b/.test(text) || /(?:const|let|var)\s+__(?:dir|file)name\b/.test(text)) return given
      return { ...given, source: 'const __dirname = import.meta.dirname, __filename = import.meta.filename;' + text }
    },
  })
}

/* If one of these comes, it may be the config from then on. */
export const candidates = (root) => NAMES.map((name) => path.join(root, name))

/** The config that somebody wrote, or an empty one. */
export async function readConfig(root, given, env) {
  hook(root)
  let file
  if (given) file = path.resolve(root, given)
  else if (given !== false) file = NAMES.map((name) => path.join(root, name)).find((one) => existsSync(one))
  if (!file) return { config: {}, file: undefined }
  const made = await import(pathToFileURL(file).href)
  let config = made.default ?? made
  if (config?.__esModule && config.default) config = config.default
  config = await (typeof config === 'function' ? config(env) : config)
  if (!isObject(config)) throw new Error('config must export or return an object.')
  return { config, file }
}

export async function flat(plugins) {
  let all = plugins
  do all = (await Promise.all(all)).flat(Infinity)
  while (all.some((one) => one?.then))
  return all
}

const compat = (own) => {
  const both = { ...own.rollupOptions, ...own.rolldownOptions }
  delete own.rollupOptions
  delete own.rolldownOptions
  Object.defineProperty(own, 'rollupOptions', { get: () => own.rolldownOptions, set: (value) => { own.rolldownOptions = value }, configurable: true, enumerable: true })
  own.rolldownOptions = both
}

/** All that a plugin may ask of a finished config. */
export function resolved({ config, file, root, command, mode, isPreview, plugins, inline }) {
  const isProduction = process.env.NODE_ENV === 'production'
  const isBuild = command === 'build'
  const logger = createLogger(config.logLevel, { customLogger: config.customLogger })
  const rawBase = config.base === '' || config.base === './' ? (isBuild && !config.build?.ssr ? './' : '/') : baseOf(config.base ?? '/')
  const base = rawBase.endsWith('/') ? rawBase : rawBase + '/'
  const envDir = config.envDir === false ? false : normalizePath(path.resolve(root, config.envDir ?? '.'))
  const conditions = ['module', 'browser', 'development|production']
  const extensions = ['.mjs', '.js', '.mts', '.ts', '.jsx', '.tsx', '.json']
  const resolve = { mainFields: ['browser', 'module', 'jsnext:main', 'jsnext'], conditions, externalConditions: ['node', 'module-sync'], extensions, dedupe: [], noExternal: [], external: [], preserveSymlinks: false, tsconfigPaths: false, ...config.resolve, alias: aliases(config.resolve?.alias) }
  const build = {
    target: ['chrome111', 'edge111', 'firefox114', 'safari16.4', 'ios16.4'], polyfillModulePreload: true, modulePreload: { polyfill: true }, outDir: 'dist', assetsDir: 'assets', assetsInlineLimit: 4096,
    sourcemap: false, terserOptions: {}, rolldownOptions: {}, commonjsOptions: { include: [/node_modules/], extensions: ['.js', '.cjs'] }, dynamicImportVarsOptions: { warnOnError: true, exclude: [/node_modules/] },
    write: true, emptyOutDir: null, copyPublicDir: true, manifest: false, lib: false, ssr: false, ssrManifest: false, ssrEmitAssets: false, emitAssets: true, reportCompressedSize: true, chunkSizeWarningLimit: 500, watch: null,
    cssCodeSplit: true, minify: 'oxc', license: false, ...config.build,
  }
  build.cssTarget ??= build.target
  build.cssMinify ??= 'lightningcss'
  compat(build)
  const server = {
    port: 5173, strictPort: false, host: undefined, allowedHosts: [], https: undefined, open: false, proxy: undefined, cors: { origin: /^https?:\/\/(?:(?:[^:]+\.)?localhost|127\.0\.0\.1|\[::1\])(?::\d+)?$/ }, headers: {}, warmup: { clientFiles: [], ssrFiles: [] },
    middlewareMode: false, hmr: {}, ws: {}, preTransformRequests: true, sourcemapIgnoreList: (one) => one.includes('node_modules'), perEnvironmentStartEndDuringDev: false, ...config.server,
    fs: { strict: true, allow: [searchForWorkspaceRoot(root)], deny: ['.env', '.env.*', '*.{crt,pem}', '**/.git/**'], ...config.server?.fs },
  }
  const preview = { port: 4173, strictPort: server.strictPort, host: server.host, allowedHosts: server.allowedHosts, https: server.https, open: server.open, proxy: server.proxy, cors: server.cors, headers: server.headers, ...config.preview }
  const env = { ...loadEnv(mode, envDir, config.envPrefix ?? 'VITE_'), BASE_URL: rawBase, MODE: mode, DEV: !isProduction, PROD: isProduction }
  const isAsset = config.assetsInclude ? createFilter(config.assetsInclude) : () => false
  const optimizeDeps = { include: [], exclude: [], needsInterop: [], extensions: [], holdUntilCrawlEnd: true, force: false, ...config.optimizeDeps, rolldownOptions: {}, esbuildOptions: { ...config.optimizeDeps?.esbuildOptions } }
  const worker = { format: 'iife', plugins: () => [], ...config.worker, rollupOptions: {}, rolldownOptions: {} }
  const css = { transformer: 'postcss', preprocessorMaxWorkers: true, devSourcemap: false, ...config.css }
  const all = {
    ...config, configFile: file && normalizePath(file), configFileDependencies: [...sources], inlineConfig: inline, root: normalizePath(root), base, rawBase, decodedBase: decodeURI(base),
    publicDir: config.publicDir === false || config.publicDir === '' ? '' : normalizePath(path.resolve(root, config.publicDir ?? 'public')), cacheDir: normalizePath(path.resolve(root, config.cacheDir ?? 'node_modules/.vite')),
    command, mode, isWorker: false, mainConfig: null, bundleChain: [], isProduction, plugins, css, json: { namedExports: true, stringify: 'auto', ...config.json },
    esbuild: config.esbuild === false ? false : { jsxDev: !isProduction, charset: 'utf8', legalComments: 'none', ...config.esbuild },
    oxc: config.oxc === false ? false : { ...config.oxc, jsx: typeof config.oxc?.jsx === 'string' ? config.oxc.jsx : { development: !isProduction, ...config.oxc?.jsx } },
    server, build, builder: {}, safeModulePaths: Object.assign(new Set(), { addId() {} }), fsDenyGlob: denied(server.fs?.deny),  preview, envDir, env, define: { ...config.define }, assetsInclude: (one) => ASSETS.test(one) || isAsset(one), rawAssetsInclude: list(config.assetsInclude), logger, packageCache: new Map(), worker,
    appType: config.appType ?? 'spa', experimental: { importGlobRestoreExtension: false, hmrPartialAccept: false, bundledDev: false, ...config.experimental }, future: config.future ?? {}, legacy: config.legacy ?? {},
    ssr: { target: 'node', optimizeDeps, external: [], noExternal: [], resolve, ...config.ssr }, optimizeDeps, resolve, dev: { warmup: [], sourcemap: { js: true }, ...config.dev }, devtools: false, html: { cspNonce: undefined, ...config.html },
    envPrefix: config.envPrefix ?? 'VITE_', webSocketToken: 'amybuild', safeModulePaths: new Set(), isPreview,
    getSortedPlugins: (name) => sorted(plugins, name), getSortedPluginHooks: (name) => sorted(plugins, name).map((one) => handlerOf(one[name])),
  }
  const environment = (name) => ({ consumer: name === 'client' ? 'client' : 'server', define: all.define, resolve, optimizeDeps, dev: all.dev, build, isBundled: isBuild, keepProcessEnv: name !== 'client', plugins })
  all.environments = { client: environment('client'), ssr: environment('ssr') }
  return all
}
function baseOf(base) {
  if (base.startsWith('.')) throw new Error(`invalid "base" option: "${base}". The value can only be an absolute URL, "./", or an empty string.`)
  const own = /^(?:https?:)?\/\//.test(base) ? new URL(base, 'http://a.a').pathname : base
  return own.startsWith('/') ? own : '/' + own
}

export const handlerOf = (hook) => typeof hook === 'object' && hook !== null && 'handler' in hook ? hook.handler : hook
/** The plugins that have a hook, in the order in which it is called. */
export function sorted(plugins, name) {
  const order = { pre: [], normal: [], post: [] }
  for (const plugin of plugins) if (plugin[name]) order[typeof plugin[name] === 'object' && plugin[name].order || 'normal'].push(plugin)
  return [...order.pre, ...order.normal, ...order.post]
}

export function realRoot(folder) {
  try { return realpathSync(folder) } catch { return folder }
}
