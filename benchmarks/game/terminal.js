// See terminal.amy. run.py has set the terminal up already.
import { readSync, writeSync } from "node:fs";

function draw(step) {
  let frame = "";
  for (let row = 0; row < 50; row++) {
    frame += `\x1b[${row + 1};1H`;
    for (let column = 0; column < 160; column++) {
      if (column % 4 === 0) frame += `\x1b[48;5;${16 + ((column + row * 3 + step) % 200)}m`;
      frame += " .:-=+*#%@"[(column * 7 + row + step) % 10];
    }
  }
  return frame;
}

const encoder = new TextEncoder();
const buffer = new Uint8Array(1 << 18);
/** All of it, since the system can take less at once. */
function send(length) {
  for (let done = 0; done < length; ) done += writeSync(1, buffer, done, length - done);
}

if (process.argv[2] === "keys") {
  while (readSync(0, buffer, 0, 1) === 1 && buffer[0] !== 3) send(1);
} else {
  let formatting = "", writing = "", bytes = 0;
  for (let i = 0; i < Number(process.argv[3]); i++) {
    const start = Bun.nanoseconds();
    const { written } = encoder.encodeInto(draw(i), buffer);
    const between = Bun.nanoseconds();
    send(written);
    const end = Bun.nanoseconds();
    bytes += written;
    formatting += ` ${between - start}`;
    writing += ` ${end - between}`;
  }
  console.error(`terminal.format ${bytes}${formatting}\nterminal.write ${bytes}${writing}`);
}
