window.runs = (window.runs ?? 0) + 1
export let runs = window.runs
let value = 1
export const bump = () => value += 1
export const read = () => value
