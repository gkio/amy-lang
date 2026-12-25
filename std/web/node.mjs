// Runs a program made by Amy in Node: `node node.mjs program.wasm arguments`.
import { readFileSync, writeSync } from "node:fs";
import { availableParallelism } from "node:os";
import { isatty } from "node:tty";
import { Worker, isMainThread, parentPort } from "node:worker_threads";
import * as host from "./host.mjs";

const [file, ...args] = process.argv.slice(2);
/// A thread, as a browser would have it.
function helper() {
  const worker = new Worker(new URL(import.meta.url));
  worker.on("message", data => worker.onmessage({ data }));
  worker.on("error", error => worker.onerror(error));
  return worker;
}
/// All of it, also into a pipe that is full right now.
function write(to, bytes) {
  for (let done = 0; done < bytes.length;) {
    try {
      done += writeSync(to, bytes, done);
    } catch (error) {
      if (error.code === "EPIPE") process.exit(141);
      if (error.code !== "EAGAIN") throw error;
    }
  }
}
if (isMainThread) process.exitCode = await host.start(readFileSync(file), { args, write, isTerminal: isatty(1), threads: process.env.AMY_WORKERS || availableParallelism(), helper });
else parentPort.once("message", data => host.help(data, message => parentPort.postMessage(message)));
