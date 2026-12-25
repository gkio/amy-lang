export const a = "a", { b, c: [d = "d"] } = { b: "b", c: [] }
export const list = [a, b, d]
list.self = function () { return this === list }
export let count = 0
export function up() { count++; return count }
const text = "named"
export { text as "a name" }
export default a + b // no line behind this