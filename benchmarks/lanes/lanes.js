const F = Math.fround
function dotPlain(a, b) { let s = 0; for (let i = 0; i < a.length; i++) s += a[i] * b[i]; return s }
const s8 = new Float64Array(8)
function dotLanes(a, b) {
  s8.fill(0)
  for (let i = 0; i + 8 <= a.length; i += 8) for (let k = 0; k < 8; k++) s8[k] += a[i + k] * b[i + k]
  return s8[0] + s8[1] + s8[2] + s8[3] + s8[4] + s8[5] + s8[6] + s8[7]
}
function sumPlain(a) { let s = F(0); for (let i = 0; i < a.length; i++) s = F(s + a[i]); return s }
const s16 = new Float32Array(16)
function sumLanes(a) {
  s16.fill(0)
  for (let i = 0; i + 16 <= a.length; i += 16) for (let k = 0; k < 16; k++) s16[k] += a[i + k]
  let all = s16[0]
  for (let k = 1; k < 16; k++) all = F(all + s16[k])
  return all
}
function findPlain(a, x) { for (let i = 0; i < a.length; i++) if (a[i] === x) return i; return -1 }
function findLanes(a, x) {
  for (let i = 0; i + 64 <= a.length; i += 64) {
    let hit = 0
    for (let k = 0; k < 64; k++) hit |= a[i + k] === x ? 1 : 0
    if (hit !== 0) for (let k = 0; k < 64; k++) if (a[i + k] === x) return i + k
  }
  return -1
}
function mandelPlain(cr, ci) {
  let zr = 0, zi = 0, n = 0
  while (n < 100 && zr * zr + zi * zi <= 4) { const r = zr * zr - zi * zi + cr, ri = zr * zi; zi = ri + ri + ci; zr = r; n++ }
  return n
}
const cr = new Float64Array(4), zr = new Float64Array(4), zi = new Float64Array(4), count = new Int32Array(4), inside = new Int32Array(4)
function mandelLanes(x, dx, ci) {
  for (let k = 0; k < 4; k++) { cr[k] = x + dx * k; zr[k] = 0; zi[k] = 0; count[k] = 0; inside[k] = 1 }
  for (let n = 0; n < 100; n++) {
    let any = 0
    for (let k = 0; k < 4; k++) {
      const rr = zr[k] * zr[k], ii = zi[k] * zi[k]
      inside[k] = rr + ii <= 4 ? inside[k] : 0
      const ri = zr[k] * zi[k]
      zi[k] = ri + ri + ci
      zr[k] = rr - ii + cr[k]
      count[k] += inside[k]
      any |= inside[k]
    }
    if (any === 0) break
  }
  return count[0] + count[1] + count[2] + count[3]
}
const how = process.argv[2]
const a = new Float64Array(1024), b = new Float64Array(1024), f = new Float32Array(4096), bytes = new Uint8Array(65536)
let seed = 1n
const next = () => { seed = (seed * 1103515245n + 12345n) % 2147483648n; return Number(seed) }
for (let i = 0; i < 1024; i++) { const s = next(); a[i] = s / 2147483648; b[i] = (s % 1000) / 7 }
for (let i = 0; i < 4096; i++) f[i] = F(F(next() % 1000) / 3)
for (let i = 0; i < 65536; i++) bytes[i] = i % 200
bytes[65500] = 255
let total = 0
if (how.startsWith("dot")) for (let round = 0; round < 300000; round++) { a[round % 1024] += 0.5; total += how === "dot.plain" ? dotPlain(a, b) : dotLanes(a, b) }
if (how.startsWith("sum")) for (let round = 0; round < 100000; round++) { f[round % 4096] += 0.5; total += how === "sum.plain" ? sumPlain(f) : sumLanes(f) }
if (how.startsWith("find")) for (let round = 0; round < 10000; round++) { bytes[round] = round % 100; total += how === "find.plain" ? findPlain(bytes, 255) : findLanes(bytes, 255) }
if (how.startsWith("mandel")) {
  const dx = 3 / 1200
  for (let row = 0; row < 800; row++) {
    const y = row * (2 / 800) - 1
    for (let column = 0; column < 1200; column += 4) {
      const x = column * dx - 2
      if (how === "mandel.plain") for (let k = 0; k < 4; k++) total += mandelPlain(x + dx * k, y)
      else total += mandelLanes(x, dx, y)
    }
  }
}
console.log(total)
