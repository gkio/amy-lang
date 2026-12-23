// See kernels.amy.
const SAMPLES = 31;
const now = Bun.nanoseconds;

function measure(name, items, work) {
  let check = 0;
  // The compiler of the runtime needs a while.
  const warm = now() + 300_000_000;
  while (now() < warm) check = work();
  let line = "";
  for (let i = 0; i < SAMPLES; i++) {
    const start = now();
    check = work();
    const time = now() - start;
    line += ` ${time / items}`;
  }
  console.log(`${name} ${check}${line}`);
}

class Random {
  constructor(state) { this.state = BigInt(state); }
  next() {
    let s = this.state;
    s = BigInt.asUintN(64, s ^ (s << 13n));
    s ^= s >> 7n;
    s = BigInt.asUintN(64, s ^ (s << 17n));
    this.state = s;
    return Number(s >> 11n) / 9007199254740992;
  }
}

function math(random) {
  const n = 4096, rounds = 50;
  const angles = new Float64Array(n), xs = new Float64Array(n), ys = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    angles[i] = random.next() * 12 - 6;
    xs[i] = random.next() * 100 + 0.5;
    ys[i] = random.next() * 100 - 50;
  }
  measure("math.sin-cos", n * rounds, () => {
    let sum = 0;
    for (let r = 0; r < rounds; r++) for (let i = 0; i < n; i++) sum += Math.sin(angles[i]) + Math.cos(angles[i]);
    return sum;
  });
  measure("math.atan2", n * rounds, () => {
    let sum = 0;
    for (let r = 0; r < rounds; r++) for (let i = 0; i < n; i++) sum += Math.atan2(ys[i], xs[i]);
    return sum;
  });
  measure("math.sqrt", n * rounds, () => {
    let sum = 0;
    for (let r = 0; r < rounds; r++) for (let i = 0; i < n; i++) sum += Math.sqrt(xs[i]);
    return sum;
  });
  measure("math.rotate", n * rounds, () => {
    let sum = 0;
    for (let r = 0; r < rounds; r++) {
      for (let i = 0; i < n; i++) {
        const s = Math.sin(angles[i]), c = Math.cos(angles[i]);
        sum += (xs[i] * c - ys[i] * s) * (xs[i] * s + ys[i] * c);
      }
    }
    return sum;
  });
}

function fillAll(name, items, make) {
  const total = items.byteLength;
  const rounds = total > 1000000 ? 1 : Math.floor(20000000 / total);
  measure(`fill.${name}.${total}.zero`, total * rounds, () => {
    let sum = 0;
    for (let r = 0; r < rounds; r++) { items.fill(0); sum += items[r % items.length]; }
    return sum;
  });
  measure(`fill.${name}.${total}.changing`, total * rounds, () => {
    let sum = 0;
    for (let r = 0; r < rounds; r++) { items.fill(make((r % 100) + 1)); sum += items[r % items.length]; }
    return sum;
  });
}

function fill() {
  for (const total of [15360, 1048576, 134217728]) {
    fillAll("u8", new Uint8Array(total).fill(1), (n) => n);
    fillAll("u32", new Uint32Array(total / 4).fill(1), (n) => Math.imul(n, 0x010203) >>> 0);
    fillAll("f64", new Float64Array(total / 8).fill(1), (n) => n * 1.5);
  }
}

const weapon = (damage, { cooldown = 12, spread = 0.25, range = 20 } = {}) => ({ damage, cooldown, spread, range });
const weapons = [
  weapon(9, { cooldown: 7, spread: 0.5, range: 1.5 }), weapon(8), weapon(24, { cooldown: 27, spread: 0.75 }), weapon(3, { cooldown: 2 }),
  weapon(11), weapon(40, { cooldown: 60, range: 9 }), weapon(5, { spread: 1.5 }), weapon(100, { cooldown: 200 }),
];
const damage = (i) => weapons[i].damage + weapons[i].cooldown;

