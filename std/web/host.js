// What a program made by Amy needs from a page. `start` runs it: the functions that Amy's library calls are in `env`, by the
// names that they have in `std/*/*.web.amy` and in the C library.

/// Ends a program from inside of it.
class Ended {
  constructor(status) { this.status = status; }
}

/// Leaves a program that waits, in a browser that cannot put it aside.
class Waits {}

/// Whether the browser can put a running program aside until something happened: Chrome 137, Firefox 153, Safari 27.
const canPark = "Suspending" in WebAssembly && "promising" in WebAssembly;

/// Runs the program at `source`, a URL, a response or the bytes, and returns its status once it ended. `write` gets what it
/// prints, with 1 or 2 for the kind, and `canvas` shows its window. `own` has functions for what the program declares
/// as `extern`. `threads` says how many there may be if the program uses them, and `helper` makes one more.
export async function start(source, { args = [], write = toConsole(), isTerminal = false, canvas = null, title = null, own = {}, threads, helper } = {}) {
  const page = newPage();
  Object.assign(page, { canvas, title, closed: null });
  /// Calls a function of the program by its address. While `main` waits for its window, that is how everything else runs.
  page.call = (code, ...values) => {
    page.inside += 1;
    try { return page.table.get(code)(...values); } finally { page.inside -= 1; }
  };
  page.park = work => canPark ? new WebAssembly.Suspending(work) : work;
  /// Room for something that the program lets go of.
  page.room = size => page.exports.amy_room(size) >>> 0;
  /// The program waits for its window. If it cannot be put aside, it ends here, but what it has in memory stays: only what comes after
  /// the window is never done.
  page.wait = () => {
    page.closed = new Promise((go, fail) => { page.go = go; page.fail = fail; });
    if (canPark) return page.closed;
    throw new Waits();
  };
  // Both are only there if the program needs them.
  const others = typeof connectThreads === "function" ? connectThreads(page, write, threads, helper) : null;
  const windows = typeof connectWindow === "function" ? connectWindow(page) : { ui_mayOpen: () => 0, ui_openGpu: () => -1, ui_wake() {} };
  const env = {
    ...common(page, isTerminal),
    write(file, at, size) { write(file, page.bytes(at, size)); return size; },
    exit(status) { throw new Ended(status); },
    // While a window is open, an event would find what it was doing half done.
    amy_mayPark: () => canPark && page.inside === 0 && !page.isOpen?.() ? 1 : 0,
    amy_park: page.park(milliseconds => new Promise(done => setTimeout(done, Math.ceil(milliseconds)))),
    ...others?.env,
    ...windows,
    ...own,
  };
  const module = await (others ? others.compile(source, env) : compile(source));
  const missing = WebAssembly.Module.imports(module).filter(({ name }) => !(name in env)).map(({ name }) => name).filter(name => {
    // Without a page there is no window, and so nobody calls these.
    if (name.startsWith("ui_")) env[name] = () => { throw new Error("there is no page"); };
    return !name.startsWith("ui_");
  });
  if (missing.length > 0) throw new Error(`the program calls ${missing.join(", ")}, so \`start\` needs \`own\` with that`);
  const { exports } = await WebAssembly.instantiate(module, { env });
  page.connect(exports);

  const run = async () => {
    const main = canPark ? WebAssembly.promising(exports.main) : exports.main;
    try { return await main(args.length + 1, writeArguments(page, args)); } catch (error) {
      if (!(error instanceof Waits)) throw error;
      return await page.closed;
    }
  };
  try {
    return await (others ? others.run(run, module, env) : run());
  } catch (error) {
    if (error instanceof Ended) return error.status;
    write(2, encoder.encode(`error ${explain(error)}\n`));
    return 101;
  } finally {
    await others?.end();
  }
}

/// What the host knows about the program and its memory.
function newPage() {
  const page = { memory: null, table: null, exports: null, inside: 0 };
  /// Memory moves when it grows, so nobody may keep these. Addresses above 2 GB arrive as negative numbers.
  page.bytes = (at, size) => new Uint8Array(page.memory.buffer, at >>> 0, size);
  page.text = (at, size) => decoder.decode(page.bytes(at, size));
  page.connect = exports => {
    page.exports = exports;
    page.memory ??= exports.memory;
    page.table = exports.__indirect_function_table;
  };
  return page;
}

/// What every thread of a program needs.
function common(page, isTerminal) {
  return {
    isatty: () => isTerminal ? 1 : 0,
    random(at, size) { page.bytes(at, size).set(crypto.getRandomValues(new Uint8Array(size))); },
    /// As in C, whatever comes after the number ends it.
    strtod(at) {
      const all = page.bytes(at);
      let end = 0;
      while ("+-.0123456789Ee".includes(String.fromCharCode(all[end]))) end++;
      return Number(decoder.decode(all.slice(0, end)));
    },
    amy_now: () => performance.now(),
    ...numbers,
  };
}

