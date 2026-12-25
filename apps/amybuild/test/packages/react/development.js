'use strict'
/* Draws components and tells React Refresh about it, but keeps no state: just enough to see what it is told. */
"production" !== process.env.NODE_ENV && (function () {
  let family = () => undefined
  const root = { current: { memoizedState: null } }
  const draw = (node) => {
    if (node === null || typeof node !== 'object') return node === undefined || typeof node === 'boolean' ? '' : String(node)
    if (Array.isArray(node)) return node.map(draw).join('')
    if (typeof node.type === 'string') return '<' + node.type + (node.key ? ' key=' + node.key : '') + (node.props.id ? ' id="' + node.props.id + '"' : '') + '>' + draw(node.props.children) + '</' + node.type + '>'
    const type = family(node.type)?.current ?? node.type
    return typeof type === 'function' ? draw(type(node.props)) : draw(node.props.children)
  }
  const show = () => { root.box.innerHTML = draw(root.current.memoizedState.element) }
  const hook = globalThis.__REACT_DEVTOOLS_GLOBAL_HOOK__
  const id = hook.inject({
    setRefreshHandler: (find) => { family = find },
    scheduleRoot() {},
    scheduleRefresh: (_, update) => {
      (window.refreshed ??= []).push([update.updatedFamilies.size, update.staleFamilies.size].join())
      show()
    },
  })
  exports.jsxDEV = (type, props, key) => ({ type, props, key })
  exports.Fragment = Symbol.for('fragment')
  exports.useState = (first) => [first, () => {}]
  exports.render = (box, element) => {
    root.box = box
    root.current.memoizedState = { element }
    show()
    hook.onCommitFiberRoot(id, root)
  }
})()
