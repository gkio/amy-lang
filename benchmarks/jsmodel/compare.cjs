// Compares the scopes, symbols and references of `apps/jsmodel` with those of @typescript-eslint/scope-manager.
//   node compare.cjs NAMES LIST [HOW MANY TO SHOW]
// NAMES is the built `names.amy`. LIST has a file and `module` or `script` in each line, with a tab between them. Run it where
// @typescript-eslint/scope-manager and typescript-estree are installed.
const fs = require("fs")
const { execFileSync } = require("child_process")
const load = name => require(require.resolve(name, { paths: [process.cwd()] }))
const { parse } = load("@typescript-eslint/typescript-estree")
const { analyze } = load("@typescript-eslint/scope-manager")

const [, , program, list, show = "6"] = process.argv
const files = fs.readFileSync(list, "utf8").trim().split("\n").map(line => line.split("\t"))
// In the order of `ScopeKind`.
const KINDS = ["script", "module", "function", "function", "function-expression-name", "block", "for", "switch", "catch", "class", "class-field-initializer",
  "class-static-block", "with", "type", "functionType", "conditionalType", "mappedType", "tsEnum", "tsModule"]
const VALUES = 3839, TYPES = 4000

// Differences that are meant: see `apps/jsmodel/README.md`.
function reason(text, diffs) {
  if (/\b(namespace|module)\s+[\w$]+\s*(\/\*.*?\*\/)?\s*\./.test(text)) return "namespace A.B"
  if (diffs.every(diff => /ours \S*@ /.test(diff))) return "function in a block"
  if (/export\s+as\s+namespace/.test(text)) return "export as namespace"
  if (diffs.every(diff => /^S theirs (tsModule@\d+,?)+, ours $/.test(diff))) return "module without a body"
}

function hasScopeOnlyThere(scope, goal, text) {
  const { type, block } = scope
  if (type === "global") return goal === "module"
  if (type === "block") return scope.variables.length === 0
  if (type === "catch") return !block.param
  if (type === "class-static-block") return block.body.length === 0
  if (type === "switch") return block.cases.length === 0
  return (type === "function" || type === "functionType") && /^(new\s*)?\(\s*\)$/.test(text.slice(...block.range).replace(/[;,]\s*$/, "").trim())
}

// Amy counts bytes.
function bytesOf(text) {
  if (!/[^\x00-\x7f]/.test(text)) return at => at
  const places = new Uint32Array(text.length + 1)
  let bytes = 0
  for (let i = 0; i < text.length; i++) {
    places[i] = bytes
    const code = text.charCodeAt(i)
    bytes += code < 128 ? 1 : code < 2048 ? 2 : code >= 0xd800 && code < 0xe000 ? 2 : 3
  }
  places[text.length] = bytes
  return at => places[at]
}

const letters = (...pairs) => pairs.map(([letter, is]) => (is ? letter : "")).join("")

function theirs(manager, goal, text) {
  const byte = bytesOf(text), scopes = [], symbols = new Map(), references = new Map()
  const start = node => byte(node.range[0])
  const first = one => Math.min(...one.defs.map(def => start(def.name)))
  // A class is declared a second time inside of itself.
  const real = one => one.scope.type === "class" && one.scope.block.type === "ClassDeclaration" && one.defs[0]?.type === "ClassName" ? one.scope.upper.set.get(one.name) || one : one
  for (const scope of manager.scopes) {
    if (!hasScopeOnlyThere(scope, goal, text)) scopes.push(`${scope.type === "global" ? "script" : scope.type}@${start(scope.block)}`)
    for (const one of scope.variables) {
      if (!one.defs.length || real(one) !== one) continue
      const all = one.defs.map(def => start(def.name)).sort((a, b) => a - b).join(" ")
      symbols.set(`${one.name}@${first(one)}`, `${all}|${letters(["v", one.isValueVariable], ["t", one.isTypeVariable])}`)
    }
    for (const reference of scope.references) {
      if (reference.identifier.name === "const" || reference.identifier.name === "this") continue
      const place = start(reference.identifier), to = reference.resolved && real(reference.resolved), before = references.get(place)
      // `[a = 1] = b` has two for one node.
      references.set(place, {
        to: to ? to.defs.length ? `${to.name}@${first(to)}` : "arguments" : "-",
        read: before?.read || reference.isRead(), written: before?.written || reference.isWrite(),
        value: reference.isValueReference, type: reference.isTypeReference,
      })
    }
  }
  return { scopes, symbols, references }
}

