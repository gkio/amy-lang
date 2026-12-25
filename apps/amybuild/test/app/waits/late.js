import { shared } from './shared.js'
import { ready } from './ready.js'
shared.count++
export const late = `late ${ready}`
