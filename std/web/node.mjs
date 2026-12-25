// Runs a program made by Amy in Node: `node node.mjs program.wasm arguments`.
import { readFileSync, writeSync } from "node:fs";
import { isatty } from "node:tty";
import { start } from "./host.mjs";

const [file, ...args] = process.argv.slice(2);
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
process.exitCode = await start(readFileSync(file), { args, write, isTerminal: isatty(1) });
