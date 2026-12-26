// The part of AmyBuild that is JavaScript: it runs the config and the plugins of a project. AmyBuild starts it only if there is
// something to run, and asks over sockets that both have since the start, so nobody else can.
//
// A message is `number op size size …\n` and then the parts with these sizes. An answer has the number of its question, and `ok`
// or `error`. The numbers of what this side asks are below zero.
import { existsSync, readFileSync, writeFileSync, statSync } from 'node:fs'
import http from 'node:http'
import https from 'node:https'
import net from 'node:net'
import path from 'node:path'
import tls from 'node:tls'
import { createRequire } from 'node:module'
import { pathToFileURL } from 'node:url'
import * as own from './config.mjs'

const { list, handlerOf, sorted, normalizePath } = own
const [folder, command, givenMode, givenConfig, isPreviewText, givenText] = process.argv.slice(2)
/* What the command line says wins over the config. */
const flags = JSON.parse(givenText || '{}', (_, value) => value ?? undefined)
const isPreview = isPreviewText === '1'
const isBuild = command === 'build'
const root = own.realRoot(path.resolve(folder))
process.chdir(folder)

// ---- messages ----

const socket = new net.Socket({ fd: 3, readable: true, writable: true })
/* AmyBuild is gone, or needs nothing more. */
socket.on('error', () => process.exit(0))
socket.on('close', () => process.exit(0))
let parts = [], size = 0, needed, op, id, sizes, start_
socket.on('data', (data) => {
  parts.push(data)
  size += data.length
  while (size > 0) {
    /* A large one comes in many parts, which are only put together once. */
    if (needed > size) return
    const all = parts.length === 1 ? parts[0] : Buffer.concat(parts, size)
    parts = [all]
    if (needed === undefined) {
      const end = all.indexOf(10)
      if (end < 0) return
      const words = all.toString('latin1', 0, end).split(' ')
      id = Number(words[0])
      op = words[1]
      sizes = words.slice(2).map(Number)
      start_ = end + 1
      needed = sizes.reduce((a, b) => a + b, start_)
      if (needed > size) return
    }
    let at = start_
    const texts = sizes.map((one) => op === 'bundle' && at > start_ ? all.subarray(at, at += one) : all.toString('utf8', at, at += one))
    const rest = all.subarray(needed)
    parts = rest.length ? [rest] : []
    size = rest.length
    needed = undefined
    if (id < 0) { asked.get(id)?.(texts); asked.delete(id) } else reply(id, op, texts)
  }
})
/* All that is ready in one turn goes out at once. */
let outgoing = []
function send(id, op, texts) {
  const bodies = texts.map((one) => typeof one === 'string' ? Buffer.from(one) : one ?? Buffer.alloc(0))
  if (outgoing.length === 0) setImmediate(() => { socket.write(Buffer.concat(outgoing)); outgoing = [] })
  outgoing.push(Buffer.from(`${id} ${op}${bodies.map((one) => ' ' + one.length).join('')}\n`), ...bodies)
}
const asked = new Map()
let last = 0
/* What this side wants to know. */
const askBack = (op, ...texts) => new Promise((done) => { asked.set(--last, done); send(last, op, texts) })

function described(error) {
  if (!(error instanceof Error) && typeof error !== 'object') return String(error)
  const where = error.loc ? `${error.loc.file ?? error.id ?? ''}:${error.loc.line}:${error.loc.column}: ` : error.id ? `${error.id}: ` : ''
  const who = error.plugin ? `[plugin ${error.plugin}] ` : ''
  const trace = error.frame ? `\n${error.frame}` : error.loc ? '' : `\n${String(error.stack ?? '').split('\n').filter((line) => /^\s+at /.test(line) && !line.includes('/host.mjs') && !line.includes('node:internal')).slice(0, 4).join('\n')}`
  return `${who}${where}${error.message ?? error}${trace}`.trimEnd()
}

// ---- the config ----

const mode = givenMode || (isBuild ? 'production' : 'development')
process.env.NODE_ENV ??= isBuild ? 'production' : 'development'

/* What AmyBuild does itself. The rest of these plugins is not needed either. */
const NATIVE = [/^vite:react-(?!babel|compiler)/, /^vite:react:/, /^@vitejs\/plugin-react\/preamble$/, /^vite:react-swc/, /^vite-tsconfig-paths$/, /^vite-plugin-tsconfig-paths$/, /^msw$/, /^vite:preact-jsx$/]
/* What plugins without a filter look at, to not send them all others. By name, since nothing else says it. */
const LOOKS = {
  'vite:minify-html': { generateBundle: [/\.html$/] },
  'vite-plugin-svgr': { load: [/\.svg/] },
  'vite:mdx': { transform: [/\.mdx?/] }, '@mdx-js/rollup': { transform: [/\.mdx?/] }, '@mdx-js/esbuild': {},
  'vite-plugin-solid': { transform: [/\.[mc]?[tj]sx/] },
  'vite-plugin-glsl': { transform: [/\.(?:glsl|wgsl|vert|frag|vs|fs)/] },
}

/* These say the same to the same question, whatever was asked before. */
const PURE = command === 'build' ? /^(?:vite-plugin-svgr|vite:html|vite:minify-html|vite:vue|solid|vite-plugin-solid|vite:react-babel)$/ : /^(?:vite-plugin-svgr|vite:html|vite:minify-html)$/
/* Without other pages than `index.html` this one has nothing to move or to lead elsewhere. */
const isIdle = (plugin, name) => plugin.name === 'vite:html' && (name === 'closeBundle' || name === 'configureServer') && !config.build.rolldownOptions?.input && !config.build.rollupOptions?.input
let config, plugins, settings
async function start() {
  const done = own.watchEnv()
  try { return await startWatched() } finally { done() }
}
async function startWatched() {
  const env = { mode, command, isSsrBuild: isBuild && !!flags.build?.ssr, isPreview }
  const inline = { mode: givenMode || undefined, configFile: givenConfig === '-' ? false : givenConfig || undefined }
  const { ...given_ } = flags
  let { config: given, file } = await own.readConfig(root, givenConfig === '-' ? false : givenConfig || undefined, env)
  env.mode = givenMode || given.mode || mode
  given = own.mergeConfig(own.mergeConfig(given, given_), { ...(givenMode ? { mode: givenMode } : {}), configFile: undefined })
  const rolled = given.build?.rolldownOptions ?? given.build?.rollupOptions ?? {}
  const extra = [rolled.plugins ?? []]
  /* These are functions, so they become a plugin. */
  if (command === 'build' && typeof rolled.external === 'function') extra.push({ name: 'config:external', resolveId: { order: 'pre', handler: (id, importer) => importer && rolled.external(id, importer, false) ? { id, external: true } : null } })
  const parts = Object.fromEntries(['banner', 'footer', 'intro', 'outro'].map((name) => [name, list(rolled.output)[0]?.[name]]).filter(([name, one]) => typeof one === 'function' || one && (name === 'intro' || name === 'outro')))
  if (command === 'build' && Object.keys(parts).length) extra.push({ name: 'config:output', ...parts })
  let all = (await own.flat([given.plugins ?? [], ...extra])).filter((one) => one && (!one.apply || (typeof one.apply === 'function' ? one.apply({ ...given, mode: env.mode }, env) : one.apply === command)))
  all = [...all.filter((one) => one.enforce === 'pre'), ...all.filter((one) => !one.enforce), ...all.filter((one) => one.enforce === 'post')]
  const wantsBabel = all.some((one) => one.name === 'vite:react-babel')
  for (const plugin of sorted(all, 'config')) {
    if (NATIVE.some((one) => one.test(plugin.name ?? ''))) continue
    const more = await handlerOf(plugin.config).call(minimal(plugin), given, env)
    if (more && more !== given) given = own.mergeConfig(given, more)
  }
  const environments = { client: { consumer: 'client', ...given.environments?.client }, ...given.environments }
  for (const plugin of sorted(all, 'configEnvironment')) {
    const more = await handlerOf(plugin.configEnvironment).call(minimal(plugin), 'client', environments.client, { ...env, isSsrTargetWebworker: false })
    if (more) environments.client = own.mergeConfig(environments.client, more)
  }
  for (const key of ['resolve', 'define', 'build']) if (environments.client[key]) given[key] = own.mergeConfig(given[key] ?? {}, environments.client[key], false)
  const place = own.realRoot(path.resolve(root, given.root ?? '.'))
  /* Its refresh is that of AmyBuild. */
  if (wantsBabel) given = { ...given, server: { ...given.server, hmr: false } }
  config = own.resolved({ config: given, file, root: place, command, mode: env.mode, isPreview, plugins: all, inline })
  config.createResolver = (options) => async (id, importer, aliasOnly) => {
    const isStyle = options?.mainFields?.includes('style') || options?.extensions?.includes('.css')
    const [found] = await askBack('resolve', id, importer ?? path.join(place, 'index.html'), aliasOnly ? 'alias' : isStyle ? 'style' : '')
    return found || undefined
  }
  await Promise.all(sorted(all, 'configResolved').map((one) => handlerOf(one.configResolved).call(minimal(one), config)))
  plugins = all.filter((one) => !NATIVE.some((native) => native.test(one.name ?? '')))
  plugins = plugins.filter((one) => one.name !== 'vite:react-babel' || needsBabel(one))
  const kept = []
  for (const plugin of plugins) {
    const applies = plugin.applyToEnvironment ? await plugin.applyToEnvironment(environment) : true
    if (applies === true) kept.push(plugin)
    else if (applies) kept.push(...(await own.flat([applies])).filter(Boolean))
  }
  plugins = kept
  const other = own.resolved({ config: given, file, root: place, command, mode: env.mode, isPreview, plugins, inline })
  config.environments.client.plugins = other.plugins
  settings = settingsOf(config, given)
}
function needsBabel(plugin) {
  /* It says so with its filter: without any plugins of Babel, there is nothing left for it. */
  const text = String(handlerOf(plugin.transform) ?? '')
  return text !== '' && (plugin.api?.reactBabel || /babel/.test(text)) && babelPlugins(given_babel(plugin)) > 0
}
const given_babel = (plugin) => plugin.__babel ?? plugin.api?.babel
const babelPlugins = (options) => (options?.plugins?.length ?? 0) + (options?.presets?.length ?? 0)

