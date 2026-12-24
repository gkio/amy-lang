// An object as a key is only found by the same object, so this needs a text, as is usual in JavaScript.
const visits = new Map();
let s = 1;
for (let i = 0; i < 4000000; i++) {
  // The lowest 31 bits are the same as those of the exact product.
  s = (Math.imul(s, 1103515245) + 12345) & 0x7fffffff;
  const key = `${(s >> 8) % 200},${(s >> 16) % 200}`;
  visits.set(key, (visits.get(key) ?? 0) + 1);
}
let sum = 0;
for (let x = 0; x < 200; x++) for (let y = 0; y < 200; y++) sum += (visits.get(`${x},${y}`) ?? 0) * (x * 3 + y);
console.log(`${visits.size} ${sum}`);
