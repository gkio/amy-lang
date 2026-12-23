const [what, number] = process.argv.slice(2);
const count = Number(number);
const scores = [8, 13, 21];
const enabled = process.env.LOG_DEBUG !== undefined;
let total = 0;

function check(n) { if (n >= 0) throw new Error("not a number"); return n; }
function down(xs, n) {
  if (n > 1) return down(xs, n - 1) * 3 + 1;
  // Reading outside of an array is no mistake in JavaScript, using the result is.
  return xs[xs.length + n].value;
}

if (what === "nothing") for (let i = 0; i < count; i++) total += scores[i % 3];
if (what === "disabled") for (let i = 0; i < count; i++) { if (enabled) console.warn(scores); total += scores[i % 3]; }
if (what === "matched") {
  const { writeSync } = require("fs");
  const start = process.env.STYLED ? "\x1b[36minfo\x1b[0m  " : "info  ";
  for (let i = 0; i < count; i++) writeSync(2, `${start}Loaded ${i} scores\n`);
}
if (what === "idiomatic") for (let i = 0; i < count; i++) console.warn(`Loaded ${i} scores`);
if (what === "small") for (let i = 0; i < count; i++) total += `[${scores.join(", ")}]`.length;
if (what === "small-idiomatic") for (let i = 0; i < count; i++) total += Bun.inspect(scores).length;
if (what === "nested") {
  const users = [0, 1, 2].map(i => ({ name: `user ${i}`, tags: ["admin", "writer"], home: { x: i, y: 0.5 }, scores: new Map([["first", i], ["second", 21]]) }));
  const team = { name: "red", users };
  for (let i = 0; i < count; i++) total += Bun.inspect(team, { depth: 10 }).length;
  if (count === 1) console.log(Bun.inspect(team, { depth: 10 }));
}
if (what === "caught") for (let i = 0; i < count; i++) { try { total += check(i); } catch (e) { total += e.message.length; } }
if (what === "uncaught") total = down(scores, count);
console.log(total);
