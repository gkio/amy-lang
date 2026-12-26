// Only the window. The page has no script. It is shown once its first picture is ready, as the others do it.
const { app, BrowserWindow } = require("electron")
const path = require("node:path")
app.whenReady().then(() => {
  const window = new BrowserWindow({
    width: 1624, height: 942, show: false, transparent: true, vibrancy: "under-window", visualEffectState: "active", titleBarStyle: "hidden", trafficLightPosition: { x: 13, y: 13 },
    webPreferences: { javascript: false, backgroundThrottling: false },
  })
  window.once("ready-to-show", () => window.show())
  window.loadFile(path.join(__dirname, "../web/index.html"))
})
app.on("window-all-closed", () => app.quit())
