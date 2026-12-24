const { app, BrowserWindow } = require("electron")
const { join } = require("node:path")

app.whenReady().then(() => {
  const window = new BrowserWindow({ width: 440, height: 660, useContentSize: true, title: "Todo", backgroundColor: "#0e0e0f" })
  // The second argument is how many tasks there are.
  const many = process.argv.find(each => /^\d+$/.test(each)) ?? ""
  window.loadFile(join(__dirname, "index.html"), { hash: many })
})
app.on("window-all-closed", () => app.quit())