const decoder = new TextDecoder();
const encoder = new TextEncoder();

async function compile(source) {
  if (ArrayBuffer.isView(source)) return WebAssembly.compile(source);
  const response = await answer(source);
  // While it loads, which only works if the server says what it is.
  if (response.headers.get("Content-Type")?.toLowerCase() === "application/wasm") return WebAssembly.compileStreaming(response);
  return WebAssembly.compile(await response.arrayBuffer());
}

async function answer(source) {
  const response = await (source instanceof Response ? source : fetch(source));
  if (!response.ok) throw new Error(`${response.url} answers ${response.status}`);
  return response;
}

/// What the program cannot say itself any more.
function explain(error) {
  // A `RangeError` or `InternalError` is about the stack of the browser, and the other text about the one in memory.
  if (/call stack|recursion|out of bounds/i.test(error.message)) return "the stack is full, probably of a function that calls itself again and again";
  return error instanceof WebAssembly.RuntimeError ? error.stack : error.message;
}

/// Texts with a zero at the end, and before them the address of each and a last one that is null, as C has them.
function writeArguments(page, args) {
  const texts = ["amy", ...args].map(text => encoder.encode(`${text}\0`));
  const table = (texts.length + 1) * 4;
  const size = texts.reduce((sum, text) => sum + text.length, table);
  const at = page.room(size);
  let next = at + table;
  const addresses = new Uint32Array(page.memory.buffer, at, texts.length + 1);
  texts.forEach((text, i) => { addresses[i] = next; page.bytes(next, text.length).set(text); next += text.length; });
  addresses[texts.length] = 0;
  return at;
}

/// The console only takes whole lines.
function toConsole() {
  const rest = ["", "", ""];
  const decoders = rest.map(() => new TextDecoder());
  return (file, bytes) => {
    const lines = (rest[file] + decoders[file].decode(bytes, { stream: true })).split("\n");
    rest[file] = lines.pop();
    if (lines.length > 0) console[file === 2 ? "error" : "log"](lines.join("\n"));
  };
}

/// The functions of numbers that WebAssembly has no instruction for. As in C, 1 to the power of anything is 1, and `round` goes
/// away from 0.
const numbers = {
  ...Object.fromEntries(["sin", "cos", "tan", "asin", "acos", "atan", "atan2", "exp", "log", "hypot", "cbrt"].map(name => [name, Math[name]])),
  pow: (x, y) => x === 1 || x === -1 && Math.abs(y) === Infinity ? 1 : x ** y,
  round: x => Math.abs(x) < 4503599627370496 ? Math.sign(x) * Math.floor(Math.abs(x) + (Math.abs(x) === 0.49999999999999994 ? 0 : 0.5)) || x * 0 : x,
  fmod: (x, y) => x % y,
  fma,
};

/// `x * y + z`, rounded once: exact with whole numbers of any length, and then rounded by the browser.
function fma(x, y, z) {
  if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z) || x === 0 || y === 0) return x * y + z;
  const [a, b, c] = [x, y, z].map(split);
  const low = Math.min(a.power + b.power, c.power);
  const sum = (a.whole * b.whole << BigInt(a.power + b.power - low)) + (c.whole << BigInt(c.power - low));
  if (sum === 0n) return x * y + z === 0 ? x * y + z : 0;
  return join(sum, low);
}

/// A number as a whole one times a power of two.
function split(x) {
  const bits = new BigUint64Array(new Float64Array([x]).buffer)[0];
  const exponent = Number(bits >> 52n & 2047n);
  const part = (bits & 0xfffffffffffffn) | (exponent > 0 ? 1n << 52n : 0n);
  return { whole: x < 0 ? -part : part, power: Math.max(exponent, 1) - 1075 };
}

function join(whole, power) {
  let size = whole < 0n ? -whole : whole;
  const length = size.toString(2).length;
  // So many bits do not fit, also because the result is one of the smallest.
  const over = Math.max(length - 53, -1074 - power);
  if (over > 0) {
    const cut = BigInt(over);
    const rest = size & (1n << cut) - 1n;
    const half = 1n << cut - 1n;
    size >>= cut;
    if (rest > half || rest === half && size & 1n) size += 1n;
    power += over;
  }
  // In two steps, since a power of its own can be too large or too small.
  const middle = Math.trunc(power / 2);
  return (whole < 0n ? -1 : 1) * Number(size) * 2 ** middle * 2 ** (power - middle);
}
