// Asks Node, TypeScript or Vite what each import of a list means, and compares that with `speed LIST MODE 1 1 print`.
//
//   node compare.mjs node       LIST ANSWERS
//   node compare.mjs types      LIST ANSWERS PACKAGES      PACKAGES is a node_modules with `typescript`
//   node compare.mjs nodetypes  LIST ANSWERS PACKAGES
//   node compare.mjs browser    LIST ANSWERS PACKAGES ROOT  with `vite`, and the folder of the project
//
// A line of LIST is `file TAB i|r TAB name`: `i` for import, `r` for require. For `node`, run it with `--experimental-import-meta-resolve`.
import fs from "node:fs"
import { createRequire, isBuiltin } from "node:module"
import path from "node:path"
import { fileURLToPath, pathToFileURL } from "node:url"

const [mode, list, answers, packages, root] = process.argv.slice(2)
const read = file => fs.readFileSync(file, "utf8").split("\n").filter(Boolean).map(line => line.split("\t"))
const real = file => fs.existsSync(file) && fs.statSync(file).isFile() ? fs.realpathSync(file) : ""

const makers = {
  async node() {
    return (file, way, name) => {
      try {
        const found = way == "r" ? createRequire(file).resolve(name) : import.meta.resolve(name, pathToFileURL(file).href)
        // It does not look whether the file is there.
        return found.startsWith("file:") ? real(fileURLToPath(found)) : isBuiltin(found) ? `node:${found.replace("node:", "")}` : found.replace(/\/$/, "")
      } catch { return "" }
    }
  },
  async types(isNode = false) {
    const ts = createRequire(path.resolve(packages, "x.js"))("typescript")
    const configs = new Map()
    const optionsOf = config => {
      if (!configs.has(config)) {
        const options = config ? ts.parseJsonConfigFileContent(ts.readConfigFile(config, ts.sys.readFile).config ?? {}, { ...ts.sys, readDirectory: () => [] }, path.dirname(config), undefined, config).options : {}
        configs.set(config, { ...options, moduleResolution: isNode ? 99 : 100, module: isNode ? 199 : 99 })
      }
      return configs.get(config)
    }
    return (file, way, name, config) => {
      const found = ts.resolveModuleName(name, file, optionsOf(config), ts.sys, undefined, undefined, way == "r" ? 1 : 99).resolvedModule
      return found ? real(found.resolvedFileName) : ""
    }
  },
  nodetypes: () => makers.types(true),
  async browser() {
    const vite = await import(pathToFileURL(path.resolve(packages, "vite/dist/node/index.js")).href)
    const config = await vite.resolveConfig({ configFile: false, root, logLevel: "silent", mode: "development", resolve: { tsconfigPaths: true }, optimizeDeps: { noDiscovery: true } }, "serve")
    const environment = new vite.DevEnvironment("client", config, { hot: false })
    const find = vite.createIdResolver(config, {})
    return async (file, way, name) => {
      if (way == "r") return null
      const found = (await find(environment, name, file).catch(() => "")) ?? ""
      return found.startsWith("/") ? real(found) || real(found.replace(/[?#].*$/, "")) : found
    }
  }
}

const find = await makers[mode]()
const mine = read(answers)
let same = 0
let all = 0
const different = new Map()
for (const [i, [file, way, name]] of read(list).entries()) {
  const theirs = await find(file, way, name, mine[i][4])
  if (theirs == null) continue
  all++
  const own = mine[i][3].startsWith("!") ? "" : mine[i][3]
  // Types of Node's own modules come from `@types/node`, and not from here.
  if (own == theirs || mode.endsWith("types") && own.startsWith("node:") && theirs == "") same++
  else if (!different.has(name)) different.set(name, `${file}\n  ${name}\n    Amy:   ${mine[i][3]}\n    other: ${theirs || "nothing"}`)
}
console.log([...different.values()].join("\n"))
console.log(`${same} of ${all} are the same, ${different.size} names are different`)
process.exit(0)