const textOf = (value) => typeof value === 'string' ? value : value === undefined ? 'undefined' : JSON.stringify(value)
const regex = (one) => ({ source: one.source, flags: one.flags })

/* How each option of Vite is treated: 1 AmyBuild follows it, 0 it would change nothing here, 2 it would and is told, as is what is not in here. */
const KNOWN = {
  root: 1, base: 1, mode: 1, define: 1, plugins: 1, publicDir: 1, cacheDir: 0, envDir: 1, envPrefix: 1, envFile: 1, appType: 1, logLevel: 1, clearScreen: 0, customLogger: 1, configFile: 1, optimizeDeps: 0, test: 0, input: 1, assetsInclude: 1, legacy: 0, future: 0, dev: 0, devtools: 0,
  environments: 1, builder: 2, html: 0, json: { namedExports: 2, stringify: 0 }, esbuild: { jsx: 0, jsxImportSource: 1, target: 0, drop: 2, legalComments: 2, supported: 0, loader: 2, include: 2, exclude: 2, jsxDev: 0, jsxInject: 1, logOverride: 0, keepNames: 2, tsconfigRaw: 2, pure: 2, charset: 0, minifySyntax: 0, minifyIdentifiers: 0, minifyWhitespace: 0 },
  oxc: { jsx: 1, include: 2, exclude: 2, jsxInject: 1, target: 0, typescript: 2, jsxRefreshInclude: 0, jsxRefreshExclude: 0 },
  resolve: { alias: 1, conditions: 1, mainFields: 1, extensions: 1, dedupe: 1, preserveSymlinks: 1, tsconfigPaths: 0, externalConditions: 2, external: 2, noExternal: 2, builtins: 2 },
  css: { modules: 1, postcss: 1, preprocessorOptions: 1, transformer: 0, lightningcss: { targets: 1, drafts: 0, cssModules: 1, nonStandard: 2, errorRecovery: 0 }, devSourcemap: 2, preprocessorMaxWorkers: 0 },
  server: { port: 1, strictPort: 1, host: 1, allowedHosts: 1, https: 1, open: 1, proxy: 1, cors: 1, headers: 1, warmup: 0, watch: 2, fs: 1, origin: 1, hmr: 1, ws: 0, preTransformRequests: 0, sourcemapIgnoreList: 0, forwardConsole: 2, middlewareMode: 2, perEnvironmentStartEndDuringDev: 0, perEnvironmentWatchChangeDuringDev: 0, hotUpdateEnvironments: 0 },
  preview: { port: 1, strictPort: 1, host: 1, allowedHosts: 1, https: 1, open: 1, proxy: 1, cors: 1, headers: 1 },
  build: {
    target: 1, cssTarget: 1, outDir: 1, assetsDir: 1, assetsInlineLimit: 1, sourcemap: 1, minify: 1, cssMinify: 1, emptyOutDir: 1, copyPublicDir: 1, manifest: 1, license: 1, lib: 1, watch: 1, reportCompressedSize: 0, chunkSizeWarningLimit: 0, modulePreload: 2, polyfillModulePreload: 0,
    commonjsOptions: 0, dynamicImportVarsOptions: 2, terserOptions: 2, write: 1, cssCodeSplit: 1, ssr: 1, ssrManifest: 1, ssrEmitAssets: 2, emitAssets: 2, createEnvironment: 0, chunkImportMap: 2,
    rolldownOptions: { input: 1, external: 1, plugins: 1, treeshake: 2, onwarn: 1, onLog: 1, output: { dir: 1, entryFileNames: 1, chunkFileNames: 1, assetFileNames: 1, banner: 1, footer: 1, format: 1, name: 1, globals: 1, manualChunks: 1, codeSplitting: 1, advancedChunks: 1, inlineDynamicImports: 1, exports: 0, generatedCode: 0, sourcemap: 0, compact: 0, minify: 2, esModule: 0, externalLiveBindings: 0, freeze: 0, strict: 0, hoistTransitiveImports: 0 }, platform: 2, transform: 2, optimization: 2, experimental: 0, checks: 0, resolve: 2, moduleTypes: 2, preserveEntrySignatures: 2, tsconfig: 2, logLevel: 0, context: 2 },
    rollupOptions: { input: 1, external: 1, plugins: 1, treeshake: 2, onwarn: 1, onLog: 1, output: { dir: 1, entryFileNames: 1, chunkFileNames: 1, assetFileNames: 1, banner: 1, footer: 1, format: 1, name: 1, globals: 1, manualChunks: 1, codeSplitting: 1, advancedChunks: 1, inlineDynamicImports: 1, exports: 0, generatedCode: 0, sourcemap: 0, compact: 0, minify: 2, esModule: 0, externalLiveBindings: 0, freeze: 0, strict: 0, hoistTransitiveImports: 0 }, platform: 2, transform: 2, optimization: 2, experimental: 0, checks: 0, resolve: 2, moduleTypes: 2, preserveEntrySignatures: 2, tsconfig: 2, logLevel: 0, context: 2 },
  },
  worker: { format: 0, plugins: 2, rollupOptions: 2, rolldownOptions: 2 }, ssr: { external: 1, noExternal: 1, target: 1, resolve: 2, optimizeDeps: 0 }, experimental: { importGlobRestoreExtension: 2, hmrPartialAccept: 0, renderBuiltUrl: 2, bundledDev: 0 },
}
/* What such a setting is anyway. */
const isUsual = (key, value) => value === (['treeshake', 'modulePreload', 'namedExports'].includes(key)) || value === undefined || value === null || Array.isArray(value) && value.length === 0 || key === 'platform' && value === 'browser' || key === 'preserveEntrySignatures' && value === false
function strangers(given, known, at, out) {
  for (const key of Object.keys(given ?? {})) {
    if (given[key] === undefined) continue
    const one = known[key]
    if (one === undefined || one === 2 && !isUsual(key, given[key])) out.push(at + key)
    else if (typeof one === 'object' && typeof given[key] === 'object' && !Array.isArray(given[key])) strangers(given[key], one, at + key + '.', out)
  }
  return out
}

/* AmyBuild gets all it has to know as one JSON. */
function settingsOf(config, given) {
  const { build, server, preview, css } = config
  const define = {}
  for (const [key, value] of Object.entries(config.define)) define[key] = textOf(value)
  const rollup = build.rolldownOptions ?? {}
  const outputs = list(rollup.output)
  const output = outputs[0] ?? {}
  const input = rollup.input ?? config.input
  const inputs = input === undefined ? [] : typeof input === 'string' ? [['', input]] : Array.isArray(input) ? input.map((one) => ['', one]) : Object.entries(input)
  const lib = build.lib || undefined
  const isServer = isBuild && !!build.ssr
  const rules = (value) => list(value).filter((one) => typeof one === 'string' || one instanceof RegExp).map((one) => typeof one === 'string' ? { source: one, flags: '-' } : regex(one))
  const listen = isPreview ? preview : server
  const warnings = strangers(given, KNOWN, '', []).map((name) => `the setting "${name}" has no effect in AmyBuild`)
  if (outputs.length > 1) warnings.push('of several build.rolldownOptions.output, only the first is written')
  const named = (one) => typeof one === 'string' ? one : typeof one === 'function' ? '=' : ''
  const plain = (one) => typeof one === 'string' ? one : ''
  if (isBuild) {
    if (typeof output.globals === 'function') warnings.push('"output.globals" is a function, which AmyBuild does not call yet')
    if (given.build?.write === false) warnings.push('"build.write" is false, but AmyBuild always writes the files')
    if (build.ssr && config.ssr?.target === 'webworker') warnings.push('"ssr.target" is "webworker", but AmyBuild builds for Node')
    if (output.format && !/^(?:es|esm|module)$/.test(output.format) && !build.lib) warnings.push(`"output.format" is "${output.format}", but AmyBuild writes modules`)
  }
  for (const [name, one] of Object.entries(css.preprocessorOptions ?? {})) if (name === 'scss' && typeof one?.additionalData === 'function') warnings.push('"css.preprocessorOptions.scss.additionalData" is a function, which AmyBuild does not call yet')
  for (const key of ['generateScopedName', 'localsConvention', 'getJSON']) if (typeof css.modules?.[key] === 'function') warnings.push(`"css.modules.${key}" is a function, which AmyBuild does not call yet`)
  const external = list(rollup.external)
  const targets = (value) => value === false ? 'esnext' : list(value).join(',')
  return {
    configFile: config.configFile ?? '', sources: [...new Set([...own.candidates(root), ...own.sources, ...own.envFiles, ...['.env', '.env.local', `.env.${config.mode}`, `.env.${config.mode}.local`].map((name) => path.join(config.root, name)), ...POSTCSS.map((name) => path.join(config.root, name))])], root: config.root, base: config.rawBase, mode: config.mode, isProduction: config.isProduction, publicDir: config.publicDir, envDir: config.envDir === false ? '-' : config.envDir, envPrefix: list(config.envPrefix), define: Object.entries(define).map(([name, value]) => ({ name, value })),
    alias: config.resolve.alias.map(({ find, replacement }) => ({ find: find instanceof RegExp ? regex(find) : { source: find, flags: '-' }, replacement: normalizePath(replacement) })),
    conditions: list(given.resolve?.conditions).filter((one) => one !== 'development|production'), mainFields: list(given.resolve?.mainFields), extensions: list(given.resolve?.extensions), dedupe: config.resolve.dedupe, preserveSymlinks: !!config.resolve.preserveSymlinks,
    port: given[isPreview ? 'preview' : 'server']?.port ?? 0, strictPort: !!listen.strictPort, host: listen.host === true ? '0.0.0.0' : listen.host || '', allowedHosts: listen.allowedHosts === true ? ['*'] : list(listen.allowedHosts), headers: Object.entries(listen.headers ?? {}).map(([name, value]) => `${name}: ${value}`), open: listen.open === true ? '/' : listen.open || '', cors: given.server?.cors !== undefined && given.server.cors !== false, isHttps: !!listen.https, isFront: !!listen.https || isPreview && (Object.keys(listen.proxy ?? {}).length > 0 || plugins.some((one) => one.configurePreviewServer)) || Object.values(listen.proxy ?? {}).some((one) => one.ws || /^wss?:/.test(typeof one === 'string' ? one : String(one.target))),
    proxies: Object.keys(listen.proxy ?? {}).map((key) => key.startsWith('^') ? { source: key, flags: '' } : { source: key, flags: '-' }), overlay: given.server?.hmr?.overlay !== false,
    outDir: build.outDir, assetsDir: build.assetsDir, inlineLimit: typeof build.assetsInlineLimit === 'number' ? build.assetsInlineLimit : 4096, sourcemap: build.sourcemap === true ? 'true' : build.sourcemap || '', minify: isServer ? !!given.build?.minify : build.minify !== false && !lib, cssMinify: build.cssMinify !== false && (build.minify !== false || !!given.build?.cssMinify), emptyOutDir: build.emptyOutDir === null ? '' : String(build.emptyOutDir), copyPublicDir: build.copyPublicDir !== false,
    target: given.build?.target !== undefined ? targets(given.build.target) : '', cssTarget: given.build?.cssTarget !== undefined ? targets(given.build.cssTarget) : '', manifest: build.manifest === true ? '.vite/manifest.json' : build.manifest || '', license: build.license === true ? '.vite/license.md' : build.license?.fileName || '', watch: !!build.watch,
    inputs: inputs.map(([name, file]) => ({ name: name || (/\.html?$/.test(file) ? '' : path.basename(cut(file)).replace(/\.[^.]*$/, '')), file: normalizePath(path.resolve(config.root, file)) })), external: external.filter((one) => typeof one === 'string').map((one) => ({ source: one, flags: '-' })).concat(external.filter((one) => one instanceof RegExp).map(regex)), externalCode: typeof rollup.external === 'function',
    entryNames: named(output.entryFileNames), chunkNames: named(output.chunkFileNames), assetNames: named(output.assetFileNames), banner: plain(output.banner), footer: plain(output.footer), cssCodeSplit: build.cssCodeSplit !== false, manualChunks: !!(output.manualChunks || output.codeSplitting?.groups?.length || output.advancedChunks?.groups?.length), isWhole: output.codeSplitting === false || !!output.inlineDynamicImports, globals: typeof output.globals === 'object' ? Object.entries(output.globals).map(([name, file]) => ({ name, file })) : [],
    isServer, inside: rules(config.ssr?.noExternal), isInside: config.ssr?.noExternal === true, apart: rules(config.ssr?.external), serverList: build.ssrManifest === true ? '.vite/ssr-manifest.json' : build.ssrManifest || '',
    lib: isServer ? serverOf(build, inputs, output) : lib ? libraryOf(lib) : null,
    jsxImportSource: config.oxc?.jsx?.importSource ?? given.esbuild?.jsxImportSource ?? '', jsxRuntime: { transform: 'classic', automatic: 'automatic', preserve: 'preserve', classic: 'classic' }[config.oxc?.jsx?.runtime ?? (typeof config.oxc?.jsx === 'string' ? config.oxc.jsx : given.esbuild?.jsx)] ?? '', jsxFactory: config.oxc?.jsx?.pragma ?? given.esbuild?.jsxFactory ?? '', jsxFragment: config.oxc?.jsx?.pragmaFrag ?? given.esbuild?.jsxFragment ?? '',
    inject: given.oxc?.jsxInject ?? given.esbuild?.jsxInject ?? '',
    scopedName: typeof css.modules?.generateScopedName === 'string' ? css.modules.generateScopedName : '', locals: typeof css.modules?.localsConvention === 'string' ? css.modules.localsConvention : '',
    additionalData: typeof css.preprocessorOptions?.scss?.additionalData === 'string' ? css.preprocessorOptions.scss.additionalData : '', loadPaths: list(css.preprocessorOptions?.scss?.loadPaths ?? css.preprocessorOptions?.scss?.includePaths).map((one) => path.resolve(config.root, one)),
    postcss: !!findPostcss(), hooks: hooksOf(), isSteady: own.steady.is, names: [...own.asked], warnings,
    assetsInclude: list(config.rawAssetsInclude).map((one) => regex(own.patternOf(one, config.root))), appType: config.appType,
  }
}

