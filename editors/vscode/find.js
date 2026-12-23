const fs = require("node:fs")
const path = require("node:path")

/** @param {string} file */
function isProgram(file) {
  try {
    fs.accessSync(file, fs.constants.X_OK)
    return fs.statSync(file).isFile()
  } catch {
    return false
  }
}

/**
 * The absolute path of `amy`. Relative folders in `PATH` do not count: they would mean another program in each
 * workspace, and one that the workspace brings with it.
 * @param {string} setting
 * @param {NodeJS.ProcessEnv} env
 */
exports.findAmy = (setting, env) => {
  const places = setting ? [setting] : (env.PATH ?? "").split(path.delimiter).map((folder) => path.join(folder, "amy"))
  return places.find((file) => path.isAbsolute(file) && isProgram(file))
}
