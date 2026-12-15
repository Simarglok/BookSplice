const cacheName = "booksplice-7c25eab358246000";
const files = ["index.html","app.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","worker.js","notices.txt"];
self.addEventListener("install", (e) =>
  e.waitUntil(
    (async () => {
      const cache = await caches.open(cacheName);
      await cache.addAll(
        files.map((f) => new Request("./" + f, { cache: "reload" })),
      );
    })(),
  ),
);
self.addEventListener("activate", (e) =>
  e.waitUntil(
    (async () => {
      for (const k of await caches.keys())
        if (k.startsWith("booksplice-") && k !== cacheName)
          await caches.delete(k);
      await self.clients.claim();
    })(),
  ),
);
self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url),
    base = new URL(self.registration.scope);
  if (
    e.request.method !== "GET" ||
    url.origin !== base.origin ||
    !url.pathname.startsWith(base.pathname)
  )
    return;
  const f = url.pathname.slice(base.pathname.length) || "index.html";
  if (files.includes(f))
    e.respondWith(
      caches
        .open(cacheName)
        .then(async (c) => (await c.match("./" + f)) || fetch(e.request)),
    );
});
