Bun.serve({
  port: 8102,
  hostname: "127.0.0.1",
  // So that several processes can share the port.
  reusePort: "WORKERS" in process.env,
  routes: { "/hello": () => new Response("Hello, World!") },
  fetch: () => new Response("Not found", { status: 404 }),
});
