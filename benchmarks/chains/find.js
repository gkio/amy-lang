const xs = Array.from({ length: 1000000 }, (_, i) => (i * 7919) & 0xFFFFF);
let total = 0;
const chain = () => xs.values().map(x => x * 3).filter(x => x % 2 === 0 || x < 0);
for (let round = 0; round < 200; round++) {
  xs[0] = -1 - round;
  xs[500000] = -1000 - round;
  xs[999999] = -2000 - round;
  total += chain().find(x => x < 0) ?? 0;
  total += chain().find(x => x < -2900 && x > -6000) ?? 0;
  total += chain().find(x => x < -6000) ?? 0;
  if (chain().some(x => x < -9000)) total++;
}
console.log(total);
