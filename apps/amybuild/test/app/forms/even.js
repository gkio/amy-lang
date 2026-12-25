import { odd, fromOdd } from "./odd.js"
export function even(n) { return n === 0 ? true : odd(n - 1) }
export const fromEven = "even " + fromOdd
export const table = { odd }
window.log.push("even")
