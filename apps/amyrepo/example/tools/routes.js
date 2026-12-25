const fs = require('node:fs')
fs.mkdirSync('src/generated', { recursive: true })
fs.writeFileSync('src/generated/routes.ts', `export const routes = ${fs.readFileSync('routes.json', 'utf8')}`)
