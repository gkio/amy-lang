// The same for Node.js and Bun. Workers share no objects, so a task is a message to one, and `nodes` can only be divided
// at the root. Tasks that call each other are promises on one thread; there is no counterpart to `fib` on several.
import { Worker, isMainThread, parentPort, workerData } from "node:worker_threads";

function child(seed, i) {
  let x = seed ^ Math.imul(i + 1, 2654435769);
  x ^= x >>> 16; x = Math.imul(x, 2246822507); x ^= x >>> 13; x = Math.imul(x, 3266489909);
  return (x ^ x >>> 16) >>> 0;
}

function nodes(seed, depth, rounds) {
  let x = seed;
  for (let i = 0; i < rounds; i++) x = child(x, i);
  if (depth > 0 && x % 1000 >= 248) return 1;
  let all = 1;
  for (let i = 0; i < 4; i++) all += nodes(child(seed, i), depth + 1, rounds);
  return all;
}

async function skynet(from, size) {
  if (size === 1) return from;
  const parts = [];
  for (let i = 0; i < 10; i++) parts.push(skynet(from + i * (size / 10), size / 10));
  let all = 0;
  for (const part of parts) all += await part;
  return all;
}

const answer = worker => new Promise((resolve, reject) => { worker.once("message", resolve); worker.once("error", reject); });
const start = process.hrtime.bigint();
if (isMainThread) {
  const [what, n] = [process.argv[2], Number(process.argv[3])];
  let sum = 0;
  if (what === "run") {
    const worker = new Worker(new URL(import.meta.url), { workerData: { what } });
    for (let i = 0; i < n; i++) { worker.postMessage(i); sum += await answer(worker); }
    await worker.terminate();
  } else if (what === "thread") {
    for (let i = 0; i < n; i++) {
      const worker = new Worker(new URL(import.meta.url), { workerData: { what, i } });
      sum += await answer(worker);
      await worker.terminate();
    }
  } else if (what === "skynet") {
    sum = await skynet(0, n);
  } else {
    const next = new SharedArrayBuffer(4);
    const workers = Array.from({ length: Number(process.env.WORKERS) }, () => new Worker(new URL(import.meta.url), { workerData: { what, n, next } }));
    sum = 1 + (await Promise.all(workers.map(answer))).reduce((a, b) => a + b, 0);
  }
  console.log(`${sum} ${process.hrtime.bigint() - start}`);
  process.exit(0);
} else if (workerData.what === "run") {
  parentPort.on("message", i => parentPort.postMessage(i));
} else if (workerData.what === "thread") {
  parentPort.postMessage(workerData.i);
} else {
  const next = new Int32Array(workerData.next);
  let all = 0;
  for (let i; (i = Atomics.add(next, 0, 1)) < 400;) all += nodes(child(workerData.n, i), 1, 100);
  parentPort.postMessage(all);
}
