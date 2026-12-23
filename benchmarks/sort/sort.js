function quicksort(xs, low, high) {
  if (low >= high) return;
  const pivot = xs[(low + high) >> 1];
  let i = low, j = high;
  while (i <= j) {
    while (xs[i] < pivot) i++;
    while (xs[j] > pivot) j--;
    if (i <= j) { const t = xs[i]; xs[i] = xs[j]; xs[j] = t; i++; j--; }
  }
  quicksort(xs, low, j);
  quicksort(xs, i, high);
}
const xs = [];
let seed = 42;
for (let i = 0; i < 5000000; i++) {
  seed = (seed * 16807) % 2147483647;
  xs.push(seed);
}
quicksort(xs, 0, xs.length - 1);
let check = 0;
for (let i = 0; i < xs.length; i += 1000) check = (check * 31 + xs[i]) % 1000000007;
console.log(check);
