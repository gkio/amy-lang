// Checks where names lead against what TypeScript says:
//
//   calls <folder> --list > uses.txt
//   node compare.mjs uses.txt <path of typescript.js> <folder> <tsconfig.json>
//
// Prints how many uses are the same, and lists the others. `<folder>` has to be an absolute path.
import { readFileSync } from "node:fs"
import { createRequire } from "node:module"
import { dirname, resolve } from "node:path"

const [, , uses, library, folder, config] = process.argv
const ts = createRequire(import.meta.url)(library)
const { options, fileNames } = ts.parseJsonConfigFileContent(
  ts.readConfigFile(config, ts.sys.readFile).config, ts.sys, dirname(resolve(config)), { noEmit: true, skipLibCheck: true })
const program = ts.createProgram(fileNames, options)
const checker = program.getTypeChecker()

/** Where each use leads, and every definition that some use leads to. */
const found = new Map()
for (const line of readFileSync(uses, "utf8").split("\n")) {
  const [use, definition] = line.split(" -> ")
  if (definition) found.set(use, definition)
}
const definitions = new Set(found.values())

const results = { same: [], different: [], "not found": [], "not found, needs types": [] }
let files = 0
for (const file of program.getSourceFiles()) {
  if (!file.fileName.startsWith(folder + "/") || file.fileName.includes("/node_modules/") || file.isDeclarationFile) continue
  files++
  ts.forEachChild(file, function visit(node) {
    if (ts.isIdentifier(node) && isUse(node)) check(file, node)
    ts.forEachChild(node, visit)
  })
}
console.log(files, "files")
for (const [result, places] of Object.entries(results)) {
  console.log(places.length, result)
  if (result !== "same") for (const place of places) console.log("   ", place)
}

function check(file, node) {
  const { parent } = node
  const use = place(file, node.getStart())
  const own = declarations(ts.isShorthandPropertyAssignment(parent)
    ? checker.getShorthandAssignmentValueSymbol(parent) : checker.getSymbolAtLocation(node))
  // `a.b` leads to `b` if that is known, and to `a` otherwise.
  const member = ts.isPropertyAccessExpression(parent) && parent.expression === node
    ? declarations(checker.getSymbolAtLocation(parent.name)) : []
  const right = [...member, ...own]
  if (found.has(use)) {
    const isSame = right.includes(found.get(use))
    results[isSame ? "same" : "different"].push(`${use} -> ${found.get(use)}, TypeScript: ${right.join(" ") || "nothing"}`)
    return
  }
  const missed = right.find(definition => definitions.has(definition))
  if (missed) results[own.includes(missed) ? "not found" : "not found, needs types"].push(`${use} -> ${missed}`)
}

/** Whether a name is used as a value, and not declared, exported, or part of a type. */
function isUse(node) {
  const { parent } = node
  if (ts.isShorthandPropertyAssignment(parent)) return parent.name === node
  if (!ts.isExpressionNode(node) || ts.isMetaProperty(parent) || ts.isJsxAttribute(parent)) return false
  if (ts.isPropertyAccessExpression(parent) && parent.name === node) return false
  if ((ts.isFunctionExpression(parent) || ts.isClassExpression(parent)) && parent.name === node) return false
  if (ts.isExportAssignment(parent) || ts.isExportSpecifier(parent)) return false
  if (ts.isJsxClosingElement(parent) || ts.isJsxClosingElement(parent.parent)) return false
  for (let outer = parent; outer && !ts.isStatement(outer); outer = outer.parent) {
    if (ts.isTypeNode(outer) && !ts.isExpressionWithTypeArguments(outer)) return false
  }
  return true
}

/** Where a symbol is declared within the folder. */
function declarations(symbol) {
  if (symbol && symbol.flags & ts.SymbolFlags.Alias) symbol = checker.getAliasedSymbol(symbol)
  return (symbol?.declarations ?? [])
    .map(declaration => [declaration.getSourceFile(), startOf(declaration)])
    .filter(([file]) => file.fileName.startsWith(folder + "/") && !file.fileName.includes("/node_modules/"))
    .map(([file, start]) => place(file, start))
}

function startOf(declaration) {
  if (ts.isSourceFile(declaration)) return 0
  if (ts.isExportAssignment(declaration)) {
    return (ts.isIdentifier(declaration.expression) ? declaration : declaration.expression).getStart()
  }
  return (ts.getNameOfDeclaration(declaration) ?? declaration).getStart()
}

/** `file:line:column`, where a column is a byte. */
function place(file, start) {
  const { line } = file.getLineAndCharacterOfPosition(start)
  const before = file.text.slice(file.getLineStarts()[line], start)
  return `${file.fileName.slice(folder.length + 1)}:${line + 1}:${Buffer.byteLength(before) + 1}`
}
