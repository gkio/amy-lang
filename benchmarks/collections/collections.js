const key = i => i * 2654435761 % 4294967296;
const now = () => Number(process.hrtime.bigint());
function measure(name, items, prepare, work) {
  let best = Infinity, check = 0;
  for (let round = 0; round < 7; round++) {
    const state = prepare();
    const start = now();
    check = work(state);
    const time = now() - start;
    if (time < best) best = time;
  }
  console.log(`${name} ${check} ${best / items}`);
}
function maps(name, keys, others, n) {
  const times = n < 1000 ? 100000 / n : n < 100000 ? 20 : 1, all = n * times, map = new Map();
  measure(`${name} add ${n}`, all, () => {}, () => {
    let sum = 0;
    for (let t = 0; t < times; t++) { const fresh = new Map(); for (let i = 0; i < n; i++) fresh.set(keys[i], i); sum += fresh.size; }
    return sum;
  });
  for (let i = 0; i < n; i++) map.set(keys[i], i);
  measure(`${name} find ${n}`, all, () => {}, () => { let sum = 0; for (let t = 0; t < times; t++) for (let i = 0; i < n; i++) sum += map.get(keys[(i * 7919 + 13) % n]) ?? 0; return sum; });
  measure(`${name} miss ${n}`, all, () => {}, () => { let sum = 0; for (let t = 0; t < times; t++) for (let i = 0; i < n; i++) if (map.has(others[(i * 7919 + 13) % n])) sum++; return sum; });
  measure(`${name} update ${n}`, all, () => {}, () => { for (let t = 0; t < times; t++) for (let i = 0; i < n; i++) { const at = (i * 7919 + 13) % n; map.set(keys[at], (map.get(keys[at]) ?? 0) + 1); } return map.size; });
  measure(`${name} walk ${n}`, all, () => {}, () => { let sum = 0; for (let t = 0; t < times; t++) for (const [, value] of map) sum += value; return sum % 1000; });
  let full = [];
  measure(`${name} delete ${n}`, all, () => {
    full = [];
    for (let t = 0; t < times; t++) { const fresh = new Map(); for (let i = 0; i < n; i++) fresh.set(keys[i], i); full.push(fresh); }
  }, () => { let sum = 0; for (let t = 0; t < times; t++) for (let i = 0; i < n; i++) if (full[t].delete(keys[(i * 7919 + 13) % n])) sum++; return sum; });
}
function freshKeys(keys, n) {
  const times = n < 1000 ? 100000 / n : n < 100000 ? 20 : 1, map = new Map(), starts = [];
  let length = 0;
  for (let i = 0; i < n; i++) { map.set(keys[i], i); starts.push(length); length += keys[i].length; }
  starts.push(length);
  const all = keys.join("");
  measure(`text find new ${n}`, n * times, () => {}, () => { let sum = 0; for (let t = 0; t < times; t++) for (let i = 0; i < n; i++) { const at = (i * 7919 + 13) % n; sum += map.get(all.slice(starts[at], starts[at + 1])) ?? 0; } return sum; });
}
const [what, size] = process.argv.slice(2), n = Number(size);
if (what == "numbers" || what == "texts") {
  const keys = [], others = [];
  for (let i = 0; i < n; i++) { keys.push(key(i)); others.push(key(i + n)); }
  if (what == "numbers") maps("number", keys, others, n);
  else {
    const texts = keys.map(k => `key${k}`);
    maps("text", texts, others.map(k => `key${k}`), n);
    freshKeys(texts, n);
  }
} else {
  const numbers = [];
  for (let i = 0; i < n; i++) numbers.push(key(i));
  measure(`map ${n}`, n, () => numbers.slice(), numbers => { const xs = numbers.map(x => x * 3 + 1); return xs[n - 1] + xs.length; });
  measure(`filter ${n}`, n, () => numbers.slice(), numbers => numbers.filter(x => x % 3 == 0).length);
  measure(`reduce ${n}`, n, () => numbers.slice(), numbers => numbers.reduce((sum, x) => sum + x, 0) % 1000);
  measure(`chain ${n}`, n, () => numbers.slice(), numbers => numbers.map(x => x * 3 + 1).filter(x => x % 2 == 0).reduce((sum, x) => sum + x, 0) % 1000);
  measure(`texts ${n}`, n, () => numbers.slice(), numbers => numbers.map(x => `n${x}`).filter(x => x.length > 10).length);
  let xs;
  measure(`sort numbers ${n}`, n, () => { xs = numbers.slice(); }, () => { xs.sort((a, b) => a - b); return xs[Math.floor(n / 2)]; });
  const players = numbers.map(x => ({ id: x, score: x % 1000, name: `player${x}` }));
  let ps;
  measure(`sort structs ${n}`, n, () => { ps = players.map(p => ({ ...p })); }, () => { ps.sort((a, b) => a.score - b.score); return ps[Math.floor(n / 2)].id; });
  measure(`sort by name ${n}`, n, () => { ps = players.map(p => ({ ...p })); }, () => { ps.sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0); return ps[Math.floor(n / 2)].id; });
}
