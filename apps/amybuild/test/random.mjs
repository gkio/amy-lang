// Makes thousands of random programs small, and runs each before and after: they must do the same, in the same order.
//   amy build test/minify.amy -o /tmp/minify && node test/random.mjs /tmp/minify [programs] [seed]
import { spawnSync } from 'node:child_process'
import vm from 'node:vm'

const [tool, count = '4000', seed = '1'] = process.argv.slice(2)
let state = 0
const next = () => { state = (state + 0x6d2b79f5) | 0; let t = Math.imul(state ^ (state >>> 15), 1 | state); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296 }
const below = n => Math.floor(next() * n)
const pick = list => list[below(list.length)]

// Not here, since the minifier says that nobody does it: big whole numbers together with others, which fails, names used before their
// declaration, and asking a function for its own text or name.
// What the programs can use: `log` says what happens, `o` tells of each read, write and call of its parts.
const PRELUDE = `
const out = []; let steps = 0
Function.prototype.toString = () => 'fn'
const show = v => { try { return typeof v === 'function' ? 'fn' : typeof v === 'object' && v !== null ? JSON.stringify(v, (k, x) => typeof x === 'function' ? 'fn' : x === undefined ? 'undef' : typeof x === 'number' ? String(x) + (Object.is(x, -0) ? '-' : '') : typeof x === 'bigint' ? x + 'n' : x) : typeof v === 'string' ? JSON.stringify(v) : Object.is(v, -0) ? '-0' : String(v) } catch (e) { return 'cycle' } }
const step = () => { if (++steps > 3000) throw 'too long' }
const log = (...a) => { step(); if (out.length < 300) out.push(a.map(show).join()); return a[0] }
const id = v => { step(); return v }
const o = new Proxy({ a: 1, b: { c: 'x', d: null }, f(x) { log('f', this === o, x); return x }, n: null }, {
  get(t, k) { if (typeof k === 'string') log('get ' + k); return t[k] }, set(t, k, v) { log('set ' + String(k), v); t[k] = v; return true }, has(t, k) { log('has ' + String(k)); return k in t } })
`

let scopes, depth, inFunction, inLoop, inAsync, labels, serial
const visible = all => scopes.flatMap(s => s.names.filter(n => all || n.kind !== 'const'))
const name = () => { const v = visible(true); return v.length && next() < 0.93 ? pick(v).name : pick(['g1', 'g2']) }
const target = () => { const v = visible(false); return v.length ? pick(v).name : 'g1' }
const fresh = () => 'v' + serial++
const add = (kind, n, isFar) => { let i = scopes.length - 1; if (isFar) while (i > 0 && !scopes[i].isFunction) i--; scopes[i].names.push({ kind, name: n }); return n }
const inside = (isFunction, fn) => { scopes.push({ names: [], isFunction }); const r = fn(); scopes.pop(); return r }

