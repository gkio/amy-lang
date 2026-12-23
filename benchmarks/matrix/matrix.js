// Multiplies arrays of arrays, with the loops as they are usually written.
function matrix(n, x) {
  return Array.from({ length: n }, () =>
    Int32Array.from({ length: n }, () => ((x = (Math.imul(x, 1103515245) + 12345) | 0) >> 16) & 1023),
  );
}

function multiply(a, b, c, n) {
  for (let i = 0; i < n; i++)
    for (let k = 0; k < n; k++)
      for (let j = 0; j < n; j++) c[i][j] += Math.imul(a[i][k], b[k][j]);
}

const n = 512;
const a = matrix(n, 1);
const b = matrix(n, 2);
const c = Array.from({ length: n }, () => new Int32Array(n));
for (let round = 0; round < 4; round++) multiply(a, b, c, n);
let sum = 0;
for (const row of c) for (const x of row) sum += x;
console.log(String(sum));
