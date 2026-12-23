// See ends.amy. `finally` is the usual way. It does not run if the program calls `process.exit`.
import { writeSync } from "node:fs";
const now = Bun.nanoseconds;

function measure(name, items, work) {
  let check = 0;
  const warm = now() + 300_000_000;
  while (now() < warm) check = work();
  let line = "";
  for (let i = 0; i < 31; i++) {
    const start = now();
    check = work();
    line += ` ${(now() - start) / items}`;
  }
  console.log(`${name} ${check}${line}`);
}

const n = 100000;
const total = new Float64Array(1);
const bump = () => { total[0]++; };
const count = (work) => () => {
  total[0] = 0;
  for (let i = 0; i < n; i++) work();
  return total[0];
};
if (process.argv[2] === "scopes") {
  measure("ends.none", n, count(() => bump()));
  measure("ends.one", n, count(() => { try {} finally { bump(); } }));
  measure("ends.four", n, count(() => { try { try { try { try {} finally { bump(); } } finally { bump(); } } finally { bump(); } } finally { bump(); } }));
} else {
  try {
    writeSync(2, "now\n");
    throw new Error("on purpose");
  } finally {
    writeSync(2, "cleaned up\n");
  }
}