const LITERALS = ['0', '1', '-1', '2', '3.5', '10', '1e21', '1000', '0.5', '""', '"a"', "'b\\'c'", '"it`s ${x}"', '"\\n"', '"\\u2028"', '"</script>"', 'true', 'false', 'null', 'undefined', 'NaN', 'Infinity', '`t`', '"length"', '"1"', '"__proto__"', "'\\x00'", '-0', 'void 0', '/a/g.source', '"\\0"', '255', '0x10', '"use strict"']
const BINARY = ['+', '+', '+', '-', '*', '/', '%', '&', '|', '^', '<<', '>>', '>>>', '==', '!=', '===', '!==', '===', '!==', '<', '>', '<=', '>=', '**', ',']
function expr(d = 3) {
  if (d <= 0 || next() < 0.18) return pick([name, name, name, () => pick(LITERALS)])()
  const e = () => expr(d - 1)
  switch (below(36)) {
    case 0: case 1: case 2: case 3: { const op = pick(BINARY); return op === '**' ? `((${e()}) ** (${e()}))` : `(${e()} ${op} ${e()})` }
    case 4: case 5: case 6: return `(${e()} ${pick(['&&', '||'])} ${e()})`
    case 7: return `((${e()}) ?? (${e()}))`
    case 8: case 9: case 10: return `(${e()} ? ${e()} : ${e()})`
    case 11: case 12: return `${pick(['!', '!!', '-', '+', '~', 'typeof ', 'void '])}(${e()})`
    case 13: case 14: return `(${target()} ${pick(['=', '=', '=', '+=', '-=', '&&=', '||=', '??=', '*='])} ${e()})`
    case 15: return `${pick(['++', '--'])}${target()}`
    case 16: return `${target()}${pick(['++', '--'])}`
    case 17: case 18: case 19: return `log(${e()})`
    case 20: return `id(${e()})`
    case 21: return `o.${pick(['a', 'b', 'n', 'zz'])}`
    case 22: return `o.f(${e()})`
    case 23: return `(o.${pick(['a', 'zz'])} ${pick(['=', '+=', '||=', '&&=', '??='])} ${e()})`
    case 24: return `[${e()}, ${e()}${pick(['', ', ...[' + e() + ']'])}]${pick(['', '', '[0]', '[1]', '.length', '.at(-1)'])}`
    case 25: return `({ a: ${e()}, ${name()}, "b-c": ${e()}${pick(['', ', ...{ q: ' + e() + ' }', ', get w() { return ' + e() + ' }', ', [' + e() + ']: 1'])} })${pick(['', '', '.a', '["b-c"]', '["a"]'])}`
    case 26: return '`' + pick(['', 'x', '\\n', "'"]) + '${' + e() + '}' + pick(['', '-', '"']) + '${' + e() + '}`'
    case 27: return `(${e()})?.${pick(['length', 'a', '[0]', 'toString?.()'])}`
    case 28: case 29: return arrow(d - 1)
    case 30: return `(${functionOf(pick(['', '', fresh()]), d - 1)})(${e()}, ${e()})`
    case 31: return `(${arrow(d - 1)})(${e()})`
    case 32: return `(typeof ${name()} === ${pick(['"undefined"', '"object"', '"number"', '"function"'])})`
    case 33: { const n = name(); return pick([`(${n} === null || ${n} === undefined)`, `(${n} !== null && ${n} !== void 0)`, `(${n} == null ? ${e()} : ${n})`, `(${n} === undefined ? ${e()} : ${n})`, `(${n} !== null && ${n} !== void 0 ? ${n} : ${e()})`]) }
    case 34: return `new (class ${pick(['', fresh()])} { x = ${e()}; #p = ${e()}; static s = ${e()}; get p() { return this.#p } m(a) { return this.x } })().${pick(['x', 'p', 'm(1)'])}`
    default: return `(${e()}, ${e()})`
  }
}
const saved = fn => { const was = [inFunction, inLoop, labels, depth]; inFunction = true; inLoop = 0; labels = []; depth++; const r = fn(); [inFunction, inLoop, labels, depth] = was; return r }
const parameters = () => { const all = []; for (let i = below(3); i >= 0; i--) { const v = next() < 0.15 ? ` = ${expr(1)}` : ''; all.push(add('let', fresh()) + v) }; if (next() > 0.12) return all; const v = expr(1); return [`{ a: ${add('let', fresh())} = ${v}, ...${add('let', fresh())} } = {}`] }
const arrow = d => inside(true, () => { const p = parameters(); return saved(() => next() < 0.5 ? `((${p.join(', ')}) => (${expr(d)}))` : `((${p.join(', ')}) => { ${body(1 + below(3))} })`) })
const functionOf = (n, d) => inside(true, () => { const p = parameters(); return saved(() => `function ${n}(${p.join(', ')}) { ${body(1 + below(4))}${next() < 0.1 ? ` return arguments.length` : ''} }`) })
const body = n => { let s = ''; for (let i = 0; i < n; i++) s += statement() + '\n'; return s }
const block = n => inside(false, () => `{ ${body(n)} }`)
const inner = () => next() < 0.6 ? block(1 + below(3)) : simple()
const loop = fn => { inLoop++; const r = fn(); inLoop--; return r }

