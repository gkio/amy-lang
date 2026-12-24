function build(depth, n) {
  if (depth === 0) return { kind: "num", value: n % 7 };
  const left = build(depth - 1, n * 2 + 1);
  const right = build(depth - 1, n * 3 + 2);
  return n % 2 === 0 ? { kind: "add", left, right } : { kind: "mul", left, right };
}

function evaluate(e) {
  switch (e.kind) {
    case "num": return e.value;
    case "add": return (evaluate(e.left) + evaluate(e.right)) % 1000003;
    case "mul": return (evaluate(e.left) * evaluate(e.right)) % 1000003;
  }
}

let sum = 0;
for (let i = 0; i < 20; i++) sum += evaluate(build(18, i));
console.log(sum);
