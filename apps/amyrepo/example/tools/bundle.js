// Stands for a bundler: puts all sources of a project into one file.
const fs = require('node:fs')
fs.mkdirSync('dist', { recursive: true })
fs.writeFileSync('dist/index.js', fs.readdirSync('src').filter((name) => name.endsWith('.ts')).map((name) => fs.readFileSync(`src/${name}`, 'utf8')).join('\n'))
