// Checks a map of maps.amy with `@jridgewell/trace-mapping`: `node maps.cjs OUT`. Each mark has to lead to the same text on both sides, or belongs to new code.
const fs = require("fs"), { TraceMap, eachMapping, sourceContentFor } = require("@jridgewell/trace-mapping");
const out = fs.readFileSync(process.argv[2], "utf8"), map = new TraceMap(fs.readFileSync(process.argv[2] + ".map", "utf8"));
const lines = out.split("\n"), from = sourceContentFor(map, "source.js").split("\n");
let same = 0, none = 0, other = 0, bad = 0; const seen = {};
const token = s => (s.match(/^([\w$\\\u0080-\uffff]+|[^\s\w$]|\s)/) || [""])[0];
eachMapping(map, m => {
  if (m.source == null) { none++; return; }
  const a = lines[m.generatedLine - 1].slice(m.generatedColumn), b = from[m.originalLine - 1].slice(m.originalColumn);
  if (a === "" || b === "") { bad++; if (bad < 5) console.log("outside", m); return; }
  if (token(a) === token(b)) same++; else { other++; const k = token(a) + " <- " + token(b); seen[k] = (seen[k] || 0) + 1; }
});
console.log({ same, new: other, none, bad }, Object.entries(seen).sort((a, b) => b[1] - a[1]).slice(0, 7).map(x => x.join(" ")).join(" | "));