function ours(lines) {
  const scopes = lines.S.map(line => `${KINDS[line[1]]}@${line[3]}`), symbols = new Map(), references = new Map()
  const key = lines.V.map(line => `${line[1]}@${line[5].trim().split(" ")[0]}`)
  lines.V.forEach((line, i) => {
    const all = line[5].trim()
    if (all) symbols.set(key[i], `${all}|${letters(["v", line[3] & VALUES], ["t", line[3] & TYPES])}`)
  })
  for (const [place, symbol, , flags] of lines.R) {
    references.set(+place, { to: flags & 64 ? "arguments" : symbol < 0 ? "-" : key[symbol], read: flags & 1, written: flags & 2, value: flags & 8, type: flags & 48 })
  }
  return { scopes, symbols, references }
}

const said = one => one === undefined ? "none" : typeof one === "string" ? one : `${one.to} ${letters(["r", one.read], ["w", one.written])} ${letters(["v", one.value], ["t", one.type])}`

function without(all, others) {
  const rest = [...others]
  return all.filter(one => { const at = rest.indexOf(one); if (at < 0) return true; rest.splice(at, 1); return false })
}

function differences(a, b) {
  const diffs = []
  for (const part of ["symbols", "references"]) {
    for (const [place, one] of a[part]) if (said(b[part].get(place)) !== said(one)) diffs.push(`${part} ${place}: theirs ${said(one)}, ours ${said(b[part].get(place))}`)
    for (const [place, one] of b[part]) if (!a[part].has(place)) diffs.push(`${part} ${place}: theirs none, ours ${said(one)}`)
  }
  const missing = without(a.scopes, b.scopes), more = without(b.scopes, a.scopes)
  if (missing.length + more.length) diffs.push(`S theirs ${missing.slice(0, 4)}, ours ${more.slice(0, 4)}`)
  return diffs
}

const answers = new Map()
let answer
for (const line of execFileSync(program, [list], { maxBuffer: 2 ** 31 - 1 }).toString().split("\n")) {
  const [letter, ...words] = line.split("\t")
  if (letter === "F") answers.set(words[0], answer = { S: [], V: [], R: [] })
  else if (letter === "X") answer.problem = words[1]
  else if (letter) answer[letter].push(words)
}

let same = 0, other = 0, leftOut = 0, references = 0, symbols = 0
const reasons = {}
for (const [file, goal] of files) {
  const text = fs.readFileSync(file, "utf8")
  let manager
  try {
    const tree = parse(text, { range: true, loc: true, jsx: !file.endsWith(".ts"), sourceType: goal, filePath: file, allowInvalidAST: true })
    manager = analyze(tree, { sourceType: goal, lib: [], jsxPragma: null })
  } catch { leftOut++; continue }
  if (answers.get(file).problem) { leftOut++; continue }
  const a = theirs(manager, goal, text)
  references += a.references.size
  symbols += a.symbols.size
  const diffs = differences(a, ours(answers.get(file)))
  const why = diffs.length ? reason(text, diffs) : undefined
  if (!diffs.length) same++
  else if (why) reasons[why] = (reasons[why] || 0) + 1
  else if (other++ < +show) console.log(`${file}: ${diffs.length}\n   ${diffs.slice(0, 5).join("\n   ")}`)
}
console.log(`${files.length} files: ${same} same, ${other} other, ${leftOut} left out,`, reasons, `${references} references, ${symbols} symbols`)