// ---- which modules a hook wants ----

/* `{ include, exclude, code }`. Without any of them, it wants to see all. */
function filterOf(plugin, name) {
  const hook = plugin[name]
  const filter = typeof hook === 'object' ? hook.filter : undefined
  const known = LOOKS[plugin.name]
  if (!filter) return known ? { include: list(known[name]).map(regex), exclude: [], code: [] } : { include: [], exclude: [], code: [] }
  const texts = (value, isId) => list(value).map((one) => one instanceof RegExp ? regex(one) : !isId ? { source: one, flags: '-' } : name === 'resolveId' ? { source: one, flags: '=' } : regex(own.patternOf(one, config.root)))
  const parts = (value, isId) => value === undefined ? [[], []] : typeof value === 'object' && !(value instanceof RegExp) && !Array.isArray(value) ? [texts(value.include, isId), texts(value.exclude, isId)] : [texts(value, isId), []]
  if (Array.isArray(filter)) return { include: [], exclude: [], code: [] }
  const [include, exclude] = parts(filter.id, true)
  const [code] = parts(filter.code, false)
  /* By the kind of a module nobody here decides. */
  return { include, exclude, code }
}
const isEarly = (plugin) => plugin.enforce === 'pre'
/* Those of one kind in their order, with where the ones that come before AmyBuild's own work end. */
function hooksOf() {
  const out = []
  for (const name of ['resolveId', 'load', 'transform']) for (const plugin of sorted(plugins, name)) out.push({ kind: name, plugin: plugin.name ?? '', early: isEarly(plugin), pure: PURE.test(plugin.name ?? ''), ...filterOf(plugin, name) })
  for (const name of ['transformIndexHtml', 'renderChunk', 'generateBundle', 'writeBundle', 'closeBundle', 'buildStart', 'buildEnd', 'configureServer', 'configurePreviewServer', 'hotUpdate', 'handleHotUpdate', 'watchChange', 'renderStart', 'banner', 'footer', 'intro', 'outro', 'augmentChunkHash', 'moduleParsed']) {
    for (const plugin of plugins) if (plugin[name] && !isIdle(plugin, name)) out.push({ kind: name, plugin: plugin.name ?? '', early: isEarly(plugin), pure: PURE.test(plugin.name ?? ''), include: list(LOOKS[plugin.name]?.[name]).map(regex), exclude: [], code: [] })
  }
  return out
}
const compiled = new Map()
function wants(plugin, name, id, code) {
  const hook = plugin[name]
  const filter = typeof hook === 'object' ? hook.filter : undefined
  if (!filter) return true
  let test = compiled.get(hook)
  if (!test) {
    if (Array.isArray(filter)) test = () => true
    else {
      const parts = (value) => value === undefined ? [[], []] : typeof value === 'object' && !(value instanceof RegExp) && !Array.isArray(value) ? [list(value.include), list(value.exclude)] : [list(value), []]
      const [ins, outs] = parts(filter.id).map((all) => all.map((one) => one instanceof RegExp ? one : name === 'resolveId' ? { test: (text) => text === one } : own.patternOf(one, config.root)))
      const [has, hasNot] = parts(filter.code)
      const hits = (one, text) => { one.lastIndex = 0; return one.test(text) }
      const inside = (one, text) => typeof one === 'string' ? text.includes(one) : hits(one, text)
      test = (id, code) => {
        const plain = normalizePath(id)
        if (outs.some((one) => hits(one, plain)) || ins.length && !ins.some((one) => hits(one, plain))) return false
        return code === undefined || !hasNot.some((one) => inside(one, code)) && (!has.length || has.some((one) => inside(one, code)))
      }
    }
    compiled.set(hook, test)
  }
  return test(id, code)
}

// ---- what `this` is in a hook ----

