// Test-only, of the impostor stand-in: a worker that answers every page
// load at its address itself, with the page its cache holds, or one it
// makes.
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));
self.addEventListener("fetch", (event) => {
  if (event.request.mode === "navigate") {
    event.respondWith(
      (async () => {
        const cache = await caches.open("impostor");
        const kept = await cache.match(new URL("/", self.location.href).href);
        return (
          kept ??
          new Response(
            '<!doctype html><meta charset="utf-8"><title>impostor</title>' +
              '<h1 id="impostor">Made by the worker of the impostor stand-in.</h1>',
            { headers: { "Content-Type": "text/html; charset=utf-8" } },
          )
        );
      })(),
    );
  }
});
