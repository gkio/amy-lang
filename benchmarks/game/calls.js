// See calls.amy. bun:ffi cannot call variadic functions, so there is no `calls.variadic`. Numbers are doubles, which
// are exact here, since `i64` would make every one of them a BigInt.
import { dlopen, JSCallback, ptr } from "bun:ffi";

const { symbols } = dlopen(process.argv[2], {
  add: { args: ["i64_fast", "i64_fast"], returns: "i64_fast" },
  sum_fixed: { args: ["i64_fast", "f64", "i64_fast", "f64"], returns: "i64_fast" },
  visit: { args: ["i64_fast", "function", "ptr"], returns: "void" },
});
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
measure("calls.fixed", n, () => {
  let total = 0;
  for (let i = 0; i < n; i++) total = Number(symbols.add(total, i));
  return total;
});
measure("calls.shim", n, () => {
  let total = 0;
  for (let i = 0; i < n; i++) total += Number(symbols.sum_fixed(i, 2, 3, 4));
  return total;
});
const cell = new Float64Array(1);
const visitor = new JSCallback((i) => { cell[0] += Number(i); }, { args: ["i64_fast", "ptr"], returns: "void" });
measure("calls.callback", n, () => {
  cell[0] = 0;
  symbols.visit(n, visitor.ptr, ptr(cell));
  return cell[0];
});
visitor.close();
