// Builds the style sheets in the tests of Lightning CSS and compares the results with what these tests expect.
//
//   node apps/amybuild/csspairs.mjs AMYBUILD LIB.RS [NAME] [--show]
//
// LIB.RS is src/lib.rs of https://github.com/parcel-bundler/lightningcss (MPL-2.0), NAME a regular expression for the tests.
// The npm package `lightningcss` has to be installed where this runs: it reads both texts, so that spaces do not count.
import { execFileSync } from "node:child_process"
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"

const words = process.argv.slice(2)
const isShown = words.includes("--show")
const [binary, source, only = "."] = words.filter(x => x !== "--show")
const { transform } = createRequire(resolve("package.json"))("lightningcss")
const rust = readFileSync(source, "utf8")

/// The text in quotes at `at`, and where it ends.
function literal(at) {
  while (" \n\t&".includes(rust[at])) at++
  if (rust.startsWith("//", at)) return literal(rust.indexOf("\n", at))
  const macro = /indoc!\s*[{(]\s*/y
  macro.lastIndex = at
  const isIndented = macro.test(rust)
  if (isIndented) at = macro.lastIndex
  const raw = /r(#*)"/y
  raw.lastIndex = at
  const hashes = raw.exec(rust)
  let text = ""
  if (hashes) {
    const end = rust.indexOf(`"${hashes[1]}`, raw.lastIndex)
    text = rust.slice(raw.lastIndex, end)
    at = end + 1 + hashes[1].length
  } else if (rust[at] === "\"") {
    for (at++; rust[at] !== "\""; at++) {
      if (rust[at] !== "\\") { text += rust[at]; continue }
      const next = rust[++at]
      if (next === "\n") { while (" \n\t".includes(rust[at + 1])) at++ }
      else if (next === "u") { const end = rust.indexOf("}", at); text += String.fromCodePoint(parseInt(rust.slice(at + 2, end), 16)); at = end }
      else if (next === "x") { text += String.fromCharCode(parseInt(rust.slice(at + 1, at + 3), 16)); at += 2 }
      else text += { n: "\n", t: "\t", r: "\r", 0: "\0" }[next] ?? next
    }
    at++
  } else return null
  if (isIndented) at = rust.slice(at).search(/[})]/) + at + 1
  return { text, end: at }
}

const pairs = []
const tests = [...rust.matchAll(/#\[test\]\s*fn (\w+)/g)]
for (const call of rust.matchAll(/\n\s+(minify_test|test|prefix_test|nesting_test|nesting_test_with_targets|css_modules_test|custom_media_test)\(/g)) {
  if (call.index < tests[0].index) continue
  const from = literal(call.index + call[0].length)
  const to = from && literal(from.end + 1)
  if (!to) continue
  let end = to.end
  for (let depth = 1; depth > 0; end++) depth += "({".includes(rust[end]) ? 1 : ")}".includes(rust[end]) ? -1 : 0
  const browsers = /Browsers \{(.*?)\}/s.exec(rust.slice(to.end, end))
  let targets = browsers ? [...browsers[1].matchAll(/(\w+): Some\(([^)]*)\)/g)].map(([, name, version]) => {
    const number = version.split("|").reduce((sum, part) => { const [a, by = 0] = part.split("<<").map(Number); return sum | a << by }, 0)
    return `${{ ios_saf: "ios" }[name] ?? name}${number >> 16}.${number >> 8 & 255}`
  }).join() : "esnext"
  if (call[1] === "nesting_test" || call[1] === "custom_media_test") targets = "chrome95"
  const bare = !to.text.includes("{") && !to.text.trim().startsWith("@")
  const whole = text => bare ? `.foo{color:${text}}` : text
  pairs.push({ kind: call[1], test: tests.findLast(x => x.index < call.index)[1].replace("test_", ""), targets, from: whole(from.text), to: whole(to.text) })
}

const folder = mkdtempSync(join(tmpdir(), "csspairs-"))
const results = new Map()
for (const targets of new Set(pairs.map(x => x.targets))) {
  let ids = pairs.keys().filter(i => pairs[i].targets === targets && new RegExp(only).test(pairs[i].test)).toArray()
  while (ids.length > 0) {
    rmSync(folder, { recursive: true })
    mkdirSync(folder)
    const nameOf = i => `p${i}${pairs[i].kind === "css_modules_test" ? ".module" : ""}.css`
    for (const i of ids) writeFileSync(join(folder, nameOf(i)), pairs[i].from)
    writeFileSync(join(folder, "index.html"), ids.map(i => `<link rel="stylesheet" href="${nameOf(i)}">`).join("\n"))
    try {
      execFileSync(binary, ["build", folder, "--css-target", targets], { stdio: "pipe" })
      const links = [...readFileSync(join(folder, "dist/index.html"), "utf8").matchAll(/href="([^"]+)"/g)]
      ids.forEach((i, k) => results.set(i, readFileSync(join(folder, "dist", links[k][1]), "utf8").trim()))
      break
    } catch (error) {
      // Some name files that are not there.
      const wrong = new Set([...`${error.stderr}`.matchAll(/p(\d+)(?:\.module)?\.css/g)].map(x => Number(x[1])))
      if (wrong.size === 0) throw error
      ids = ids.filter(i => !wrong.has(i))
    }
  }
}
rmSync(folder, { recursive: true })

const read = text => {
  try { return transform({ filename: "a.css", code: Buffer.from(text), minify: true, errorRecovery: true, drafts: { customMedia: true } }).code.toString() } catch { return text }
}
const counts = {}
for (const [i, ours] of results) {
  const { kind, test, from, to } = pairs[i]
  // The names of others begin with what makes them different, and ours end with it.
  const plain = kind === "css_modules_test" ? text => text.replace(/EgL3uq_([\w-]+)/g, "$1").replace(/_[a-z0-9]{5}(?![\w-])/g, "") : text => text
  const wanted = read(plain(to))
  const got = plain(ours)
  // The way back from the page: `url(/a)` was `url(a)`.
  const again = read(got.replaceAll("url(/", "url("))
  const result = got === wanted ? "same" : again !== wanted.replaceAll("url(/", "url(") ? "different" : got.length <= wanted.length ? "as short" : "longer"
  counts[kind] ??= { same: 0, "as short": 0, longer: 0, different: 0 }
  counts[kind][result]++
  if (isShown && (result === "different" || result === "longer")) console.log(`${test}: ${result}, ${pairs[i].targets}\n  ${from.replace(/\s+/g, " ").trim()}\n  ours   ${got}\n  wanted ${wanted}`)
}
console.table(counts)
console.log(`${results.size} of ${pairs.length} pairs`)
