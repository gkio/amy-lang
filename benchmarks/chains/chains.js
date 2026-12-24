const [n, rounds, how] = process.argv.slice(2);
const xs = Array.from({ length: +n }, (_, i) => (i * 7919) & 0xFFFF);
let total = 0;
for (let r = 0; r < +rounds; r++) {
  xs[0] = r;
  const from = how === "lazy" ? xs.values() : xs;
  total += from.map(x => x * 3).filter(x => x % 2 === 0).reduce((s, x) => s + x, 0);
}
console.log(total);
