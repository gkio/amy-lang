import { createServer } from "node:http";

createServer((request, response) => {
  const [status, text] = request.url === "/hello" ? [200, "Hello, World!"] : [404, "Not found"];
  response.writeHead(status, { "Content-Type": "text/plain;charset=utf-8", "Content-Length": text.length });
  response.end(text);
}).listen(8106, "127.0.0.1");
