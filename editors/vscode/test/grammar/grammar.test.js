// Reads Amy as VS Code does, and looks at the scopes: `npm install && npm test` in this folder.
const assert = require("node:assert")
const fs = require("node:fs")
const path = require("node:path")
const { test } = require("node:test")
const oniguruma = require("vscode-oniguruma")
const { INITIAL, Registry, parseRawGrammar } = require("vscode-textmate")

const ROOT = path.join(__dirname, "../../../..")
const GRAMMAR = path.join(__dirname, "../../amy.tmLanguage.json")

const amy = new Registry({
  onigLib: oniguruma.loadWASM(fs.readFileSync(require.resolve("vscode-oniguruma/release/onig.wasm")).buffer).then(() => ({
    createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
    createOnigString: (text) => new oniguruma.OnigString(text),
  })),
  loadGrammar: async (scope) => (scope === "source.amy" ? parseRawGrammar(fs.readFileSync(GRAMMAR, "utf8"), GRAMMAR) : null),
}).loadGrammar("source.amy")

/** The innermost scope of each `$[marked$]` part, without the `.amy` at its end. */
async function scopes(marked) {
  const grammar = await amy
  let state = INITIAL
  return marked.split("\n").flatMap((line) => {
    let text = ""
    const marks = line.split(/\$[[\]]/).flatMap((part, i) => {
      const start = text.length
      text += part
      return i % 2 ? [[start, text.length]] : []
    })
    const { tokens, ruleStack } = grammar.tokenizeLine(text, state)
    state = ruleStack
    return marks.map(([start, end]) => {
      const found = tokens.filter((token) => token.startIndex < end && token.endIndex > start).map((token) => token.scopes.at(-1))
      return [...new Set(found)].join(" ").replaceAll(".amy", "")
    })
  })
}

const MODIFIER = "storage.modifier"
const LOOP = "keyword.control.loop"
const PRIMITIVE = "support.type.primitive"
const FUNCTION = "entity.name.function"
const TYPE = "entity.name.type"
const FIELD = "variable.other.property"
const NAME = "variable.other.readwrite"

/** What is tested: programs, each with the scopes of its marked parts. */
const CASES = {
  "`throws` ends a signature, and is a name elsewhere": [
    ["function read(path: string): string[] $[throws$] { }", MODIFIER],
    ["function check(path: string) $[throws$] { }", MODIFIER],
    ["  run<R, E>(work: () => R $[throws$] $[E$]): R $[throws$] E { }", MODIFIER, TYPE, MODIFIER],
    ["interface Source { next(): string $[throws$] }", MODIFIER],
    ["  next(): string $[throws$]\r\n  last(): string", MODIFIER],
    ["const all = { path, $[throws$] }\nreturn $[throws$]", NAME, NAME],
  ],
  "`extern` goes before four things": [
    ["$[extern$] $[struct$] $[Point$] { x: i32 }", MODIFIER, "storage.type", TYPE],
    ['$[extern$] $[library$] "z"', MODIFIER, "storage.type"],
    ['$[extern$] $[framework$] "Security"', MODIFIER, "storage.type"],
    ["$[extern$] function $[abs$] as $[magnitude$](n: i32, $[...$]): i32", MODIFIER, FUNCTION, FUNCTION, "keyword.operator"],
    ["const $[library$] = $[extern$]", NAME, NAME],
  ],
  "`of` after a name and after a pattern": [
    ["for (const $[own$] $[of$] all) { }", NAME, LOOP],
    ["for (const [x, y] $[of$] points) { }", LOOP],
    ["for (const { id } $[of$] jobs) { }", LOOP],
    ["struct Neg { $[of$]: Expr }", NAME],
  ],
  "`mut`, `own`, `static` and `ref` only count before what they change": [
    ["$[mut$] { x, y } = point", MODIFIER],
    ["  $[mut$] *$[drain$](): Generator<string> { }", MODIFIER, FUNCTION],
    ["  $[static$] *$[twice$]<T>(xs: T[]): Generator<T> { }", MODIFIER, FUNCTION],
    ["  $[static$] $[new$](owner: string): Account { }", MODIFIER, FUNCTION],
    ["function longer($[own$] a: string[]): $[ref$] string[] { }", MODIFIER, MODIFIER],
    ["add(painter, $[own$] as f64, $[own$] * scale(2.0))", NAME, NAME],
  ],
  "a type before a `:` is one after `case` only": [
    ["switch (id) { case $[i64$]: print(id); case $[string$]: print(id) }", PRIMITIVE, PRIMITIVE],
    ["function show($[string$]: $[string$]) { }", NAME, PRIMITIVE],
  ],
  "keywords can name fields": [
    ["struct Frame { $[yield$]: bool, $[match$]: string }\nframe.$[yield$]", FIELD, FIELD, FIELD],
    ["$[yield$] 1", "keyword.control"],
    ["const node = ok ? $[null$] : $[this$]", "constant.language", "variable.language.this"],
    ["switch (n) { $[default$]: $[return$] 1 }", "keyword.control", "keyword.control"],
  ],
  "`export` looks the same before an interface": [
    ["$[export$] $[interface$] $[Named$] { }", "keyword.control.import", "storage.type", TYPE],
  ],
  "text, templates and comments end where the lexer ends them": [
    ['"$[\\x1b$]$[\\q$]"', "constant.character.escape", "invalid.illegal.escape"],
    ["`a${ { b: `}${$[x$]}` } }$[ throws $]`", NAME, "string.template"],
    ["/* a\n$[let$] */ $[let$] n = 1 // $[throws$] /*\n$[n$]", "comment.block", "storage.type", "comment.line.double-slash", NAME],
  ],
}

for (const [what, programs] of Object.entries(CASES)) {
  test(what, async () => {
    for (const [program, ...wanted] of programs) assert.deepEqual(await scopes(program), wanted, program)
  })
}

test("every keyword of the lexer has a colour", async () => {
  const symbols = fs.readFileSync(path.join(ROOT, "crates/amy_ast/src/symbol.rs"), "utf8")
  const words = [...symbols.matchAll(/\("(\w+)", \w+\)/g)].map(([, word]) => word)
  assert.ok(words.includes("while"), "the list of keywords has moved")
  for (const word of words) {
    const [scope] = await scopes(`$[${word}$]`)
    assert.match(scope, /^(keyword|storage|constant|variable\.language)\./, word)
  }
})

test("real programs end with nothing open, and use no escape or word that the grammar does not know", async () => {
  const grammar = await amy
  for (const folder of ["std", "examples", "apps"]) {
    const files = fs.readdirSync(path.join(ROOT, folder), { recursive: true, encoding: "utf8" }).filter((file) => file.endsWith(".amy"))
    assert.ok(files.length > 0, folder)
    for (const file of files) {
      let state = INITIAL
      fs.readFileSync(path.join(ROOT, folder, file), "utf8").split("\n").forEach((line, i) => {
        const { tokens, ruleStack } = grammar.tokenizeLine(line, state)
        state = ruleStack
        for (const { startIndex, endIndex, scopes } of tokens) {
          const [scope, word] = [scopes.at(-1), line.slice(startIndex, endIndex)]
          const unknown = scope === "invalid.illegal.escape.amy" || (scope === `${NAME}.amy` && /^(extern|throws)$/.test(word))
          assert.ok(!unknown, `${folder}/${file}:${i + 1}: ${word} is ${scope}`)
        }
      })
      assert.equal(state.depth, 1, `${folder}/${file} ends inside of something`)
    }
  }
})
