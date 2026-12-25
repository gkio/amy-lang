window.log.push("waits starts")
export const ready = await new Promise((done) => setTimeout(() => done("ready"), 5))
window.log.push("waits ends")