function simple() {
  if (inFunction && next() < 0.3) return next() < 0.25 ? 'return;' : `return ${expr(2)};`
  if (inLoop && next() < 0.25) return labels.length && next() < 0.3 ? `${pick(['break', 'continue'])} ${pick(labels)};` : pick(['break;', 'continue;'])
  if (next() < 0.05) return `throw ${expr(1)};`
  return expr(3) + ';'
}
function statement() {
  if (depth > 4) return simple()
  depth++
  const done = s => { depth--; return s }
  switch (below(29)) {
    case 0: case 1: case 2: { const v = expr(3); return done(`let ${add('let', fresh())} = ${v};`) }
    case 3: case 4: { const v = expr(3); return done(`const ${add('const', fresh())} = ${v};`) }
    case 5: { const v = expr(2); return done(`var ${add('var', fresh(), true)} = ${v}, ${add('var', fresh(), true)};`) }
    case 6: { const n = add('let', fresh()); return done(`let ${n};`) }
    case 7: case 8: case 9: case 10: return done(`if (${expr(2)}) ${inner()}${next() < 0.45 ? ` else ${inner()}` : ''}`)
    case 11: return done(`if (${expr(2)}) ${inner()} else if (${expr(2)}) ${inner()} else ${inner()}`)
    case 12: return done(inside(false, () => { const i = fresh(); scopes.at(-1).names.push({ kind: 'const', name: i }); return `for (let ${i} = 0; ${i} < ${1 + below(4)}; ${i}++) ${loop(inner)}` }))
    case 13: return done(inside(false, () => { const i = fresh(); scopes.at(-1).names.push({ kind: 'let', name: i }); return `for (${pick(['const', 'let', 'var'])} ${i} ${pick(['of [1, "x", null]', 'in { a: 1, b: 2 }'])}) ${loop(inner).replace(new RegExp(`\\b${i} *([-+*&|?]*=)(?!=)|(\\+\\+|--)${i}\\b|\\b${i}(\\+\\+|--)`, 'g'), m => m.includes('=') ? `g1 ${m.replace(i, '').trim()}` : 'g1')}` }))
    case 14: { const i = add('const', fresh()); return done(`let ${i} = 0; while (${i}++ < ${1 + below(3)}) ${loop(inner)}`) }
    case 15: { const i = add('const', fresh()); return done(`let ${i} = 0; do ${loop(inner)} while (${i}++ < ${1 + below(3)});`) }
    case 16: { const label = 'L' + serial++; labels.push(label); const s = inside(false, () => { const i = fresh(); return `${label}: for (let ${i} = 0; ${i} < 2; ${i}++) ${loop(inner)}` }); labels.pop(); return done(s) }
    case 17: return done(`switch (${expr(1)}) { ${inside(false, () => { let s = ''; const at = below(4); for (let i = 0; i < 1 + below(3); i++) { s += `case ${pick(LITERALS)}: `; inLoop += 0; s += expr(2) + ';' + (next() < 0.6 ? ' break;' : '') + '\n'; if (i === at) s += `default: ${expr(2)}; ${next() < 0.5 ? 'break;' : ''}\n` } return s })} }`)
    case 18: return done(`try ${block(2)} ${next() < 0.75 ? inside(false, () => { const p = next() < 0.6 ? add('let', fresh()) : ''; return `catch ${p ? `(${p}) ` : ''}{ ${body(1 + below(2))} }` }) + (next() < 0.25 ? ` finally { ${expr(2)}; }` : '') : `finally { ${expr(2)}; }`}`)
    case 19: case 20: { const n = add('var', fresh(), true); return done(scopes.at(-1).isFunction ? functionOf(n, 2) : `var ${n} = ${functionOf('', 2)};`) }
    case 21: return done(block(1 + below(3)))
    case 22: { const n = fresh(); const s = `class ${n} ${pick(['', '', `extends Array `])}{ static s = ${expr(1)}; a(x) { return ${expr(1)} } static { ${expr(2)}; } }`; add('const', n); return done(s) }
    case 23: { const v = [expr(2), expr(1)]; return done(`${pick(['let', 'const', 'var'])} { a: ${add('const', fresh())} = ${v[1]}, length: ${add('const', fresh())} } = Object(${v[0]});`) }
    case 24: { const v = [expr(1), expr(1)]; return done(`let [${add('let', fresh())}, ${add('let', fresh())} = ${v[1]}] = [${v[0]}];`) }
    case 26: { const v = scopes.flatMap(s => s.names.filter(n => n.kind === 'const')); return done(v.length ? `try { ${pick(v).name} = ${expr(1)}; } catch (e) { log(e.name); }` : simple()) }
    // An object that gets fields one after the other, and that somebody may look at or not.
    case 25: {
      const n = add('const', fresh())
      const put = () => `${n}.${pick(['x', 'x', 'y'])} = ${expr(1)}`
      const some = d => d <= 0 || next() < 0.3 ? put() : pick([() => `${expr(1)} ? (${some(d - 1)}) : (${some(d - 1)})`, () => `${expr(1)} && (${some(d - 1)})`, () => `${put()}, ${some(d - 1)}`])()
      let s = `const ${n} = ${pick(['{}', '{ x: 0 }', '() => 1'])};\n`
      for (let i = below(3); i >= 0; i--) s += next() < 0.7 ? `${some(3)};\n` : `if (${expr(1)}) { ${some(2)}; } else { ${some(2)}; }\n`
      return done(s + pick(['', '', `g1 = ${n};`, `log(${n});`, `log(${n}.x);`, inFunction ? `return ${n};` : '']))
    }
    default: return done(simple())
  }
}
function program(i) {
  state = Number(seed) * 1000003 + i; scopes = [{ names: [], isFunction: true }]; depth = 0; inFunction = false; inLoop = 0; labels = []; serial = 0
  // At the top of a module, a declaration becomes another one.
  if (i % 4 === 0) return body(4 + below(8)) + `log(${visible(true).slice(0, 6).map(v => v.name).join(', ')});\n`
  // Inside of a function, everything may get another name or go.
  let s = 'function main(p, q) {\n'
  inFunction = true; scopes.push({ names: [{ kind: 'let', name: 'p' }, { kind: 'let', name: 'q' }], isFunction: true })
  s += body(3 + below(8)) + `log(${visible(true).slice(0, 6).map(v => v.name).join(', ')});\n}\n`
  scopes.pop(); inFunction = false
  return s + 'main(1, "q"); main(null); main({ a: 2 }, [3]);\n'
}
function run(code) {
  const context = vm.createContext({ g1: 1, g2: 'g' })
  try {
    return vm.runInContext(`'use strict';(() => { ${PRELUDE}\n let error = ''; try { (() => { ${code}\n })() } catch (e) { error = e instanceof Error ? e.name : 'threw ' + show(e) } return out.join('|') + '#' + error + '#' + show(g1) + show(g2) })()`, context, { timeout: 2000 })
  } catch (e) { return e.name + ': ' + e.message }
}

