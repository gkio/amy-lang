import { shared } from './shared.js'
import { ready } from './ready.js'
import { load } from './load.js'

// What is loaded needs `shared` and `ready`, which the page has already, while the page still waits for it.
const { late } = await load()
window.finished = [late, ready, shared.count].join()
