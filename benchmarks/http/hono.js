import { Hono } from "hono";
const app = new Hono();
app.get("/hello", (c) => c.text("Hello, World!"));
app.notFound((c) => c.text("Not found", 404));
Bun.serve({ port: 8104, hostname: "127.0.0.1", fetch: app.fetch });
