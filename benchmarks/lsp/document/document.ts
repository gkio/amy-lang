// The document workload in TypeScript for Bun. See trace.py for the format and ../../../crates/amy_lsp/src/text.rs for what Amy does.
// It works on bytes like the others: the positions of a JavaScript string would make the conversion disappear.
class Text {
  readonly starts: number[]

  constructor(readonly content: Uint8Array) {
    const starts = [0]
    for (let i = 0; i < content.length; i++) {
      const b = content[i]
      if (b === 10 || (b === 13 && content[i + 1] !== 10)) starts.push(i + 1)
    }
    this.starts = starts
  }

  offset(line: number, character: number): number {
    const { content, starts } = this
    if (line >= starts.length) return content.length
    let at = starts[line]!
    const end = starts[line + 1] ?? content.length
    for (let units = 0; at < end && content[at] !== 10 && content[at] !== 13; ) {
      const b = content[at]!
      const size = b < 0x80 ? 1 : b < 0xe0 ? 2 : b < 0xf0 ? 3 : 4
      units += size === 4 ? 2 : 1
      if (units > character) break
      at += size
    }
    return at
  }

  character(offset: number): [line: number, character: number] {
    const { content, starts } = this
    let line = 0
    for (let end = starts.length; end - line > 1; ) {
      const middle = (line + end) >> 1
      if (starts[middle]! <= offset) line = middle
      else end = middle
    }
    let character = 0
    for (let at = starts[line]!; at < offset; ) {
      const b = content[at]!
      const size = b < 0x80 ? 1 : b < 0xe0 ? 2 : b < 0xf0 ? 3 : 4
      character += size === 4 ? 2 : 1
      at += size
    }
    return [line, character]
  }

  edit(from: number, to: number, replacement: Uint8Array): Text {
    const { content } = this
    const next = new Uint8Array(content.length - (to - from) + replacement.length)
    next.set(content.subarray(0, from))
    next.set(replacement, from)
    next.set(content.subarray(to), from + replacement.length)
    return new Text(next)
  }
}

type Entry = { kind: string; n: number[]; hash: bigint; bytes: Uint8Array }

function read(data: Uint8Array): Entry[] {
  const entries: Entry[] = []
  for (let at = 0; at < data.length; ) {
    const end = data.indexOf(10, at)
    const [kind, ...fields] = new TextDecoder().decode(data.subarray(at, end)).split(" ")
    const n = fields.map(Number)
    const length = kind === "O" || kind === "E" ? n.at(-1)! : -1
    entries.push({ kind: kind!, n, hash: kind === "C" ? BigInt("0x" + fields[1]) : 0n, bytes: data.slice(end + 1, end + 1 + Math.max(length, 0)) })
    at = end + 2 + length
  }
  return entries
}

function hash(data: Uint8Array): bigint {
  let h = 0xcbf29ce484222325n
  for (const b of data) h = BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n)
  return h
}

function replay(entries: Entry[], check: boolean): number {
  let sum = 0
  let text = new Text(new Uint8Array(0))
  for (const { kind, n, hash: wanted, bytes } of entries) {
    if (kind === "O") text = new Text(bytes.slice())
    else if (kind === "E") {
      const [from, to] = [text.offset(n[0]!, n[1]!), text.offset(n[2]!, n[3]!)]
      if (from > to) throw new Error("the wrong order")
      text = text.edit(from, to, bytes)
    } else if (kind === "Q") {
      const at = text.offset(n[0]!, n[1]!)
      const [line, character] = text.character(at)
      if (check && (at !== n[2] || line !== n[0] || character !== n[3])) throw new Error(`${n} is at ${at} (${line}:${character})`)
      sum += at + character
    } else {
      if (check && (text.content.length !== n[0] || hash(text.content) !== wanted)) throw new Error("the final text is wrong")
      sum += text.content.length
      text = new Text(new Uint8Array(0))
    }
  }
  return sum
}

const entries = read(new Uint8Array(await Bun.file(process.argv[2]!).arrayBuffer()))
const expected = replay(entries, true)
for (let round = 0; round < Number(process.argv[3]); round++) {
  const from = Bun.nanoseconds()
  if (replay(entries, false) !== expected) throw new Error("another result")
  console.log(Bun.nanoseconds() - from)
}
