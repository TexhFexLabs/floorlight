// floorlight service worker (P3.3.3): makes the client installable and lets it start
// while the hub is unreachable. It is registered only in a secure context (HTTPS).
//
// - Hashed assets (`-<16 hex>.js|wasm`) never change, so they come from the cache first.
// - The page itself (`/`) goes to the network first; a good answer is kept, so the next
//   start works offline (the client then shows "reconnecting" until the hub is back).
//   A redirect (to `/pair`) is never kept.
// - Everything else (the pairing form, `/auth`) goes to the network, with the cache as
//   the fallback. The WebSocket is not touched.
//
// `cargo xtask web-build` replaces BUILD with the build's script hash, so every release
// has its own cache and a new worker; `activate` deletes the caches of older builds, so
// the old wasm files do not pile up (review M12).
//
// Paths are relative to the worker's scope: `/` on the hub's own port, the ingress prefix
// inside Home Assistant (P8.13.3).
const BUILD = "{{BUILD}}";
const CACHE = `floorlight-${BUILD}`;
const HASHED = /(?:\/assets\/[^/]+-[A-Za-z0-9_-]{8,}\.(js|css|woff2)|-[0-9a-f]{16}\.(js|wasm))$/;
const ROOT = new URL(self.registration.scope).pathname;

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) =>
  e.waitUntil(
    caches
      .keys()
      .then((names) =>
        Promise.all(
          names.filter((n) => n.startsWith("floorlight-") && n !== CACHE).map((n) => caches.delete(n))
        )
      )
      .then(() => self.clients.claim())
  )
);

self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (
    e.request.method !== "GET" ||
    url.origin !== location.origin ||
    url.pathname === ROOT + "ws" ||
    url.pathname === ROOT + "ws/web"
  ) {
    return;
  }
  const revGeometry = url.pathname === ROOT + "api/web/geometry" && url.searchParams.has("rev");
  if (HASHED.test(url.pathname) || revGeometry) {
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
  if (url.pathname === ROOT) {
    e.respondWith(
      fetch(e.request)
        .then((res) => {
          if (res.ok && !res.redirected) {
            const copy = res.clone();
            caches.open(CACHE).then((c) => c.put(ROOT, copy));
          }
          return res;
        })
        .catch(() => caches.match(ROOT).then((r) => r || Response.error()))
    );
    return;
  }
  e.respondWith(
    fetch(e.request).catch(() => caches.match(e.request).then((r) => r || Response.error()))
  );
});
