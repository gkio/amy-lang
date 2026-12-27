// `client.mjs URL REQUESTS TASKS CERT`: the same with `fetch`, for Node and Bun. The certificate comes from NODE_EXTRA_CA_CERTS.
const [url, requests, tasks] = process.argv.slice(2)
let sum = 0
async function work() {
  for (let i = 0; i < Math.floor(requests / tasks); i++) {
    const answer = await fetch(url)
    for await (const piece of answer.body) sum += piece.length
  }
}
await Promise.all(Array.from({ length: Number(tasks) }, work))
console.log(sum)
