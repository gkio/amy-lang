Bun.serve({
  port: 8102,
  hostname: "127.0.0.1",
  routes: { "/hello": () => new Response("Hello, World!") },
  fetch: () => new Response("Not found", { status: 404 }),
});
