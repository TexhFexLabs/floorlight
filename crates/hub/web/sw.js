// floorlight service worker (P3.3.3): makes the client installable and keeps the hashed
// assets for offline starts. It is registered only in a secure context (HTTPS).
// Hashed assets never change, so they are served from the cache first; everything else
// (the page, the pairing form) goes to the network first. The WebSocket is not touched.
const CACHE = "floorlight-v1";
const HASHED = /-[0-9a-f]{16}\.(js|wasm)$/;

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));

self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.origin !== location.origin || url.pathname === "/ws") {
    return;
  }
  if (HASHED.test(url.pathname)) {
    e.respondWith(
      caches.open(CACHE).then(async (c) => {
        const hit = await c.match(e.request);
        if (hit) return hit;
        const res = await fetch(e.request);
        if (res.ok) c.put(e.request, res.clone());
        return res;
      })
    );
    return;
  }
  e.respondWith(
    fetch(e.request).catch(() => caches.match(e.request).then((r) => r || Response.error()))
  );
});
