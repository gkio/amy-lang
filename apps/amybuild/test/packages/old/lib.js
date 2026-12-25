// Two that need each other, something for Node, something that is not there, and what a module must not do.
Object.defineProperty(exports, '__esModule', { value: true })
exports.early = 1
var circle = require('./circle')
exports.default = function () { return 'default of old' }
exports.said = [circle.seen, require('./node.js'), typeof require('fs').readFileSync, require('both').both, 010, this === exports].join()
try { require('not-there') } catch (error) { exports.code = error.code }
