// `json.js read|write|show <times> <file>`
import { readFileSync } from "node:fs"

const [action, times, path] = process.argv.slice(2)
const text = readFileSync(path, "utf8")
let bytes = 0
if (action === "read") for (let i = 0; i < times; i++) bytes += JSON.parse(text) ? 0 : 1
const root = JSON.parse(text)
if (action === "write") for (let i = 0; i < times; i++) bytes += JSON.stringify(root).length
console.log(action === "show" ? JSON.stringify(root) : bytes)