// The first thing that is not the same.
function differ(a, b) {
  const [x, y] = [a.split('|'), b.split('|')]
  let i = 0
  while (x[i] === y[i]) i++
  return `--- before\n${x.slice(i - 2 < 0 ? 0 : i - 2, i + 4).join('|')}\n--- after\n${y.slice(i - 2 < 0 ? 0 : i - 2, i + 4).join('|')}`
}

// Whether a program does something else when it is small. `null` if it says nothing.
function check(text, small) {
  const a = run(text)
  // Names that are used too early, and programs that never end, say nothing about others.
  if (/^SyntaxError|#ReferenceError#|before initialization|too long|timed out/.test(a)) return null
  const b = run(small)
  return a === b ? '' : differ(a, b)
}
function shrink(programs) {
  const done = spawnSync(tool, { input: programs.join('\0'), maxBuffer: 1 << 28 })
  if (done.status !== 0) { console.log('the tool failed', done.stderr.toString().slice(0, 2000)); process.exit(1) }
  return done.stdout.toString().split('\0')
}
// The same mistake in less text: leaves out lines and what stands in brackets, as long as it stays.
function reduce(text) {
  for (let i = 0; i < 60; i++) {
    const tries = new Set()
    const open = []
    for (let at = 0; at < text.length; at++) {
      if ('([{'.includes(text[at])) open.push(at)
      if (!')]}'.includes(text[at]) || !open.length) continue
      const from = open.pop()
      const [before, inner, after] = [text.slice(0, from), text.slice(from + 1, at), text.slice(at + 1)]
      for (const other of ['', '0', inner, text[from] + text[at], ...inner.split(/ (?:[-+*/%&|^<>=!?:,]+) /).map(x => `(${x})`)]) if (other.length < at + 1 - from) tries.add(before + other + after)
    }
    const lines = text.split('\n')
    lines.forEach((_, n) => { for (const size of [1, 2, 4, 8, 16]) tries.add([...lines.slice(0, n), ...lines.slice(n + size)].join('\n')) })
    const all = [...tries].sort((a, b) => a.length - b.length).filter(x => { try { new vm.Script(`'use strict';(() => {${x}\n})`); return true } catch { return false } })
    let better
    for (let from = 0; from < all.length && !better; from += 200) {
      const some = all.slice(from, from + 200), small = shrink(some)
      better = some.find((x, n) => check(x, small[n]))
    }
    if (!better) break
    text = better
  }
  return text
}

const wrong = []
let skipped = 0, before = 0, after = 0
const total = Number(count)
for (let from = 0; from < total; from += 1000) {
  const programs = Array.from({ length: Math.min(1000, total - from) }, (_, i) => program(from + i))
  const small = shrink(programs)
  programs.forEach((text, i) => {
    before += text.length; after += small[i].length
    const found = check(text, small[i])
    if (found === null) skipped++
    else if (found) wrong.push(text)
  })
}
for (const text of wrong.sort((a, b) => a.length - b.length).slice(0, 3)) {
  const least = reduce(text), [small] = shrink([least])
  console.log(`--- program\n${least}\n--- small\n${small}\n${check(least, small)}`)
}
console.log(`${total} programs, ${wrong.length} differ, ${skipped} say nothing, ${before} bytes became ${after}`)
process.exit(wrong.length ? 1 : 0)
