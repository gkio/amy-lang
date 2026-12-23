import { readFileSync } from "fs";

const text = readFileSync(process.argv[2], "latin1");

let found = 0;
let at = text.indexOf("the");
while (at >= 0) {
  found++;
  at = text.indexOf("the", at + 1);
}
console.log(found);

console.log(text.replaceAll("an", "the").length);

const words = text.slice(0, 20000000).split(" ");
let longest = 0;
for (const word of words) if (word.length > longest) longest = word.length;
console.log(words.length);
console.log(longest);
