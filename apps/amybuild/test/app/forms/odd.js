import { even, fromEven } from "./even.js"
import * as whole from "./even.js"
export const odd = (n) => n === 0 ? false : even(n - 1)
// Functions of the other one work already, its constants do not.
export const fromOdd = "odd " + even(0)
try { window.log.push(fromEven) } catch (error) { window.log.push("odd " + (typeof whole)) }
