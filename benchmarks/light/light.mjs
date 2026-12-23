// The same as `light.amy`, with async functions, which all share one thread. Bun and Node.js have no channels, so this
// one is as short as it can be.
import { connect, createServer } from "node:net";

class Channel {
  values = []; receivers = []; senders = [];
  constructor(room) { this.room = room; }
  async send(value) {
    const receiver = this.receivers.shift();
    if (receiver) return receiver(value);
    this.values.push(value);
    if (this.values.length > this.room) await new Promise(resolve => this.senders.push(resolve));
  }
  async receive() {
    if (this.values.length === 0) return new Promise(resolve => this.receivers.push(resolve));
    const value = this.values.shift();
    this.senders.shift()?.();
    return value;
  }
}

const sum = values => values.reduce((a, b) => a + b, 0);
const pause = ms => new Promise(resolve => setTimeout(resolve, ms));

async function start(n) {
  const one = async i => i;
  return sum(await Promise.all(Array.from({ length: n }, (_, i) => one(i))));
}

async function ping(n) {
  const there = new Channel(1), back = new Channel(1);
  (async () => { while (true) await back.send(await there.receive()); })();
  let sum = 0;
  for (let i = 0; i < n; i++) { await there.send(i); sum += await back.receive(); }
  return sum;
}

async function many(n) {
  const numbers = new Channel(128);
  for (let from = 0; from < 8; from++) (async () => { for (let i = from; i < n; i += 8) await numbers.send(i); })();
  let sum = 0;
  for (let i = 0; i < n; i++) sum += await numbers.receive();
  return sum;
}

async function skynet(out, number, size) {
  if (size === 1) return out.send(number);
  const sums = new Channel(10);
  for (let i = 0; i < 10; i++) skynet(sums, number + i * (size / 10), size / 10);
  let sum = 0;
  for (let i = 0; i < 10; i++) sum += await sums.receive();
  await out.send(sum);
}

async function runSkynet(n) {
  const out = new Channel(1);
  skynet(out, 0, n);
  return out.receive();
}

async function wait(n) {
  const one = async i => { await pause(1000); return i; };
  return sum(await Promise.all(Array.from({ length: n }, (_, i) => one(i))));
}

async function echo(n) {
  const server = createServer({ noDelay: true }, socket => socket.on("data", data => socket.write(data)));
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const said = Buffer.alloc(64, "x");
  const ask = () => new Promise(resolve => {
    let bytes = 0, left = Math.floor(n / 64);
    const socket = connect({ port: server.address().port, host: "127.0.0.1", noDelay: true }, () => socket.write(said));
    socket.on("data", data => {
      bytes += data.length;
      if (bytes % 64 !== 0) return;
      if (--left > 0) socket.write(said); else { socket.destroy(); resolve(bytes); }
    });
  });
  const result = sum(await Promise.all(Array.from({ length: 64 }, ask)));
  server.close();
  return result;
}

const [what, size] = process.argv.slice(2);
const begin = process.hrtime.bigint();
const result = await { start, ping, apart: ping, many, skynet: runSkynet, wait, echo }[what](Number(size));
console.log(result, Number(process.hrtime.bigint() - begin));
process.exit(0);