function tables(random) {
  const n = 4096, rounds = 200;
  const picks = new Int32Array(n);
  for (let i = 0; i < n; i++) picks[i] = random.next() * 8;
  measure("tables.in-order", n * rounds, () => {
    let sum = 0;
    for (let r = 0; r < rounds; r++) for (let i = 0; i < n; i++) sum += damage((i + r) & 7);
    return sum;
  });
  measure("tables.random", n * rounds, () => {
    let sum = 0;
    for (let r = 0; r < rounds; r++) for (let i = 0; i < n; i++) sum += damage(picks[i]);
    return sum;
  });
  const made = [];
  for (let i = 0; i < n; i++) made.push(weapon(0));
  measure("tables.defaults", n * rounds, () => {
    for (let r = 0; r < rounds; r++) for (let i = 0; i < n; i++) made[i] = weapon(i + r);
    return made[picks[0]].damage + made[n - 1].cooldown;
  });
  measure("tables.explicit", n * rounds, () => {
    for (let r = 0; r < rounds; r++) for (let i = 0; i < n; i++) made[i] = { damage: i + r, cooldown: 12, spread: 0.25, range: 20 };
    return made[picks[0]].damage + made[n - 1].cooldown;
  });
}

function clock() {
  measure("clock.read", 100000, () => {
    let last = 0;
    for (let i = 0; i < 100000; i++) last = now();
    return last > 0 ? 1 : 0;
  });
  for (const wait of [1, 5, 16]) {
    let line = `clock.sleep-${wait} ${wait}`;
    for (let i = 0; i < Math.min(Math.floor(1600 / wait), 300); i++) {
      const start = now();
      Bun.sleepSync(wait);
      line += ` ${now() - start - wait * 1000000}`;
    }
    console.log(line);
  }
  let line = "clock.pace-5 5";
  let next = now();
  for (let i = 0; i < 300; i++) {
    next += 5000000;
    const left = (next - now()) / 1000000;
    if (left > 0) Bun.sleepSync(left);
    line += ` ${now() - next}`;
  }
  console.log(line);
}

function mix(voices, block) {
  block.fill(0);
  const frames = block.length / 2;
  for (const voice of voices) {
    const { samples, left, right } = voice;
    let position = voice.position;
    for (let i = 0; i < frames; i++) {
      const x = samples[position];
      block[i * 2] += Math.fround(x * left);
      block[i * 2 + 1] += Math.fround(x * right);
      if (++position === samples.length) position = 0;
    }
    voice.position = position;
  }
  for (let i = 0; i < block.length; i++) if (block[i] > 1) block[i] = 1; else if (block[i] < -1) block[i] = -1;
}

function audio() {
  for (const count of [1, 8, 32]) {
    for (const frames of [128, 512]) {
      const voices = [];
      for (let v = 0; v < count; v++) {
        const samples = new Float32Array(48000 + v * 100);
        for (let i = 0; i < samples.length; i++) samples[i] = (((i * (v + 3)) % 200) - 100) / 1600;
        const volume = 0.5 + v / 64, pan = v / 32 - 0.5;
        voices.push({ samples, position: 0, left: Math.fround(volume * (pan <= 0 ? 1 : 1 - pan)), right: Math.fround(volume * (pan >= 0 ? 1 : 1 + pan)) });
      }
      const block = new Float32Array(frames * 2);
      let line = "", sum = 0;
      for (let i = 0; i < 6000; i++) {
        const start = now();
        mix(voices, block);
        const time = now() - start;
        for (let j = 0; j < block.length; j++) sum += Math.trunc(Math.fround(block[j] * 32767));
        if (i >= 1000) line += ` ${time}`;
      }
      console.log(`audio.${count}.${frames} ${sum}${line}`);
    }
  }
}

async function errors(path) {
  const worst = new Map();
  for (const line of (await Bun.file(path).text()).trim().split("\n")) {
    const [name, ...numbers] = line.split(" ");
    const [x, y, want] = numbers.map(Number);
    const got = Math[name](x, ...(["atan2", "pow", "hypot"].includes(name) ? [y] : []));
    const off = got === want ? 0 : (Math.abs(got - want) / Math.max(Math.abs(want), 2.2250738585072014e-308)) * 4503599627370496;
    worst.set(name, Math.max(worst.get(name) ?? 0, off));
  }
  for (const [name, off] of worst) console.log(`errors.${name} 0 ${off}`);
}

const [which, seed, path] = process.argv.slice(2);
const random = new Random(seed);
if (which === "math") math(random);
if (which === "fill") fill();
if (which === "tables") tables(random);
if (which === "clock") clock();
if (which === "audio") audio();
if (which === "errors") await errors(path);
