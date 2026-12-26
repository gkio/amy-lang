// The threads of a program: workers that share its memory. This is only in programs that have tasks, behind "host.js", which calls
// `connectThreads`. They get their work from the program itself ("threads/pool.amy") and not from here.
//
// A page only has shared memory if the server sent `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp`.
// Otherwise there are no workers, and the program does everything one after the other ("threads/light.web.amy").

const HELPER = "amy helper";
/// What all threads know of each other besides the memory of the program: the status it ended with and 1, and how often something was
/// written.
const [ENDED, WRITTEN] = [0, 1];

function connectThreads(page, write, most = globalThis.navigator?.hardwareConcurrency ?? 1, helper = () => new Worker(import.meta.url, { type: "module", name: HELPER })) {
  let shared = null;
  const helpers = [];
  let stop = null;
  const lines = inOrder(write, () => shared);
  const copyTexts = () => { page.text = (at, size) => decoder.decode(page.bytes(at, size).slice()); };

  // ---- how the thread of the page waits ----

  // It may not sleep as the others: it would not answer any more. So it is put aside if that is possible, and looks again and again if not.
  const check = () => { if (shared && shared[ENDED] !== 0) throw new Ended(shared[ENDED] - 1); };
  const words = () => new Int32Array(page.memory.buffer);
  const slice = time => time < 0 ? 50 : Math.min(time, 50);
  const env = {
    amy_processors: () => 1 + helpers.length,
    // Only the others say so.
    amy_ready() {},
    write(file, at, size) { lines.write(file, page.bytes(at, size)); return size; },
    amy_parkAt: page.park(async (at, seen, time) => {
      const { value } = Atomics.waitAsync?.(words(), at >>> 2, seen, slice(time)) ?? { value: new Promise(done => setTimeout(done, 1)) };
      await value;
      check();
    }),
    amy_lookAt(at, seen, time) {
      const all = words();
      // Node may sleep.
      try { Atomics.wait(all, at >>> 2, seen, slice(time)); } catch {
        const until = performance.now() + slice(time);
        while (Atomics.load(all, at >>> 2) === seen && performance.now() < until) check();
      }
      check();
    },
  };

  /// Starts the workers and waits until they are there, since a page that is busy cannot start any. If it may not have them, the program does
  /// without.
  const begin = async (module, env) => {
    shared = new Int32Array(new SharedArrayBuffer(8));
    const size = page.exports.__tls_size.value;
    await Promise.all(Array.from({ length: most - 1 }, () => new Promise(done => {
      let each = null;
      try { each = helper(); } catch { return done(); }
      each.onmessage = ({ data }) => {
        if (data.ready) { helpers.push(each); done(); }
        else if (data.wake) env.ui_wake();
        else if (data.ended) stop(new Ended(shared[ENDED] - 1));
        else lines.take(data);
      };
      each.onerror = event => { if (helpers.includes(each)) stop(new Error(`a thread failed: ${event.message ?? event}`)); else done(); };
      each.postMessage({ module, memory: page.memory, shared, mine: page.room(size + 16) + 15 & -16, origin: performance.timeOrigin });
    })));
  };

  return {
    env,
    /// The program, and its memory. It says that this is shared, which is changed if it cannot be.
    async compile(source, env) {
      const response = ArrayBuffer.isView(source) ? null : await answer(source);
      const module = compile(response?.clone() ?? source);
      const bytes = new Uint8Array(response ? await response.arrayBuffer() : source);
      const { flags, initial, maximum } = memoryOf(bytes);
      const allowed = most > 1 && (globalThis.crossOriginIsolated ?? true);
      // Some phones have no room for addresses of 4 GB.
      for (let size = maximum; allowed && size > initial; size = Math.floor(size / 2)) {
        // All of it at once, which only counts as addresses until something is written there. V8 tells other threads later that memory
        // grew, and until then an atomic instruction of theirs in what is new ends the program.
        try { env.memory = page.memory = new WebAssembly.Memory({ initial: size, maximum: size, shared: true }); } catch { continue; }
        // Browsers read no text out of memory that others could change meanwhile.
        copyTexts();
        return module;
      }
      await module;
      bytes[flags] = 1;
      env.memory = page.memory = new WebAssembly.Memory({ initial, maximum });
      return WebAssembly.compile(bytes);
    },
    async run(run, module, env) {
      // Another thread can end the program while this one waits for its window or for the time.
      const stopped = new Promise((_, fail) => { stop = error => { page.shut?.(error); fail(error); }; });
      if (!(page.memory.buffer instanceof ArrayBuffer)) await begin(module, env);
      return Promise.race([run(), stopped]);
    },
    async end() {
      await lines.rest();
      for (const each of helpers) each.terminate();
    },
  };
}

/// Where a program says what memory it wants from others: the place of the flags, 3 for shared memory and 1 for other, and two sizes.
function memoryOf(bytes) {
  let at = 8;
  const number = () => {
    let [value, step, byte] = [0, 1, 0];
    do { byte = bytes[at++]; value += (byte & 127) * step; step *= 128; } while (byte > 127);
    return value;
  };
  // The second part has what comes from others, and the linker puts the memory first.
  while (bytes[at++] !== 2) { const size = number(); at += size; }
  number();
  number();
  at += "_env_memory_".length;
  const flags = at++;
  return { flags, initial: number(), maximum: number() };
}

/// Hands on what the program writes in the order in which it did. What others write arrives as a message, and so perhaps later than what the
/// page wrote after it.
function inOrder(write, shared) {
  const early = new Map();
  let next = 1;
  let done = null;
  const take = ({ number, file, bytes }) => {
    early.set(number, [file, bytes]);
    for (; early.has(next); next++) { write(...early.get(next)); early.delete(next); }
    if (done && next > shared()[WRITTEN]) done();
  };
  return {
    take,
    write(file, bytes) {
      if (shared()) take({ number: Atomics.add(shared(), WRITTEN, 1) + 1, file, bytes: bytes.slice() }); else write(file, bytes);
    },
    /// Until everything is there.
    rest: () => shared() && next <= shared()[WRITTEN] ? new Promise(go => { done = go; }) : null,
  };
}

/// What a worker does, with the first message that it got. It never returns: from then on, it waits for work in the memory of the program.
export async function help({ module, memory, shared, mine, origin }, post) {
  const page = newPage();
  page.memory = memory;
  const write = (file, bytes) => post({ number: Atomics.add(shared, WRITTEN, 1) + 1, file, bytes });
  const env = {
    ...common(page, false),
    memory,
    write(file, at, size) { write(file, page.bytes(at, size).slice()); return size; },
    exit(status) { throw new Ended(status); },
    ui_wake() { post({ wake: true }); },
    amy_ready() { post({ ready: true }); },
    // Each worker has a clock of its own.
    amy_now: () => performance.now() + performance.timeOrigin - origin,
    amy_mayPark: () => 0,
  };
  for (const { name } of WebAssembly.Module.imports(module)) env[name] ??= () => { throw new Error(`only the page itself has \`${name}\``); };
  const { exports } = await WebAssembly.instantiate(module, { env });
  page.connect(exports);
  exports.__wasm_init_tls(mine);
  try { exports.amy_serve(); } catch (error) {
    if (!(error instanceof Ended)) write(2, encoder.encode(`error ${explain(error)}\n`));
    // The first one decides, as elsewhere.
    Atomics.compareExchange(shared, ENDED, 0, (error.status ?? 101) + 1);
    post({ ended: true });
  }
}

// The workers load this file as well.
if (globalThis.name === HELPER && typeof importScripts !== "undefined") onmessage = ({ data }) => help(data, message => postMessage(message));
