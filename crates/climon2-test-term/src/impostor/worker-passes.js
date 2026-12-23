// Test-only, of the impostor stand-in: a worker that stays in the browser
// and answers nothing itself, so a page at its address loads from whoever
// answers there.
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));
