"use strict"
// Each line can be written shorter, or looks as if it could. It says what it finds, and must say the same afterwards.
const out = []
const log = (...x) => { out.push(x.map(v => typeof v === 'function' ? 'fn' : JSON.stringify(v)).join(' ')) }
let n = 0
const hit = (v) => { n++; return v }
// if / else / dangling
function dangle(a, b) { if (a) { if (b) { log('ab') } } else { log('not a') } }
dangle(1, 1); dangle(1, 0); dangle(0, 1)
function dangle2(a, b) { if (a) { for (const x of [1]) if (b) log('in', x) } else log('else') }
dangle2(1, 0); dangle2(0, 0); dangle2(1, 1)
function early(a) { if (a === 1) return 'one'; if (a === 2) { return 'two' } return a, 'many' }
log(early(1), early(2), early(3))
function early2(a) { if (a) { log('x'); return 1 } return 2 }
log(early2(0), early2(1))
function early3(a) { if (a) return; return 5 }
log(early3(1) === undefined, early3(0))
function both(a) { if (a) { return { a } } else { return [a] } }
log(both(1), both(0))
function chain(a) { if (a == 1) { return 1 } else if (a == 2) { return 2 } else { return 3 } }
log(chain(1), chain(2), chain(3))
function assigns(a) { let r; if (a) r = 1; else r = 2; return r }
log(assigns(1), assigns(0))
function seq(a) { let r = 0; if (a) { r += 1; r *= 5 } else { r -= 1; r *= 7 } return r }
log(seq(1), seq(0))
// arrows
const obj = () => { return { a: 1 } }
const fun = () => { return function () { return 1 } }
const call = () => { return function () { return 1 }() }
const objProp = () => { return { a: 7 }.a }
const one = (a) => { return a + 1 }
const def = (a = 1) => { return a }
const des = ({ a }) => { return a }
const rest = (...a) => { return a }
const asy = async (a) => { return a }
const asy2 = async(a) => { return await a }
const none = () => { }
const comma = (a) => { return hit(a), a * 2 }
const cond = (a) => { if (a) { return 1 } return 2 }
const cond2 = (a) => { log('c'); if (a) return { b: a }; return [a] }
const nested = (a) => (b) => { return a - (b - 1) }
const comment = (a /* => */) /* x */ => { /* y */ return a /* z */ }
log(obj(), fun()(), call(), objProp(), one(1), def(), des({ a: 3 }), rest(1, 2), none(), comma(4), cond(0), cond(1), cond2(1), cond2(0), nested(5)(3), comment(9))
log(typeof asy(1).then, typeof asy2(1).then)
// parentheses
log((1 + 2) * 3, 1 + (2 * 3), 1 - (2 - 3), (1 - 2) - 3, 2 ** (3 ** 2), (2 ** 3) ** 2, (-2) ** 2, 8 / (4 / 2), (8 / 4) / 2, 5 % (3 % 2))
log('a' + (1 + 2), ('a' + 1) + 2, 1 + (2 + 'a'))
log((1, 2), [(1, 2), 3], (hit(0) || 1) && 2, hit(0) || (1 && 2), (null ?? 1) || 2, null ?? (0 || 3), (0 || null) ?? 4)
log((() => 1)(), (function () { return 2 })(), new (class { a = 1 })().a, new (hit(Date))(0).getTime(), (new Date(0)).getTime(), new Date(0).getTime())
log((a => a)(1), typeof (() => {}), typeof (1 + 1), !(1 && 0), -(-1), +(+'1'), - -1, 1 - -1, 1 + +1, !(!1))
let i = 1; log(i++ + ++i, i-- - --i, i + (+i), i - (-i), -(i++))
log((1).toString(), 1.0.toFixed(1), 1000 .toString(), 1000.5.toString(), 0.5.toString(), 1000000, 0.25, 1500, 5e3, 100000000000, true.toString(), false + '', (true)['toString'](), true ? 1 : 0)
log((i ? 1 : 0) ? 2 : 3, i ? (0 ? 1 : 2) : 3, (i = 4) ? i : 0, (i = 5, i))
const o = { 'a': 1, 'b-c': 2, '1a': 3, '1': 4, 'class': 5, ['d']: 6, "get": 7, '__proto__x': 8, 'ü': 9, true: 10 }
log(o['a'], o['b-c'], o['1a'], o['1'], o['class'], o['d'], o?.['a'], o['ü'], o.true, o[true], (o)['get'], ({ 'x': 1 })['x'])
const proto = { '__proto__': { inherited: 1 }, own: 2 }; log(proto.inherited, Object.keys(proto))
const proto2 = { ['__proto__']: 1 }; log(Object.keys(proto2))
class K { 'x' = 1; 'constructor'() { this.y = 2 } static 'z' = 3; get 'g'() { return 4 } ['h']() { return 5 } }
log(new K(), K.z, new K().g, new K().h())
const { 'a': da, 'b-c': db } = o; log(da, db)
// typeof
log(typeof nope === 'undefined', typeof nope !== 'undefined', 'undefined' == typeof nope, 'undefined' != typeof nope, typeof i === 'number', typeof i !== 'number', 'number' === typeof i, typeof log == 'undefined', typeof null === 'undefined', typeof '' === 'undefined', typeof true === 'undefined', typeof 1n === 'undefined', typeof Symbol() === 'undefined')
// new
log(new Array().length, new Array(3).length, new Map().size, new (Map)().size, new Date().constructor === Date, (new Array)[0] === undefined, new (o.a ? Map : Set)().size, typeof new Map()['size'], new K()?.y)
// commas
log([1, 2, ], [1, , ].length, [, ].length, [, , ].length, [[1, ], ], ((a, b, ) => a + b)(1, 2, ), { a: 1, }, `x, ${[1, 2, ]}, y, `, 'a, ]', /, ]/.source, (({ a, }) => a)({ a: 5, }), [...[1, ], ])
// loops
for (var q = ('a' in o); q; q = false) log('q', q)
for (let z = 0, w = ([1].includes(1)); z < 1; z++) { log(z, w) }
for (let z = 0; z < 2; z++) { const y = z; log(y) }
for (let z = 0; z < 2; z++) { log(z); hit(z) }
for (const x of [1, 2]) { if (x == 1) { continue } log(x) }
for (const x in { a: 1 }) { log(x) }
let w1 = 3; while (w1) { w1-- } while (w1 < 2) { w1++; hit(1) } log(w1)
do { w1-- } while (w1 > 0); log(w1)
do { if (w1) break; else w1 = 9 } while (0); log(w1)
do { w1++; w1++ } while (w1 < 12); log(w1)
for (; ;) { break }
lab: for (const a of [1, 2]) { for (const b of [1, 2]) { if (b == 2) continue lab; log(a, b) } }
// blocks and scope
{ let s = 1; { let s = 2; log(s) } log(s) }
if (i) { let s = 5; log(s) }
if (i) { const s = 6 } else { log('no') }
if (i) { function hoisted() { return 1 } log(hoisted()) }
if (i) { class C { }; log(typeof C) }
if (i) var vv = 3; log(vv)
if (!i) log('n'); else log('y')
if (!i) { log('n') }
if (!(i && 0)) { log('y') }
if (i, 0) log('n')
if (i = 0) log('n'); i = 1
if (i) { log(1); log(2) }
if (i) ({ a } = { a: 3 }); var a; log(a)
if (i) { } else { log('n') }
if (i) ; else log('n')
if (!i) { } log('after')
if (i ?? 0) log('coalesce'); if (!(i ?? 0)) log('no')
if (i || 0) log('either'); if (i ? 1 : 0) log('cond')
if (i) i = 2, log(i); if (i) i ??= 3; if (i) i ? log('t') : log('f'); if (i) i ?? log('no')
function v() { if (n) { log('v1') } if (n) return void 0; log('v2') } v()
function thr(a) { if (a) { throw new Error('x') } return 1 } try { thr(1) } catch (e) { log(e.message) } log(thr(0))
function t2(a) { try { if (a) return 1; return 2 } finally { log('fin') } } log(t2(1), t2(0))
switch (i) { case 1: { log('one') } case 2: { const k = 'two'; log(k) } case (3): log('three'); break; default: log('def') }
switch (3) { case 3: const c1 = 1; const c2 = 2; log(c1, c2) }
function sw(a) { switch (a) { case 1: if (a) return 'x'; return 'y'; case 2: return 'z' } return 'd' } log(sw(1), sw(2), sw(3))
// declarations
const d1 = 1; const d2 = 2; let l1; let l2 = 3; var v1; var v2 = 5
log(d1, d2, l1, l2, v1, v2)
function decl() { const a = 1; const { b } = { b: 2 }; const [c] = [3]; let d = 4; const e = 5; const f = 6; return [a, b, c, d, e, f] } log(decl())
// async, generators, templates
async function* gen() { yield (1, 2); yield* [3]; const r = await (0, 4); yield (r) }
function* g2() { const a = yield (1); log('got', a); return (a) }
const gi = g2(); gi.next(); log(gi.next(8))
log(`${(1, 2)}${(3)}a${`x${i}`}`, String.raw`\n${(1)}`, `a${1}` + `b`, (`x`)['length'], (`x`).length)
// comma, void, delete, in, instanceof, optional chains
log(void 0 === undefined, delete o.a, 'b-c' in o, !('zz' in o), !(o instanceof K), (o?.x)?.y, (o?.q)?.z?.w, (o.nothing?.a.b) === undefined)
try { log((o.nothing?.a).b) } catch (e) { log('threw') }
log((hit)(1), (0, o.b)?.x, (o.f = function () { return this === o })(), (o.f)(), (0, o.f)(), (o['f'])())
const { length } = 'abc'; log(length, (length) => 1)
log(((a, b) => a + b)(1, 2), (async () => 1)() instanceof Promise, ((a) => { return a })(5), (() => ({}))(), (() => [])(), (() => { return ({ a: 1 }) })())
var let_ = 1; log(let_); async_: { break async_ }
var async = (x) => x; log(async(1)); (async)(2); (async)
x = 5; var x; log(x);
[1].forEach(x => { log(x) });
(function () { log('iife') })();
(() => { log('iife2') })()
!function () { log('bang') }()
;`t`.length
log(/[/]\/\(/.source, 1 / 2 / 4, i++ / 2, (i) / 2 / 1, i-- / 2)
const html = a => a; html`x${(1, 2)}`; if (typeof window !== 'undefined') { log('w') }
label: if (i) { if (n) break label; log('no') }
if (n) { try { log(1) } catch { } }
if (n) while (0) { } else log('no')
if (n) if (i) log('i'); else log('else i')
if (n) { if (i) log('i') } else log('else n')
if (n) { if (i) log('i'); else log('z') } else log('else n')
for await (const y of gen()) log('gen', y)
log(n)
globalThis.result = out
console.log(out.join('\n'))

// Names that are free again are used again, but never where somebody can still see the old one.
const scopes = (first, second = () => first) => {
  const seen = []
  { let one = 1; seen.push(one) }
  { let two = 2; var late = () => two; seen.push(two) }
  for (let i = 0; i < 3; i++) { const own = i * 2; seen.push(() => own + i) }
  try { throw 5 } catch (error) { let inner = error + 1; seen.push(() => inner + error) }
  switch (first) { case 7: let chosen = 8; seen.push(chosen) }
  if (first) { hoisted = 9; var hoisted; seen.push(function self(n) { return n ? self(n - 1) + hoisted : 0 }(2)) }
  { const third = 3; seen.push((other = third) => { const deep = other; return [deep, third, late()] }) }
  return [...seen.map((one) => typeof one == 'function' ? one() : one), second()]
}
console.log(JSON.stringify(scopes(7)))