const infos = new Map()
const infoOf = (id) => {
  let info = infos.get(id)
  if (!info) infos.set(id, info = { id, code: null, isEntry: false, isExternal: false, importers: [], dynamicImporters: [], importedIds: [], dynamicallyImportedIds: [], importedIdResolutions: [], dynamicallyImportedIdResolutions: [], exportedBindings: {}, exports: null, hasDefaultExport: null, ast: null, meta: {}, moduleSideEffects: true, attributes: {}, syntheticNamedExports: false, implicitlyLoadedAfterOneOf: [], implicitlyLoadedBefore: [] })
  return info
}
let emitted = new Map()
const meta = () => ({ rollupVersion: '4.60.0', rolldownVersion: '1.0.0', viteVersion: '8.0.0', watchMode: !isBuild })
const said = (plugin) => (one) => typeof one === 'function' ? one() : one
function tell(level, plugin) {
  return (one) => {
    const text = said(plugin)(one)
    const message = `[plugin ${plugin.name}] ${typeof text === 'string' ? text : text?.message ?? text}`
    if (level === 'debug') return
    config ? config.logger[level === 'info' ? 'info' : 'warn'](message) : console.error(message)
  }
}
function minimal(plugin) {
  return { meta: meta(), warn: tell('warn', plugin), info: tell('info', plugin), debug: tell('debug', plugin), error: (one, at) => fail(plugin, one, undefined, at), environment }
}
function fail(plugin, one, id, at) {
  const error = one instanceof Error ? one : Object.assign(new Error(one?.message ?? one), typeof one === 'object' ? one : {})
  error.plugin ??= plugin.name
  error.id ??= id
  if (at && typeof at === 'object') error.loc ??= at
  throw error
}
let parser
async function readParser() {
  if (parser) return
  const near = createRequire(path.join(root, 'package.json'))
  for (const [name, field] of [['rolldown/parseAst', 'parseAst'], ['vite', 'parseAst'], ['acorn', 'parse']]) {
    try {
      const made = (await import(pathToFileURL(near.resolve(name)).href))[field]
      parser = field === 'parse' ? (code, options) => made(code, { ecmaVersion: 'latest', sourceType: 'module', ...options }) : made
      return
    } catch {}
  }
}
class Context {
  constructor(plugin, id) {
    this.plugin_ = plugin
    this.id_ = id
    this.deps = new Set()
    this.meta = meta()
    this.environment = environment
    this.warn = tell('warn', plugin)
    this.info = tell('info', plugin)
    this.debug = tell('debug', plugin)
    this.pluginName = plugin.name
    this.fs = { readFile: (file, options) => import('node:fs/promises').then((fs) => fs.readFile(file, options?.encoding ?? null)) }
    this.cache = cacheOf(plugin)
  }
  error(one, at) { fail(this.plugin_, one, this.id_, at) }
  addWatchFile(file) { this.deps.add(normalizePath(path.resolve(root, file))) }
  getWatchFiles() { return [...this.deps] }
  getModuleInfo(id) { return infos.get(id) ?? null }
  getModuleIds() { return infos.keys() }
  setAssetSource(reference, source) { emitted.get(reference).source = source }
  parse(code, options) {
    if (!parser) this.error('this.parse needs the package "vite", "rolldown" or "acorn" in the project')
    return parser(code, options)
  }
  async resolve(id, importer, options = {}) {
    const skip = options.skipSelf === false ? [] : [...(this.skips_ ?? []), this.plugin_]
    return resolveAll(id, importer, { ...options, skip })
  }
  async load({ id }) {
    const got = await loadAll(id, 'all')
    const code = got?.code ?? (existsSync(cut(id)) ? readFileSync(cut(id), 'utf8') : '')
    const made = await transformAll(id, code, 'all')
    const info = infoOf(id)
    info.code = made.code
    return info
  }
  emitFile(file) { return emit(file) }
  getFileName(reference) {
    const one = emitted.get(reference)
    if (!one) this.error(`Unable to get file name for unknown file "${reference}".`)
    if (!one.fileName) this.error(`Plugin error - Unable to get file name for asset "${one.name}". Ensure that the source is set and that generate is called first.`)
    return one.fileName
  }
  getCombinedSourcemap() { return this.map_ ?? { version: 3, sources: [this.id_], names: [], mappings: '' } }
}
const caches = new Map()
const cacheOf = (plugin) => {
  if (!caches.has(plugin)) { const all = new Map(); caches.set(plugin, { get: (key) => all.get(key), set: (key, value) => { all.set(key, value) }, has: (key) => all.has(key), delete: (key) => all.delete(key) }) }
  return caches.get(plugin)
}
const cut = (id) => id.replace(/[?#].*$/s, '')

function hashOf(text) {
  let a = 0xdeadbeef, b = 0x41c6ce57
  const bytes = Buffer.from(text)
  for (const one of bytes) { a = Math.imul(a ^ one, 2654435761); b = Math.imul(b ^ one, 1597334677) }
  a = Math.imul(a ^ a >>> 16, 2246822507) ^ Math.imul(b ^ b >>> 13, 3266489909)
  b = Math.imul(b ^ b >>> 16, 2246822507) ^ Math.imul(a ^ a >>> 13, 3266489909)
  return ((b >>> 0).toString(36) + (a >>> 0).toString(36)).padStart(8, '0').slice(0, 8)
}
function emit(file) {
  const reference = hashOf(`${emitted.size} ${file.type} ${file.name ?? file.fileName ?? file.id}`)
  if (file.type === 'chunk') {
    if (!isBuild) throw new Error('emitFile() with a chunk only works while building')
    emitted.set(reference, { type: 'chunk', id: file.id, name: file.name, fileName: file.fileName })
    return reference
  }
  const one = { type: 'asset', name: file.name ?? '', source: file.source, given: file.fileName, get fileName() {
    if (this.given) return this.given
    if (this.source === undefined) return undefined
    const end = path.extname(this.name)
    return `${config.build.assetsDir}/${path.basename(this.name || 'asset', end)}-${hashOf(this.source)}${end}`
  } }
  emitted.set(reference, one)
  return reference
}

// ---- hooks for modules ----

const withFlags = (one) => typeof one === 'string' ? { id: one, external: false, moduleSideEffects: null } : one === false ? { id: '', external: true } : one
async function runResolve(id, importer, options, which) {
  for (const plugin of sorted(plugins, 'resolveId')) {
    if (options.skip?.includes(plugin) || which === 'early' && !isEarly(plugin) || which === 'late' && isEarly(plugin) || !wants(plugin, 'resolveId', id)) continue
    const context = new Context(plugin, importer)
    context.skips_ = options.skip
    const got = await handlerOf(plugin.resolveId).call(context, id, importer, { attributes: {}, custom: options.custom, isEntry: !!options.isEntry, ssr: false, scan: false })
    if (got === null || got === undefined) continue
    const one = withFlags(got)
    if (one.id && !one.external) {
      const info = infoOf(one.id)
      if (one.meta) Object.assign(info.meta, one.meta)
      if (one.moduleSideEffects !== undefined && one.moduleSideEffects !== null) info.moduleSideEffects = one.moduleSideEffects
    }
    return { ...one, id: one.id || id, resolvedBy: plugin.name }
  }
  return null
}
async function resolveAll(id, importer, options) {
  const early = await runResolve(id, importer, options, 'early')
  if (early) return early
  const [found] = await askBack('resolve', id, importer ?? '', '')
  if (found) return { id: found, external: false, moduleSideEffects: null, meta: {}, resolvedBy: 'amybuild' }
  return runResolve(id, importer, options, 'late')
}
async function loadAll(id, which) {
  for (const plugin of sorted(plugins, 'load')) {
    if (which === 'early' && !isEarly(plugin) || which === 'late' && isEarly(plugin) || !wants(plugin, 'load', id)) continue
    const context = new Context(plugin, id)
    const got = await handlerOf(plugin.load).call(context, id, { ssr: false })
    if (got === null || got === undefined) continue
    const one = typeof got === 'string' ? { code: got } : got
    if (one.meta) Object.assign(infoOf(id).meta, one.meta)
    return { code: one.code, map: one.map, moduleType: one.moduleType, sideEffects: one.moduleSideEffects ?? undefined, deps: [...context.deps] }
  }
  return null
}
async function transformAll(id, code, which) {
  let changed = false
  let moduleType, sideEffects
  const deps = new Set()
  const maps = []
  for (const plugin of sorted(plugins, 'transform')) {
    if (which === 'early' && !isEarly(plugin) || which === 'late' && isEarly(plugin) || !wants(plugin, 'transform', id, code)) continue
    const context = new Context(plugin, id)
    let got
    try { got = await handlerOf(plugin.transform).call(context, code, id, { ssr: false, moduleType: typeName(id) }) } catch (error) {
      if (error && typeof error === 'object') { error.plugin ??= plugin.name; error.id ??= id }
      throw error
    }
    for (const one of context.deps) deps.add(one)
    if (got === null || got === undefined) continue
    const one = typeof got === 'string' ? { code: got } : got
    if (one.meta) Object.assign(infoOf(id).meta, one.meta)
    if (one.moduleType) moduleType = one.moduleType
    if (one.moduleSideEffects !== undefined && one.moduleSideEffects !== null) sideEffects = one.moduleSideEffects
    if (one.code === undefined || one.code === code) continue
    code = String(one.code)
    changed = true
    if (one.map) maps.push(one.map)
  }
  return { code, changed, moduleType, sideEffects, deps: [...deps], map: maps.length === 1 ? maps[0] : undefined }
}
const typeName = (id) => ({ '.ts': 'ts', '.tsx': 'tsx', '.jsx': 'jsx', '.css': 'css', '.json': 'json' })[path.extname(cut(id))] ?? 'js'
const flagsOf = (one) => JSON.stringify({ deps: one.deps ?? [], type: one.moduleType ?? '', calm: one.sideEffects === false })

// ---- style sheets of others ----

const near = () => createRequire(path.join(config.root, 'package.json'))
const fromProject = async (name) => {
  let file
  try { file = near().resolve(name) } catch { throw new Error(`the package "${name}" is needed for this file, but not installed: npm install -D ${name}`) }
  const made = await import(pathToFileURL(file).href)
  return made.default ?? made
}
const POSTCSS = ['.postcssrc', '.postcssrc.json', ...['js', 'mjs', 'cjs', 'ts', 'mts', 'cts'].flatMap((end) => ['.postcssrc.' + end, 'postcss.config.' + end])]
function findPostcss() {
  if (typeof config.css.postcss === 'object') return { inline: config.css.postcss }
  let at = typeof config.css.postcss === 'string' ? path.resolve(config.root, config.css.postcss) : config.root
  const top = own.searchForWorkspaceRoot(config.root)
  const names = POSTCSS
  for (;; at = path.dirname(at)) {
    try { if (JSON.parse(readFileSync(path.join(at, 'package.json'), 'utf8')).postcss) return { inline: JSON.parse(readFileSync(path.join(at, 'package.json'), 'utf8')).postcss, folder: at } } catch {}
    const file = names.map((name) => path.join(at, name)).find((one) => existsSync(one))
    if (file) return { file }
    if (at === top || path.dirname(at) === at) return null
  }
}
let postcssReady
async function readPostcss() {
  const found = findPostcss()
  if (!found) return null
  let given = found.inline
  if (found.file) {
    own.sources.add(found.file)
    if (/rc(\.json)?$/.test(found.file)) given = JSON.parse(readFileSync(found.file, 'utf8'))
    else { const made = await import(pathToFileURL(found.file).href); given = made.default ?? made }
    if (typeof given === 'function') given = await given({ cwd: config.root, env: process.env.NODE_ENV, mode: config.mode })
  }
  const folder = found.file ? path.dirname(found.file) : found.folder ?? config.root
  const local = createRequire(path.join(folder, 'package.json'))
  const load = async (name, options) => {
    if (options === false) return null
    const made = await import(pathToFileURL(local.resolve(name)).href)
    const plugin = made.default ?? made
    return typeof plugin === 'function' ? plugin(options === true || options === undefined || Object.keys(options).length === 0 ? undefined : options) : plugin
  }
  const all = Array.isArray(given.plugins) ? await Promise.all(given.plugins.filter(Boolean).map((one) => typeof one === 'string' ? load(one) : Array.isArray(one) ? load(...one) : one)) : await Promise.all(Object.entries(given.plugins ?? {}).map(([name, options]) => load(name, options)))
  const text = async (one) => typeof one === 'string' ? load(one).catch(() => import(pathToFileURL(local.resolve(one)).href)) : one
  const options = {}
  for (const name of ['parser', 'syntax', 'stringifier']) if (given[name]) options[name] = await text(given[name])
  return { plugins: all.filter(Boolean), options, postcss: await fromProject('postcss').catch(async () => { const made = await import(pathToFileURL(local.resolve('postcss')).href); return made.default ?? made }) }
}
async function postcss(id, css) {
  postcssReady ??= readPostcss()
  const ready = await postcssReady
  if (!ready || ready.plugins.length === 0 && !ready.options.parser && !ready.options.syntax) return { css, deps: [] }
  let result
  try { result = await ready.postcss(ready.plugins).process(css, { ...ready.options, from: cut(id), to: cut(id), map: false }) } catch (error) {
    throw Object.assign(new Error(error.reason ?? error.message), { plugin: 'postcss', id, loc: error.line ? { file: error.file ?? id, line: error.line, column: error.column } : undefined, frame: error.source ? error.showSourceCode?.(false) : undefined })
  }
  for (const one of result.warnings()) config.logger.warn(`[postcss] ${id}: ${one.text}`)
  const deps = []
  for (const one of result.messages) {
    if (one.type === 'dependency') deps.push(normalizePath(one.file))
    else if (one.type === 'dir-dependency') deps.push(normalizePath(one.dir) + '/' + (one.glob ?? '**/*'))
  }
  return { css: result.css, deps }
}

async function style(language, id, text) {
  const file = cut(id)
  const key = language === 'styl' ? 'stylus' : language
  const given = { ...config.css.preprocessorOptions?.[key], ...config.css.preprocessorOptions?.[language] }
  if (given.additionalData) text = typeof given.additionalData === 'function' ? await given.additionalData(text, file) : given.additionalData + text
  if (typeof text === 'object') text = text.content
  const deps = []
  const find = async (name, from) => {
    const [found] = await askBack('resolve', name, from, 'style')
    return found || (await runResolve(name, from, {}, 'early'))?.id || (await runResolve(name, from, {}, 'late'))?.id
  }
  if (language === 'less') {
    const less = await fromProject('less')
    class Manager extends less.FileManager {
      supports(name) { return !/^(?:https?:)?\/\//.test(name) }
      supportsSync() { return false }
      async loadFile(name, folder, options, environment) {
        const local = path.resolve(folder, name)
        const tries = [local, local + '.less', local + '.css']
        let found = tries.find((one) => existsSync(one) && statSync(one).isFile())
        found ??= await find(name.replace(/^~/, ''), path.join(folder, '_.less')) ?? await find(name.replace(/^~/, '') + '.less', path.join(folder, '_.less'))
        if (!found) return super.loadFile(name, folder, options, environment)
        deps.push(normalizePath(found))
        let contents = readFileSync(found, 'utf8')
        if (path.dirname(found) !== path.dirname(file)) contents = contents.replace(/url\(\s*(['"]?)(\.{1,2}\/[^'")]+)\1\s*\)/g, (_, quote, one) => `url(${quote}${normalizePath(path.relative(path.dirname(file), path.resolve(path.dirname(found), one))).replace(/^(?!\.)/, './')}${quote})`)
        return { filename: found, contents }
      }
    }
    try {
      const result = await less.render(text, { paths: ['node_modules'], ...given, filename: file, plugins: [{ install: (_, manager) => manager.addFileManager(new Manager()), minVersion: [3, 0, 0] }, ...given.plugins ?? []] })
      return { css: String(result.css), deps }
    } catch (error) { throw Object.assign(new Error(error.message), { plugin: 'less', id: error.filename ?? file, loc: error.line ? { file: error.filename ?? file, line: error.line, column: error.column } : undefined }) }
  }
  if (language === 'styl' || language === 'stylus') {
    const stylus = await fromProject('stylus')
    const made = stylus(text, { paths: ['node_modules'], ...given, filename: file })
    if (given.define) for (const key in given.define) made.define(key, given.define[key])
    const css = await new Promise((done, no) => made.render((error, css) => error ? no(Object.assign(error, { plugin: 'stylus', id: file })) : done(css)))
    return { css, deps: made.deps().map((one) => normalizePath(path.resolve(one))) }
  }
  /* What AmyBuild's own compiler does not know. */
  const sass = await fromProject('sass-embedded').catch(() => fromProject('sass'))
  const result = await sass.compileStringAsync(text, { ...given, url: pathToFileURL(file), syntax: language === 'sass' ? 'indented' : 'scss', charset: false, importers: [{ canonicalize: async (name, context) => {
    const from = context.containingUrl ? decodeURIComponent(context.containingUrl.pathname) : file
    if (name.startsWith('file:')) return existsSync(decodeURIComponent(new URL(name).pathname)) ? new URL(name) : null
    const found = await find(name, from)
    return found ? pathToFileURL(cut(found)) : null
  }, load: (url) => { const at = decodeURIComponent(url.pathname); return { contents: readFileSync(at, 'utf8'), syntax: at.endsWith('.sass') ? 'indented' : at.endsWith('.css') ? 'css' : 'scss' } } }, ...given.importers ?? []] })
  return { css: result.css, deps: result.loadedUrls.filter((one) => one.protocol === 'file:').map((one) => normalizePath(decodeURIComponent(one.pathname))).filter((one) => one !== file) }
}

// ---- pages ----

const VOID = new Set(['meta', 'link', 'base', 'br', 'img', 'input', 'hr'])
const escaped = (text) => String(text).replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;')
const tagText = ({ tag, attrs, children }) => {
  let out = `<${tag}`
  for (const [name, value] of Object.entries(attrs ?? {})) if (value === true || value === '') out += ` ${name}`; else if (value !== false && value !== undefined && value !== null) out += ` ${name}="${escaped(value)}"`
  return VOID.has(tag) ? out + '>' : `${out}>${Array.isArray(children) ? children.map(tagText).join('') : children ?? ''}</${tag}>`
}
function insert(html, tags, to) {
  if (tags.length === 0) return html
  const text = tags.map((one) => `    ${tagText(one)}\n`).join('')
  const at = { 'head-prepend': /([ \t]*)<head[^>]*>\n?/i, head: /([ \t]*)<\/head>/i, 'body-prepend': /([ \t]*)<body[^>]*>\n?/i, body: /([ \t]*)<\/body>/i }[to]
  if (at.test(html)) return html.replace(at, (all) => to.endsWith('prepend') ? all.trimEnd() + '\n' + text : text + all)
  if (/<!doctype html>/i.test(html) && to.startsWith('head')) return html.replace(/<!doctype html>/i, (all) => all + '\n' + text)
  return to === 'body' ? html + '\n' + text : text + html
}
async function page(stage, url, file, html, bundle, chunk) {
  const hooks = { pre: [], normal: [], post: [] }
  for (const plugin of plugins) if (plugin.transformIndexHtml) {
    const hook = plugin.transformIndexHtml
    const order = typeof hook === 'object' ? hook.order ?? (hook.enforce === 'pre' ? 'pre' : hook.enforce === 'post' ? 'post' : 'normal') : 'normal'
    hooks[order === null ? 'normal' : order].push([plugin, typeof hook === 'object' ? hook.handler ?? hook.transform : hook])
  }
  for (const [plugin, handler] of stage === 'pre' ? hooks.pre : [...hooks.normal, ...hooks.post]) {
    const got = await handler.call(new Context(plugin, file), html, { path: url, filename: file, server: isBuild ? undefined : server, bundle, chunk, originalUrl: url })
    if (!got) continue
    if (typeof got === 'string') { html = got; continue }
    const tags = Array.isArray(got) ? got : got.tags
    if (!Array.isArray(got) && got.html !== undefined) html = got.html
    for (const to of ['head-prepend', 'head', 'body-prepend', 'body']) html = insert(html, tags.filter((one) => (one.injectTo ?? 'head-prepend') === to), to)
  }
  return html
}

// ---- the result of a build ----

const outputOptions = () => ({ format: 'es', dir: path.resolve(config.root, config.build.outDir), sourcemap: config.build.sourcemap, exports: 'auto', ...list(config.build.rolldownOptions?.output)[0], plugins: [] })
/* `files` is what AmyBuild is about to write: [{ path, kind, …what it knows of a chunk }], with the text of each behind it. */
async function finish(files, texts) {
  const bundle = {}
  files.forEach((one, i) => {
    /* Pictures and fonts stay bytes. */
    const text = one.kind === 'chunk' || /\.(?:html|css|js|mjs|json|svg|txt|map|webmanifest|xml)$/.test(one.path) ? texts[i].toString() : texts[i]
    if (one.kind === 'chunk') bundle[one.path] = {
      type: 'chunk', fileName: one.path, name: one.name, code: text, map: null, isEntry: one.isEntry, isDynamicEntry: one.isDynamic, isImplicitEntry: false, facadeModuleId: one.facade || null, imports: one.imports, dynamicImports: one.dynamicImports, moduleIds: one.modules.map((m) => m.id), exports: one.exports ?? [],
      modules: Object.fromEntries(one.modules.map((m) => [m.id, { code: null, renderedLength: m.size, originalLength: m.size, removedExports: [], renderedExports: [] }])), implicitlyLoadedBefore: [], importedBindings: {}, referencedFiles: [], preliminaryFileName: one.path, sourcemapFileName: null, viteMetadata: { importedCss: new Set(one.css), importedAssets: new Set(one.assets) },
    }
    else bundle[one.path] = { type: 'asset', fileName: one.path, name: one.name, names: [one.name], originalFileName: null, originalFileNames: [], source: text, needsCodeReference: false }
  })
  const before = new Map(Object.entries(bundle).map(([name, one]) => [name, one.type === 'chunk' ? one.code : one.source]))
  for (const [, one] of emitted) if (one.type === 'asset' && one.source !== undefined) bundle[one.fileName] = { type: 'asset', fileName: one.fileName, name: one.name, names: [one.name], originalFileName: null, originalFileNames: [], source: one.source, needsCodeReference: false }
  const options = outputOptions()
  const context = (plugin) => {
    const made = new Context(plugin)
    made.emitFile = (file) => { const reference = emit(file); const one = emitted.get(reference); if (one.type === 'asset') bundle[one.fileName] = { type: 'asset', fileName: one.fileName, name: one.name, names: [one.name], originalFileNames: [], source: one.source }; return reference }
    return made
  }
  for (const plugin of sorted(plugins, 'generateBundle')) await handlerOf(plugin.generateBundle).call(context(plugin), options, bundle, true)
  lastBundle = bundle
  const out = []
  for (const [name, one] of Object.entries(bundle)) {
    const text = one.type === 'chunk' ? one.code : one.source
    if (before.get(name) === text && one.fileName === name) { before.delete(name); continue }
    before.delete(name)
    out.push(one.fileName ?? name, typeof text === 'string' ? text : Buffer.from(text))
    if (one.fileName && one.fileName !== name) out.push('-' + name, '')
  }
  for (const name of before.keys()) out.push('-' + name, '')
  return out
}
let lastBundle = {}

// ---- the development server ----

let server
class Emitter {
  constructor() { this.all = new Map() }
  on(name, call) { if (!this.all.has(name)) this.all.set(name, []); this.all.get(name).push(call); return this }
  once(name, call) { const own = (...all) => { this.off(name, own); call(...all) }; return this.on(name, own) }
  off(name, call) { const all = this.all.get(name); if (all) this.all.set(name, all.filter((one) => one !== call)); return this }
  addListener(name, call) { return this.on(name, call) }
  removeListener(name, call) { return this.off(name, call) }
  emit(name, ...all) { for (const one of this.all.get(name) ?? []) one(...all); return true }
  listenerCount(name) { return this.all.get(name)?.length ?? 0 }
}
const strict = (name, target) => new Proxy(target, { get(all, key) {
  if (key in all || typeof key === 'symbol' || key === 'then' || key === 'toJSON') return all[key]
  throw new Error(`a plugin asked for "${name}.${String(key)}", which AmyBuild does not have`)
} })

/* Modules as plugins see them. AmyBuild tells which ones a file has. */
const graph = {
  byId: new Map(), byFile: new Map(), byUrl: new Map(),
  node(id) {
    let one = this.byId.get(id)
    if (!one) {
      const file = normalizePath(cut(id))
      one = { id, url: file.startsWith(config.root + '/') ? id.slice(config.root.length) : '/@fs' + id, file, type: /\.(?:css|scss|sass|less|styl)$/.test(id) ? 'css' : 'js', info: infoOf(id), meta: {}, importers: new Set(), importedModules: new Set(), acceptedHmrDeps: new Set(), isSelfAccepting: undefined, transformResult: null, lastHMRTimestamp: 0, clientImportedModules: new Set(), environment: 'client', ssrModule: null }
      this.byId.set(id, one)
      this.byUrl.set(one.url, one)
      if (!this.byFile.has(file)) this.byFile.set(file, new Set())
      this.byFile.get(file).add(one)
    }
    return one
  },
}
const moduleGraph = strict('moduleGraph', {
  idToModuleMap: graph.byId, fileToModulesMap: graph.byFile, urlToModuleMap: graph.byUrl, getModuleById: (id) => graph.byId.get(id), getModulesByFile: (file) => graph.byFile.get(normalizePath(file)), getModuleByUrl: async (url) => graph.byUrl.get(url), onFileChange() {},
  invalidateModule: (one) => { askBack('invalidate', one.id) }, invalidateAll: () => { askBack('invalidate', '') }, ensureEntryFromUrl: async (url) => graph.node(path.join(config.root, url)), createFileOnlyEntry: (file) => graph.node(file), updateModuleInfo: async () => undefined, getMediaTypes: () => [],
})
const channel = new Emitter()
const sends = (...all) => {
  const message = typeof all[0] === 'string' ? { type: 'custom', event: all[0], data: all[1] } : all[0]
  askBack('send', JSON.stringify(message))
}
const hot = strict('ws', { name: 'ws', send: sends, on: (name, call) => { channel.on(name, call) }, off: (name, call) => { channel.off(name, call) }, clients: new Set(), listen() {}, close: async () => undefined, api: {}, handleInvoke: async () => ({}) })
const environment = strict('environment', {
  name: 'client', mode: isBuild ? 'build' : 'dev', safeModulePaths: Object.assign(new Set(), { addId() {} }), hot, moduleGraph, getTopLevelConfig: () => config, get config() { return config && { ...config, consumer: 'client' } }, get logger() { return config.logger }, get plugins() { return plugins }, get pluginContainer() { return container },
  reloadModule: async (one) => { await askBack('reload', one.id) }, transformRequest: async (url) => transformRequest(url), warmupRequest: async () => undefined, waitForRequestsIdle: async () => undefined, fetchModule: async () => { throw new Error('fetchModule is not supported') }, options: {}, depsOptimizer: undefined,
})
const container = strict('pluginContainer', { resolveId: (id, importer, options) => resolveAll(id, importer, options ?? {}), load: (id) => loadAll(id, 'all'), transform: (code, id) => transformAll(id, code, 'all'), getModuleInfo: (id) => infos.get(id) ?? null, buildStart: async () => undefined, close: async () => undefined, watchChange: async () => undefined, options: {} })
async function transformRequest(url) {
  const id = path.join(config.root, url)
  const loaded = await loadAll(id, 'all')
  const text = loaded?.code ?? readFileSync(cut(id), 'utf8')
  const made = await transformAll(id, text, 'all')
  return { code: made.code, map: made.map ?? null, etag: '' }
}

const stack = []
const connect = (request, response, next) => run(stack, request, response, next)
connect.use = (at, ...handlers) => {
  if (typeof at !== 'string') { handlers = [at, ...handlers]; at = '/' }
  for (const one of handlers) stack.push({ route: at.replace(/\/$/, ''), handle: one.handle ? (a, b, c) => one.handle(a, b, c) : one })
  return connect
}
connect.stack = stack
function run(layers, request, response, last, error, at = 0) {
  const layer = layers[at]
  if (!layer) return last(error)
  const url = request.url
  const plain = url.split('?')[0]
  const { route, handle } = layer
  const go = (failed) => { request.url = url_; run(layers, request, response, last, failed, at + 1) }
  let url_ = url
  if (route && (!plain.toLowerCase().startsWith(route.toLowerCase()) || !['/', '.', undefined].includes(plain[route.length]))) return go(error)
  if (route) { request.url = url.slice(route.length); if (!request.url.startsWith('/')) request.url = '/' + request.url }
  else url_ = undefined
  const next = (failed) => { if (url_ === undefined) url_ = request.url; go(failed) }
  request.originalUrl ??= url
  try {
    const got = error ? handle.length === 4 ? handle(error, request, response, next) : next(error) : handle.length < 4 ? handle(request, response, next) : next()
    got?.catch?.(next)
  } catch (failed) { next(failed) }
}

const later = []
let port
async function serve(amyPort) {
  port = Number(amyPort)
  const watcher = strict('watcher', Object.assign(new Emitter(), { add: (files) => { askBack('watch', ...list(files).flat().filter((one) => typeof one === 'string' && !/[*{]/.test(one)).map((one) => path.resolve(root, one))); return watcher }, unwatch: () => watcher, getWatched: () => ({}), close: async () => undefined, options: {}, setMaxListeners: () => watcher }))
  server = strict('server', {
    config, middlewares: connect, httpServer: Object.assign(new Emitter(), { address: () => ({ port, address: '127.0.0.1', family: 'IPv4' }), listening: true, close() {} }), watcher, ws: hot, hot, moduleGraph, environments: { client: environment, ssr: environment }, pluginContainer: container, resolvedUrls: { local: [`${settings.isHttps ? 'https' : 'http'}://localhost:${port}${config.base}`], network: [] },
    transformRequest, warmupRequest: async () => undefined, transformIndexHtml: async (url, html) => page('post', url, path.join(config.root, 'index.html'), await page('pre', url, path.join(config.root, 'index.html'), html)), restart: async () => { await askBack('restart') }, printUrls() {}, bindCLIShortcuts() {}, openBrowser() {}, close: async () => process.exit(0), listen: async () => server, waitForRequestsIdle: async () => undefined,
    ssrLoadModule: (file) => import(pathToFileURL(path.resolve(config.root, file.replace(/^\//, ''))).href), ssrFixStacktrace() {}, ssrRewriteStacktrace: (text) => text, reloadModule: async (one) => { await askBack('reload', one.id) }, _restartPromise: null,
  })
  const name = isPreview ? 'configurePreviewServer' : 'configureServer'
  for (const plugin of sorted(plugins, name)) {
    const more = await handlerOf(plugin[name]).call(minimal(plugin), server)
    if (typeof more === 'function') later.push(more)
  }
  const early = stack.length
  for (const one of later) await one()
  const targets = Object.entries((isPreview ? config.preview : config.server).proxy ?? {}).map(([key, value]) => ({ key, test: key.startsWith('^') ? new RegExp(key) : null, options: typeof value === 'string' ? { target: value, changeOrigin: true } : { ...value } }))
  for (const one of targets) one.options.configure?.(new Emitter(), one.options)
  const matching = (url) => targets.find((one) => one.test ? one.test.test(url) : url.startsWith(one.key))
  const own = http.createServer((request, response) => {
    const from = request.url
    const one = matching(from)
    const pass = () => { if (isPreview) return forward({ target: `http://127.0.0.1:${port}` }, request, response); response.writeHead(200, { 'x-amybuild-next': encodeURI(decodeSafe(request.url)) }); response.end() }
    const go = () => one ? forward(one.options, request, response) : pass()
    if (stack.length === 0 || one && early === 0) return go()
    run(stack, request, response, (error) => {
      if (error) { config.logger.error(described(error)); response.statusCode = 500; return response.end(described(error)) }
      go()
    })
  })
  own.on('upgrade', (request, socket, head) => {
    const one = matching(request.url)
    if (one) return upgrade(one.options, request, socket, head)
    if (server.httpServer.listenerCount('upgrade')) return server.httpServer.emit('upgrade', request, socket, head)
    socket.destroy()
  })
  await new Promise((done) => own.listen(0, '127.0.0.1', done))
  let outer = 0
  if (settings.isFront) {
    /* Stands in front of AmyBuild, and passes on all but what a proxy has to do with a WebSocket. */
    const pass = (socket) => {
      let start = Buffer.alloc(0)
      socket.on('error', () => socket.destroy())
      const first = (data) => {
        start = Buffer.concat([start, data])
        if (!start.includes('\r\n\r\n') && start.length < 65536) return
        socket.off('data', first)
        socket.pause()
        const head = start.toString('latin1', 0, Math.min(start.length, 65536))
        const url = head.split(' ', 2)[1] ?? ''
        if (isPreview || /\r\nupgrade: *websocket/i.test(head) && matching(url)) {
          own.emit('connection', socket)
          socket.unshift(start)
          return socket.resume()
        }
        const inner = net.connect(port, '127.0.0.1')
        inner.on('error', () => socket.destroy())
        socket.on('close', () => inner.destroy())
        inner.write(start)
        socket.pipe(inner).pipe(socket)
      }
      socket.on('data', first)
    }
    const given = (isPreview ? config.preview : config.server).https
    const text = (one) => one && (Buffer.isBuffer(one) || String(one).includes('-----') ? one : readFileSync(one))
    let wanted = settings.port || (isPreview ? 4173 : 5173)
    const listen = () => new Promise((done, no) => {
      const front = given ? tls.createServer({ ...given, key: text(given.key), cert: text(given.cert), ca: text(given.ca), pfx: text(given.pfx), ALPNProtocols: ['http/1.1'] }, pass) : net.createServer(pass)
      front.on('tlsClientError', () => {})
      front.once('error', no)
      front.listen(wanted, settings.host || '127.0.0.1', () => done(front.address().port))
    })
    for (let i = 0; ; i++) try { outer = await listen(); break } catch (error) {
      if (error.code !== 'EADDRINUSE' || settings.strictPort || i > 50) throw error
      wanted++
    }
  }
  return [String(own.address().port), stack.length > 0 ? '1' : '0', String(outer)]
}
const decodeSafe = (url) => { try { return decodeURI(url) } catch { return url } }
function aim(options, request) {
  const target = typeof options.target === 'string' ? new URL(options.target) : new URL(`${options.target.protocol ?? 'http:'}//${options.target.host}:${options.target.port ?? 80}`)
  const url = options.rewrite ? options.rewrite(request.url) : request.url
  const headers = { ...request.headers, ...options.headers }
  if (options.changeOrigin) headers.host = target.host
  if (options.xfwd) Object.assign(headers, { 'x-forwarded-for': request.socket.remoteAddress, 'x-forwarded-port': port, 'x-forwarded-proto': settings.isHttps ? 'https' : 'http', 'x-forwarded-host': request.headers.host })
  if (options.auth) headers.authorization = 'Basic ' + Buffer.from(options.auth).toString('base64')
  return { client: /^(?:https|wss)/.test(target.protocol) ? https : http, options: { hostname: target.hostname.replace(/^\[|\]$/g, ''), port: target.port || undefined, path: (options.ignorePath ? '' : target.pathname.replace(/\/$/, '') + url) || target.pathname, method: options.method ?? request.method, headers, rejectUnauthorized: options.secure !== false, agent: options.agent } }
}
const told = new Set()
function gone(target, error) {
  const text = `proxy: ${target} does not answer: ${error.code ?? error.message}`
  if (!told.has(text)) { told.add(text); config.logger.error(text) }
  return text
}
async function forward(options, request, response) {
  if (options.bypass) {
    const other = await options.bypass(request, response, options)
    if (typeof other === 'string') { response.writeHead(200, { 'x-amybuild-next': encodeURI(other) }); return response.end() }
    if (other === false) { response.statusCode = 404; return response.end() }
  }
  const { client, options: to } = aim(options, request)
  const sent = client.request(to, (answer) => {
    const headers = { ...answer.headers }
    const rename = (value, map, field) => typeof map === 'string' ? value.replace(new RegExp(`(;\\s*${field}=)[^;]+`, 'i'), map ? `$1${map}` : '') : value.replace(new RegExp(`(;\\s*${field}=)([^;]+)`, 'i'), (all, name, old) => { const next = map[old] ?? map['*']; return next === undefined ? all : next === '' ? '' : name + next })
    if (headers['set-cookie']) headers['set-cookie'] = headers['set-cookie'].map((one) => {
      if (options.cookieDomainRewrite !== undefined) one = rename(one, options.cookieDomainRewrite, 'domain')
      if (options.cookiePathRewrite !== undefined) one = rename(one, options.cookiePathRewrite, 'path')
      return one
    })
    if (headers.location && (options.hostRewrite || options.autoRewrite)) { const where = new URL(headers.location, options.target); where.host = options.hostRewrite ?? request.headers.host; headers.location = where.href }
    response.writeHead(answer.statusCode, answer.statusMessage, headers)
    answer.pipe(response)
    answer.on('error', () => response.destroy())
  })
  if (options.proxyTimeout ?? options.timeout) sent.setTimeout(options.proxyTimeout ?? options.timeout, () => sent.destroy(new Error('timeout')))
  sent.on('error', (error) => { const text = gone(options.target, error); if (!response.headersSent) response.writeHead(502, { 'content-type': 'text/plain' }); response.end(text) })
  response.on('close', () => sent.destroy())
  request.pipe(sent)
}
function upgrade(options, request, socket, head) {
  const { client, options: to } = aim({ ...options, target: typeof options.target === 'string' ? options.target.replace(/^ws/, 'http') : options.target }, request)
  const sent = client.request(to)
  sent.on('upgrade', (answer, other, first) => {
    socket.write(`HTTP/1.1 101 ${answer.statusMessage}\r\n${answer.rawHeaders.map((one, i) => i % 2 ? one + '\r\n' : one + ': ').join('')}\r\n`)
    if (first.length) socket.write(first)
    if (head.length) other.write(head)
    socket.pipe(other).pipe(socket)
    socket.on('error', () => other.destroy())
    other.on('error', () => socket.destroy())
  })
  sent.on('response', (answer) => { socket.write(`HTTP/1.1 ${answer.statusCode} ${answer.statusMessage}\r\nConnection: close\r\n\r\n`); answer.pipe(socket) })
  sent.on('error', (error) => { gone(options.target, error); socket.destroy() })
  sent.end()
}

/* Which modules an edit is about. Plugins may take some out, or do all by themselves. */
async function changed(type, file, ids) {
  const modules = ids.map((id) => graph.node(id))
  let left = modules
  const read = async () => readFileSync(file, 'utf8')
  server?.watcher.emit(type === 'update' ? 'change' : type === 'create' ? 'add' : 'unlink', file)
  server?.watcher.emit('all', type === 'update' ? 'change' : type === 'create' ? 'add' : 'unlink', file)
  for (const plugin of sorted(plugins, 'watchChange')) await handlerOf(plugin.watchChange).call(new Context(plugin, file), file, { event: type })
  for (const plugin of plugins) {
    const hook = plugin.hotUpdate ?? (type === 'update' ? plugin.handleHotUpdate : undefined)
    if (!hook) continue
    const options = { type, file, timestamp: Date.now(), modules: left, read, server, environment }
    const got = await (plugin.hotUpdate ? handlerOf(hook).call({ ...minimal(plugin), environment }, options) : handlerOf(hook).call(minimal(plugin), options))
    if (got) left = got
  }
  /* Modules that the file has none of itself, such as those that a plugin made of it. */
  return [left === modules ? '*' : 'some', ...left.map((one) => one.id)]
}

// ---- answers ----

const flagsText = (one) => !one ? '' : (one.external ? 'x' : one.moduleSideEffects === false ? 'c' : 'm') + one.id
const answers = {
  async resolve([importer, which, ...specs]) { return Promise.all(specs.map(async (spec) => flagsText(await runResolve(spec, importer || undefined, {}, which)))) },
  async load([id, which]) { const one = await loadAll(id, which); return one ? [flagsOf(one), String(one.code ?? '')] : [] },
  async transform([id, which, code]) {
    await readParser()
    const one = await transformAll(id, code, which)
    return [flagsOf(one), one.changed ? one.code : '', one.changed ? '1' : '']
  },
  async style([language, id, text]) { const one = await style(language, id, text); return [JSON.stringify({ deps: one.deps, type: '', calm: false }), one.css] },
  async postcss([id, text]) { const one = await postcss(id, text); return [JSON.stringify({ deps: one.deps, type: '', calm: false }), one.css] },
  async page([stage, url, file, html, names]) {
    if (stage === 'all') return [await page('post', url, file, await page('pre', url, file, html))]
    const bundle = names ? Object.fromEntries(JSON.parse(names).map((name) => [name, lastBundle[name] ?? { type: name.endsWith('.js') ? 'chunk' : 'asset', fileName: name, source: '', code: '', imports: [], modules: {} }])) : undefined
    return [await page(stage, url, file, html, bundle, bundle && Object.values(bundle).find((one) => one.type === 'chunk'))]
  },
  async begin() {
    await readParser()
    for (const plugin of sorted(plugins, 'buildStart')) await handlerOf(plugin.buildStart).call(new Context(plugin), config.build.rolldownOptions ?? {})
    return [...emitted.values()].filter((one) => one.type === 'chunk').map((one) => one.id)
  },
  async end() { for (const plugin of sorted(plugins, 'buildEnd')) await handlerOf(plugin.buildEnd).call(new Context(plugin)); return [] },
  /* The chunks that a plugin wants, and later what they are called. */
  async wanted() { return [JSON.stringify([...emitted].filter(([, one]) => one.type === 'chunk').map(([reference, one]) => ({ reference, file: normalizePath(path.resolve(config.root, one.id)), name: one.name ?? '', fileName: one.fileName ?? '' })))] },
  async placed(parts) { for (let i = 0; i + 1 < parts.length; i += 2) emitted.get(parts[i]).fileName = parts[i + 1]; return [] },
  async chunk([info, code]) {
    const chunk = { type: 'chunk', dynamicImports: [], imports: [], exports: [], modules: {}, moduleIds: [], ...JSON.parse(info) }
    const first = code
    for (const plugin of sorted(plugins, 'renderChunk')) {
      const got = await handlerOf(plugin.renderChunk).call(new Context(plugin, chunk.fileName), code, chunk, outputOptions(), { chunks: {} })
      if (got) code = typeof got === 'string' ? got : got.code
    }
    for (const [name, atStart] of [['intro', true], ['outro', false], ['banner', true], ['footer', false]]) for (const plugin of plugins) {
      const text = typeof plugin[name] === 'function' ? await plugin[name].call(new Context(plugin, chunk.fileName), chunk) : plugin[name]
      if (text) code = atStart ? `${text}\n${code}` : `${code}\n${text}`
    }
    code = code.replace(/import\.meta\.ROLLUP_FILE_URL_(\w+)/g, (_, one) => `new URL(${JSON.stringify(path.posix.relative(path.posix.dirname(chunk.fileName), emitted.get(one).fileName))}, import.meta.url).href`)
    return code === first ? [] : [code]
  },
  /* Names that a function of the config makes. */
  async names([, kind, facts]) {
    const output = list(config.build.rolldownOptions?.output)[0] ?? {}
    const make = output[{ entry: 'entryFileNames', chunk: 'chunkFileNames', asset: 'assetFileNames' }[kind]]
    return JSON.parse(facts).map((one) => String(make(kind === 'asset' ? { type: 'asset', name: one.name + '.css', names: [one.name + '.css'], originalFileName: null, originalFileNames: [], source: '' } : { type: 'chunk', dynamicImports: [], exports: [], modules: {}, facadeModuleId: null, ...one })))
  },
  async groups([, facts]) { return groupsOf(facts) },
  async bundle([files, ...texts]) { return finish(JSON.parse(files), texts) },
  async written() {
    for (const plugin of sorted(plugins, 'writeBundle')) await handlerOf(plugin.writeBundle).call(new Context(plugin), outputOptions(), lastBundle)
    for (const plugin of sorted(plugins, 'closeBundle')) await handlerOf(plugin.closeBundle).call(new Context(plugin))
    return []
  },
  async serve([amyPort]) { return serve(amyPort) },
  async changed([type, file, ...ids]) { return changed(type, file, ids) },
  async message([event, data]) { channel.emit(event, JSON.parse(data || 'null'), { send: sends }); return [] },
}

/* What a library is made of, with the names that Vite would give the files. */
/* What runs on a server, as a library with files beside it. */
function serverOf(build, inputs, output) {
  const all = typeof build.ssr === 'string' ? [['', build.ssr]] : inputs
  if (all.length === 0) throw new Error('"build.ssr" needs an entry: a file, or "true" and "build.rolldownOptions.input"')
  let folder = config.root
  while (!existsSync(path.join(folder, 'package.json')) && path.dirname(folder) !== folder) folder = path.dirname(folder)
  let isModule = false
  try { isModule = JSON.parse(readFileSync(path.join(folder, 'package.json'), 'utf8')).type === 'module' } catch {}
  const format = /^(?:cjs|commonjs)$/.test(output.format) ? 'cjs' : 'es'
  const ending = format === 'cjs' ? (isModule ? 'cjs' : 'js') : isModule ? 'js' : 'mjs'
  const entries = all.map(([name, file]) => ({ name: name || path.basename(file).replace(/\.[^.]*$/, ''), file: normalizePath(path.resolve(config.root, file)) }))
  const pattern = typeof output.entryFileNames === 'string' ? output.entryFileNames : `[name].${ending}`
  const files = entries.map((one) => typeof output.entryFileNames === 'function' ? output.entryFileNames({ type: 'chunk', name: one.name, isEntry: true, isDynamicEntry: false, facadeModuleId: one.file, moduleIds: [one.file], exports: [] }) : pattern.replaceAll('[name]', one.name).replaceAll('[format]', format))
  return { entries, name: '', formats: [format], files: [files], styles: '' }
}

function libraryOf(lib) {
  const entries = (typeof lib.entry === 'string' ? [['', lib.entry]] : Array.isArray(lib.entry) ? lib.entry.map((one) => ['', one]) : Object.entries(lib.entry)).map(([name, file]) => ({ name: name || path.basename(file).replace(/\.[^.]*$/, ''), file: normalizePath(path.resolve(config.root, file)) }))
  const formats = (lib.formats ?? (entries.length > 1 ? ['es', 'cjs'] : ['es', 'umd'])).map((one) => ({ esm: 'es', module: 'es', commonjs: 'cjs' })[one] ?? one)
  if (formats.some((one) => /^(?:umd|iife)$/.test(one)) && !lib.name) throw new Error('"build.lib.name" is needed for the formats "umd" and "iife"')
  if (formats.some((one) => /^(?:umd|iife)$/.test(one)) && entries.length > 1) throw new Error('several entries of "build.lib" cannot be "umd" or "iife"')
  let folder = config.root
  while (!existsSync(path.join(folder, 'package.json')) && path.dirname(folder) !== folder) folder = path.dirname(folder)
  let own = {}
  try { own = JSON.parse(readFileSync(path.join(folder, 'package.json'), 'utf8')) } catch {}
  const short = own.name?.startsWith('@') ? own.name.split('/')[1] : own.name
  const ending = (format) => own.type === 'module' ? (format === 'cjs' || format === 'umd' ? 'cjs' : 'js') : format === 'es' ? 'mjs' : 'js'
  const nameOf = (format, entry) => {
    if (typeof lib.fileName === 'function') return lib.fileName(format, entry.name)
    const name = lib.fileName || (typeof lib.entry === 'string' ? short : entry.name)
    if (!name) throw new Error('"build.lib.fileName" is needed, since the package has no name')
    return `${name}.${format === 'es' || format === 'cjs' ? '' : `${format}.`}${ending(format)}`
  }
  const sheet = lib.cssFileName ?? (typeof lib.fileName === 'string' ? lib.fileName : short) ?? 'style'
  return { entries, name: lib.name ?? '', formats, files: formats.map((format) => entries.map((entry) => nameOf(format, entry))), styles: `${sheet}.css` }
}

/* Puts modules into chunks as the config says: `manualChunks`, or the groups of Rolldown. Gives a name for each, or nothing. */
async function groupsOf(facts) {
  const output = list(config.build.rolldownOptions?.output)[0] ?? {}
  const all = JSON.parse(facts)
  const names = all.map(() => '')
  const place = new Map(all.map((one, i) => [one.id, i]))
  const info = (id) => {
    const one = all[place.get(id)]
    if (!one) return null
    const those = (list) => list.map((i) => all[i].id)
    return { id, isEntry: one.isEntry, isExternal: false, importedIds: those(one.to), dynamicallyImportedIds: those(one.later), importers: those(all.flatMap((x, i) => x.to.includes(place.get(id)) ? [i] : [])), dynamicImporters: those(all.flatMap((x, i) => x.later.includes(place.get(id)) ? [i] : [])), code: null }
  }
  const spread = (i, name) => {
    const todo = [i]
    while (todo.length > 0) { const at = todo.pop(); if (names[at]) continue; names[at] = name; todo.push(...all[at].to) }
  }
  const manual = output.manualChunks
  if (manual) {
    const found = typeof manual === 'function' ? all.map((one) => manual(one.id, { getModuleInfo: info, getModuleIds: () => place.keys() })) : await namedGroups(manual, all)
    const first = found.map((name, i) => [name, i]).filter(([name]) => name)
    // What was named itself wins over what only came along.
    const own = new Map(first.map(([name, i]) => [i, name]))
    for (const [name, i] of first) { const todo = [i]; while (todo.length > 0) { const at = todo.pop(); if (names[at] || own.has(at) && own.get(at) !== name) continue; names[at] = name; todo.push(...all[at].to) } }
    return names
  }
  const options = output.codeSplitting || output.advancedChunks || {}
  const groups = (options.groups ?? []).map((one) => ({ minSize: options.minSize, maxSize: options.maxSize, minShareCount: options.minShareCount, minModuleSize: options.minModuleSize, maxModuleSize: options.maxModuleSize, ...one })).sort((a, b) => (b.priority ?? 0) - (a.priority ?? 0))
  const shares = all.map(() => 0)
  if (groups.some((one) => one.minShareCount > 1)) {
    const starts = new Set(all.flatMap((one, i) => one.isEntry ? [i, ...one.later] : one.later))
    for (const start of starts) {
      const seen = new Set([start]); const todo = [start]
      while (todo.length > 0) { const at = todo.pop(); shares[at]++; for (const to of all[at].to) if (!seen.has(to)) { seen.add(to); todo.push(to) } }
    }
  }
  for (const group of groups) {
    const hits = (id) => !group.test || (typeof group.test === 'function' ? group.test(id) : group.test instanceof RegExp ? new RegExp(group.test.source, group.test.flags.replace(/[gy]/g, '')).test(id) : id.includes(group.test))
    const members = new Map()
    for (let i = 0; i < all.length; i++) {
      if (names[i] || !hits(all[i].id) || shares[i] < (group.minShareCount > 1 ? group.minShareCount : 0) || all[i].size < (group.minModuleSize ?? 0) || all[i].size > (group.maxModuleSize ?? Infinity)) continue
      const name = typeof group.name === 'function' ? group.name(all[i].id, { getModuleInfo: info }) : group.name
      if (name) (members.get(name) ?? members.set(name, []).get(name)).push(i)
    }
    for (const [name, own] of members) {
      if (own.reduce((sum, i) => sum + all[i].size, 0) < (group.minSize ?? 0)) continue
      if (!group.maxSize) { for (const i of own) options.includeDependenciesRecursively === false ? names[i] ||= name : spread(i, name); continue }
      let size = 0; let part = 1
      for (const i of own) {
        if (size > 0 && size + all[i].size > group.maxSize) { size = 0; part++ }
        size += all[i].size
        names[i] ||= part === 1 ? name : `${name}${part}`
      }
    }
  }
  return names
}
/* `{ vendor: ['react'] }` names packages and files. */
async function namedGroups(manual, all) {
  const found = all.map(() => '')
  for (const [name, wanted] of Object.entries(manual)) for (const one of wanted) {
    const file = normalizePath(path.resolve(config.root, one))
    const inPackage = `/node_modules/${one}/`
    all.forEach((module, i) => { if (cut(module.id) === file || module.id.includes(inPackage)) found[i] ||= name })
  }
  return found
}

const ready = start()
ready.catch(() => {})
let isTold = false
async function reply(id, op, texts) {
  try {
    await ready
    if (op === 'settings') isTold = true
    else if (!answers[op]) throw new Error(`AmyBuild asked for "${op}", which its host does not know`)
    send(id, 'ok', op === 'settings' ? [JSON.stringify(settings)] : (await answers[op](texts)) ?? [])
  } catch (error) { send(id, 'error', [described(error)]) }
}
process.on('unhandledRejection', (error) => { if (isTold) console.error(described(error)) })
