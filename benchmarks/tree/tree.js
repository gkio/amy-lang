import { readdirSync, writeSync } from "fs"
import { Worker, isMainThread, parentPort, workerData } from "worker_threads"

const excluded = new Set(["node_modules", "dist", "build", ".git", ".pnpm-store", ".worktrees", ".crush", ".turbo"])
let folders = 0, files = 0, failed = 0
let out = ""

function print(line) {
  out += line + "\n"
  if (isMainThread && out.length > 65536) flush()
}

function flush() {
  const bytes = Buffer.from(out)
  for (let at = 0; at < bytes.length;) at += writeSync(1, bytes, at)
  out = ""
}

// Prints what is in one folder. `leave` may take over the folders in it.
function show(path, indent, leave) {
  let entries
  try {
    entries = readdirSync(path, { withFileTypes: true })
  } catch (e) {
    print(`${indent}└── [${e.message}]`)
    failed++
    return
  }
  entries = entries.filter(e => !e.isDirectory() || !excluded.has(e.name))
  entries.sort((a, b) => a.name < b.name ? -1 : 1)
  entries.forEach((entry, i) => {
    const isLast = i === entries.length - 1
    const isFolder = entry.isDirectory()
    print(`${indent}${isLast ? "└── " : "├── "}${entry.name}${isFolder ? "/" : ""}`)
    if (isFolder) {
      folders++
      const below = `${path}/${entry.name}`, deeper = indent + (isLast ? "    " : "│   ")
      if (!leave(below, deeper)) show(below, deeper, leave)
    } else files++
  })
}

// Memory that all workers share: numbers, and the folder that waits to be opened as JSON.
const STATE = 0, OPEN = 1, NEXT = 2, SIZE = 3
const NONE = 0, BUSY = 1, WAITING = 2, FINISHED = 3

function put(numbers, bytes, folder) {
  numbers[SIZE] = new TextEncoder().encodeInto(JSON.stringify(folder), bytes).written
  Atomics.add(numbers, OPEN, 1)
  Atomics.store(numbers, STATE, WAITING)
  Atomics.notify(numbers, STATE, 1)
}

// Opens folders until all are finished. Returns the parts of each: some lines, and the folder whose content comes after.
function work(numbers, bytes) {
  const opened = []
  let parts
  // Leaves a folder to another worker, unless one is waiting to be opened already.
  const leave = (path, indent) => {
    if (Atomics.compareExchange(numbers, STATE, NONE, BUSY) !== NONE) return false
    const id = Atomics.add(numbers, NEXT, 1)
    put(numbers, bytes, { id, path, indent })
    parts.push([out, id])
    out = ""
    return true
  }
  while (true) {
    const state = Atomics.load(numbers, STATE)
    if (state === FINISHED) return opened
    if (state !== WAITING || Atomics.compareExchange(numbers, STATE, WAITING, BUSY) !== WAITING) {
      Atomics.wait(numbers, STATE, state)
      continue
    }
    const { id, path, indent } = JSON.parse(new TextDecoder().decode(bytes.slice(0, numbers[SIZE])))
    Atomics.store(numbers, STATE, NONE)
    parts = []
    show(path, indent, leave)
    parts.push([out])
    out = ""
    opened.push([id, parts])
    if (Atomics.sub(numbers, OPEN, 1) === 1) {
      Atomics.store(numbers, STATE, FINISHED)
      Atomics.notify(numbers, STATE)
    }
  }
}

async function showWith(workers, root) {
  const numbers = new Int32Array(new SharedArrayBuffer(16))
  const bytes = new Uint8Array(new SharedArrayBuffer(65536))
  put(numbers, bytes, { id: 0, path: root, indent: "" })
  numbers[NEXT] = 1
  const results = []
  await Promise.all(Array.from({ length: workers }, () => new Promise((resolve, reject) => {
    const worker = new Worker(import.meta.filename, { workerData: { numbers, bytes } })
    worker.on("error", reject)
    worker.on("message", found => {
      for (const [id, parts] of found.opened) results[id] = parts
      folders += found.folders
      files += found.files
      failed += found.failed
      resolve()
    })
  })))
  const printFolder = id => {
    for (const [text, below] of results[id]) {
      out += text
      if (out.length > 65536) flush()
      if (below !== undefined) printFolder(below)
    }
  }
  printFolder(0)
}

if (isMainThread) {
  const root = process.argv[2] ?? "."
  const workers = Number(process.argv[3] ?? 1)
  print(root)
  if (workers === 1) show(root, "", () => false)
  else await showWith(workers, root)
  print(`\n${folders} folders, ${files} files`)
  flush()
  process.exit(failed > 0 ? 1 : 0)
} else {
  const opened = work(workerData.numbers, workerData.bytes)
  parentPort.postMessage({ opened, folders, files, failed })
}
