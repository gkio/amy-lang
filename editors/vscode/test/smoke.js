// Tries the packaged extension in a real VS Code, with settings and extensions of its own:
//
//   npm run package && npm run smoke -- <absolute path of amy> [path of VS Code's program]
//
// VS Code then loads this file again and calls `run` in there.
const assert = require("node:assert")
const { spawnSync } = require("node:child_process")
const fs = require("node:fs")
const os = require("node:os")
const path = require("node:path")

const PROGRAM = "function twice(n: i64): i64 { return n + n }\nconst answer = twice(21)\nprint(answer)\n"
const MAC = "/Applications/Visual Studio Code.app/Contents/MacOS/Code"

function main() {
  const [amy, code = process.platform === "darwin" ? MAC : "/usr/share/code/code"] = process.argv.slice(2)
  if (!amy || !path.isAbsolute(amy)) throw new Error("the absolute path of amy is missing")
  for (const trusted of [true, false]) {
    const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "amy-smoke-"))
    const at = (/** @type {string[]} */ ...names) => path.join(root, ...names)
    const save = (/** @type {string} */ file, /** @type {string} */ text) => {
      fs.mkdirSync(path.dirname(file), { recursive: true })
      fs.writeFileSync(file, text)
    }
    save(at("user", "User", "settings.json"), JSON.stringify({ "amy.path": amy, "security.workspace.trust.startupPrompt": "never" }))
    // A folder cannot choose the program, whatever it says.
    save(at("folder", ".vscode", "settings.json"), JSON.stringify({ "amy.path": "/usr/bin/false" }))
    save(at("folder", "main.amy"), PROGRAM)
    const capabilities = { untrustedWorkspaces: { supported: true } }
    save(at("tests", "package.json"), JSON.stringify({ name: "smoke", publisher: "amy", version: "0.0.1", engines: { vscode: "*" }, capabilities }))

    const own = [`--user-data-dir=${at("user")}`, `--extensions-dir=${at("extensions")}`]
    const cli = path.join(path.dirname(code), "..", "Resources", "app", "bin", "code")
    const vsix = path.resolve(__dirname, "../../../target/amy.vsix")
    const installed = spawnSync(fs.existsSync(cli) ? cli : "code", [...own, "--install-extension", vsix], { encoding: "utf8" })
    assert.equal(installed.status, 0, installed.stderr)

    const tests = [`--extensionDevelopmentPath=${at("tests")}`, `--extensionTestsPath=${__filename}`]
    const trust = trusted ? ["--disable-workspace-trust"] : []
    const env = { ...process.env, AMY_SMOKE: trusted ? "trusted" : "untrusted", ELECTRON_RUN_AS_NODE: undefined }
    const run = spawnSync(code, [...own, ...tests, ...trust, "--disable-gpu", "--skip-welcome", at("folder")], { encoding: "utf8", env, timeout: 120_000 })
    const passed = run.status === 0 && fs.readFileSync(at("folder", "main.amy"), "utf8") === PROGRAM
    if (passed) fs.rmSync(root, { recursive: true })
    else console.error(`${run.stdout}\n${run.stderr}\nThe files are still in ${root}`)
    console.log(`${trusted ? "trusted" : "untrusted"}: ${passed ? "passed" : `failed (${run.status ?? run.signal})`}`)
    if (!passed) process.exitCode = 1
  }
}

exports.run = async () => {
  const vscode = require("vscode")
  const folder = vscode.workspace.workspaceFolders?.[0]?.uri
  assert.ok(folder)
  const document = await vscode.workspace.openTextDocument(vscode.Uri.joinPath(folder, "main.amy"))
  const editor = await vscode.window.showTextDocument(document)
  assert.equal(document.languageId, "amy")

  /** Asks until there is an answer. @template T @param {string} what @param {() => T | Promise<T>} ask */
  const until = async (what, ask) => {
    for (const end = Date.now() + 30_000; Date.now() < end; await new Promise((r) => setTimeout(r, 50))) {
      const answer = await ask()
      if (answer) return answer
    }
    throw new Error(`no ${what}`)
  }
  const call = new vscode.Position(1, 17)
  const hover = async () => {
    const found = await vscode.commands.executeCommand("vscode.executeHoverProvider", document.uri, call)
    return found.flatMap((h) => h.contents.map((c) => c.value)).join("\n")
  }
  const errors = () => vscode.languages.getDiagnostics(document.uri)

  if (process.env.AMY_SMOKE === "untrusted") {
    assert.equal(vscode.workspace.isTrusted, false)
    await vscode.extensions.getExtension("gkio.amy")?.activate()
    assert.equal(await hover(), "")
    return
  }
  assert.match(await until("hover", hover), /function twice\(n: i64\): i64/)
  const [place] = await vscode.commands.executeCommand("vscode.executeDefinitionProvider", document.uri, call)
  assert.deepEqual([place.range.start.line, place.range.start.character, place.range.end.character], [0, 9, 14])
  assert.equal(errors().length, 0)

  await editor.edit((edit) => edit.replace(new vscode.Range(1, 21, 1, 23), '"21"'))
  const [error] = await until("error", () => errors().length && errors())
  assert.equal(error.message, "expected i64, found string")
  assert.deepEqual([error.range.start.line, error.range.start.character, error.range.end.character], [1, 21, 25])
  await vscode.commands.executeCommand("undo")
  await until("end of the error", () => errors().length === 0)

  await editor.edit((edit) => edit.insert(new vscode.Position(3, 0), "twi"))
  const list = await vscode.commands.executeCommand("vscode.executeCompletionItemProvider", document.uri, new vscode.Position(3, 3))
  assert.equal(list.items.filter((/** @type {{ label: string }} */ item) => item.label === "twice").length, 1)
  await vscode.commands.executeCommand("workbench.action.revertAndCloseActiveEditor")
}

if (require.main === module) main()
