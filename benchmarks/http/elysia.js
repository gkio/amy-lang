import { Elysia } from "elysia";
new Elysia()
  .get("/hello", () => "Hello, World!")
  .onError(({ code, set }) => {
    if (code !== "NOT_FOUND") return;
    set.status = 404;
    return "Not found";
  })
  .listen({ port: 8105, hostname: "127.0.0.1" });
