const assert = require("node:assert")
const fs = require("node:fs")
const os = require("node:os")
const path = require("node:path")
const { test } = require("node:test")
const { findAmy } = require("../find")

test("finds only programs with an absolute path", (t) => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "find-amy-"))
  t.after(() => fs.rmSync(folder, { recursive: true }))
  const [text, program] = ["text", "program"].map((name) => path.join(folder, name, "amy"))
  for (const [file, mode] of [[text, 0o644], [program, 0o755]]) {
    fs.mkdirSync(path.dirname(file))
    fs.writeFileSync(file, "", { mode })
  }
  fs.mkdirSync(path.join(folder, "folder", "amy"), { recursive: true })

  const find = (...folders) => findAmy("", { PATH: folders.join(path.delimiter) })
  assert.equal(find(path.dirname(text), path.join(folder, "folder"), path.dirname(program)), program)
  assert.equal(find(path.dirname(text)), undefined)
  assert.equal(findAmy("", {}), undefined)
  assert.equal(findAmy(program, { PATH: "" }), program)
  // A setting that is wrong is not replaced by something else.
  assert.equal(findAmy(text, { PATH: path.dirname(program) }), undefined)

  // From within the folder, relative entries and the empty one would find it.
  const before = process.cwd()
  t.after(() => process.chdir(before))
  process.chdir(path.dirname(program))
  assert.ok(fs.existsSync("amy"))
  assert.equal(find("", ".", "../program"), undefined)
  assert.equal(findAmy("./amy", { PATH: path.dirname(program) }), undefined)
})
