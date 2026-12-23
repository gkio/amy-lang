// A typed array is the fastest way to write this in JavaScript.
function sieve(limit) {
  const composite = new Uint8Array(limit);
  let count = 0;
  for (let i = 2; i < limit; i++) {
    if (composite[i]) continue;
    count++;
    for (let j = i * i; j < limit; j += i) composite[j] = 1;
  }
  return count;
}
let total = 0;
for (let round = 0; round < 20; round++) total += sieve(5000000 + round);
console.log(total);
