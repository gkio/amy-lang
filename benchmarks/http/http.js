Bun.serve({
  port: 8102,
  hostname: "127.0.0.1",
  fetch(request) {
    const path = new URL(request.url).pathname;
    if (path === "/hello") return new Response("Hello, World!");
    return new Response("Not found", { status: 404 });
  },
});
