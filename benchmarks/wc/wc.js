import { readFileSync } from "fs";

function count(text) {
  const counts = { lines: 0, words: 0, bytes: text.length };
  let inWord = false;
  for (let i = 0; i < text.length; i++) {
    const byte = text[i];
    if (byte === 10) counts.lines++;
    const space = byte === 32 || (byte >= 9 && byte <= 13);
    if (inWord && space) counts.words++;
    inWord = !space;
  }
  if (inWord) counts.words++;
  return counts;
}

let failed = false;
for (const path of process.argv.slice(2)) {
  let text;
  try {
    // Bytes, not a string: decoding to UTF-16 first would only make this slower.
    text = readFileSync(path);
  } catch {
    console.log(`${path}: cannot be read`);
    failed = true;
    continue;
  }
  const { lines, words, bytes } = count(text);
  console.log(`${lines} ${words} ${bytes} ${path}`);
}
if (failed) process.exit(1);
