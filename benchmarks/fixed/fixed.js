function digits(n) {
  const buffer = new Uint8Array(24);
  let at = 24, rest = n;
  while (true) {
    at -= 1;
    buffer[at] = rest % 10 + 48;
    rest = Math.floor(rest / 10);
    if (rest === 0) break;
  }
  let sum = 0;
  for (let i = at; i < 24; i++) sum = sum * 3 + buffer[i] - 48;
  return sum % 65536;
}
let total = 0;
for (let i = 0; i < 30000000; i++) total += digits(i * 7919);
console.log(total);
