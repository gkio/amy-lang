const words = [];
for (let i = 0; i < 3000000; i++) words.push(`user-${i % 1000}:${i}`);
let bytes = 0, matches = 0;
for (const word of words) {
  bytes += word.length;
  if (word.slice(0, 7) === "user-42") matches++;
}
console.log(`${bytes} ${matches}`);
