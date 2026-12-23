// Starts `amy lsp` and connects it to the editor. Everything it knows about Amy comes from there.
const os = require("node:os")
const vscode = require("vscode")
const { LanguageClient } = require("vscode-languageclient/node")
const { findAmy } = require("./find")

/** @type {LanguageClient | undefined} */
let client
/** Starting and stopping, one after the other. */
let last = Promise.resolve()

async function start() {
  const setting = vscode.workspace.getConfiguration("amy").get("path", "")
  const command = findAmy(setting, process.env)
  if (!command) {
    const where = setting ? `at ${setting} (setting \`amy.path\` needs the absolute path of the program)` : "in the folders of PATH"
    return complain(`Amy is not installed ${where}. Without it, there are only colours and snippets.`)
  }
  // Not started from the workspace, so nothing in there can influence which files are loaded.
  const server = { command, args: ["lsp"], options: { cwd: os.homedir() } }
  client = new LanguageClient("amy", "Amy", server, { documentSelector: [{ scheme: "file", language: "amy" }] })
  try {
    await client.start()
  } catch (error) {
    client = undefined
    await complain(`${command} does not work as a language server. It may be too old. (${error})`)
  }
}

async function stop() {
  const running = client
  client = undefined
  await running?.stop()
}

/** @param {string} message */
async function complain(message) {
  const [install, settings] = ["How to install", "Open settings"]
  // Not awaited by `start`: the message can stay for long.
  vscode.window.showErrorMessage(message, install, settings).then((choice) => {
    if (choice === install) vscode.env.openExternal(vscode.Uri.parse("https://github.com/gkio/amy-lang#try-it"))
    if (choice === settings) vscode.commands.executeCommand("workbench.action.openSettings", "amy.path")
  })
}

/** @param {vscode.ExtensionContext} context */
exports.activate = async (context) => {
  const restart = () => (last = last.then(stop).then(start))
  context.subscriptions.push(
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (vscode.workspace.isTrusted && event.affectsConfiguration("amy.path")) restart()
    }),
  )
  // An untrusted folder starts nothing. What it contains is only text until then.
  if (!vscode.workspace.isTrusted) {
    context.subscriptions.push(vscode.workspace.onDidGrantWorkspaceTrust(restart))
    return
  }
  await restart()
}

exports.deactivate = () => (last = last.then(stop))
