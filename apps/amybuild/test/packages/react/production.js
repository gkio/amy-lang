'use strict'
/* The same without React Refresh, and with what a production build calls. */
const draw = (node) => {
  if (node === null || typeof node !== 'object') return node === undefined || typeof node === 'boolean' ? '' : String(node)
  if (Array.isArray(node)) return node.map(draw).join('')
  if (typeof node.type === 'string') return '<' + node.type + (node.key ? ' key=' + node.key : '') + (node.props.id ? ' id="' + node.props.id + '"' : '') + '>' + draw(node.props.children) + '</' + node.type + '>'
  return typeof node.type === 'function' ? draw(node.type(node.props)) : draw(node.props.children)
}
exports.jsx = exports.jsxs = (type, props, key) => ({ type, props, key })
exports.Fragment = Symbol.for('fragment')
exports.useState = (first) => [first, () => {}]
exports.render = (box, element) => { box.innerHTML = draw(element) }
