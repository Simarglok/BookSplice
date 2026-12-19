const cacheName = "beta-booksplice-487c0c28e96f7e4d";
const files = ["index.html","picker.js","app.js","covers.js","updates.js","metadata.js","sources.js","exchange.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","worker.js","notices.txt"];
const hashes = {"index.html":"f2373d1d498fed3513756839e194f360979e58cfd74960ded584c84311a57668","picker.js":"ced98d7d3967d4cdc177e8f0cb6d9cedef3b3a948883c82921b536fbf3fea8a2","app.js":"f4633cc4a041ff94f17d8cd2a09e4f570d1ccfad6ac194cbb5d3efd412c427ea","covers.js":"07ec390167fa2dac1007f892d65d73d979252a57d3d99b81b13619e82e05be16","updates.js":"56bd309de6f8a804b0c45bc812a91dddf739889df2188a47bd144656fcb2466f","metadata.js":"1b143494ff87fb1762707b1147a75a71a3369d7cbcaf9e1ed393935255ed1411","sources.js":"51e8141287ec538a84be5440fdc99c265207b0789810b55447cb5d61fce63258","exchange.js":"f76ac64f106332208335604e07beaf5f72faabe87a95430771709065d63a1a7c","app.css":"dc47566e196469d2ab038b474a3a714d3cbb9846e015a59fc0b94abf8f50aefc","manifest.webmanifest":"888e18a312f7337afff21f97ba969637dbafc8b05f11f0481451d6a98bfc9116","icon.png":"2967bb5965645a2bd891acb3b4ac8e3a46a8fedcc516e63c1e8c3ada9a4e0337","icon-192.png":"8a40c3b326276933b7c86244eefe735f8350cb91ba1afccc8c7805a4c3a22b7a","credits.wasm":"3a9894ca47ba1da77ea3afd8d05e022dabcfc45bbab4fd8e863304b2469b8aaf","worker.js":"33661371fc0165c869b67916c0b978a29f905713c2cef75cc59cba8965faaa3c","notices.txt":"3cd5eb2e2d0397cc7b1cd1785e2771265e1684fa932e1f00e1794b8a187ef28f"};
self.addEventListener("message", (event) => {
  if (event.data?.type === "BOOKSPLICE_VERSION")
    event.source?.postMessage({
      type: "BOOKSPLICE_VERSION",
      build: "487c0c28e96f7e4d",
    });
});
self.addEventListener("install", (e) =>
  e.waitUntil(
    (async () => {
      const cache = await caches.open(cacheName);
      // Request this build explicitly so HTTP caches cannot seed a new
      // offline cache with the previous release's entry page.
      await Promise.all(
        files.map(async (f) => {
          const res = await fetch("./" + f + "?build=" + cacheName, {
            cache: "reload",
          });
          if (!res.ok) throw Error(f);
          // A partially propagated deployment must not replace the working app.
          const raw = await res.clone().arrayBuffer();
          const hash = Array.from(
            new Uint8Array(await crypto.subtle.digest("SHA-256", raw)),
            (b) => b.toString(16).padStart(2, "0"),
          ).join("");
          if (hash !== hashes[f]) throw Error("Mixed build: " + f);
          await cache.put("./" + f, res);
        }),
      );
      await self.skipWaiting();
    })(),
  ),
);
self.addEventListener("activate", (e) =>
  e.waitUntil(
    (async () => {
      for (const k of await caches.keys())
        if (k.startsWith("beta-booksplice-") && k !== cacheName)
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
  if (
    e.request.mode === "navigate" &&
    ["app/", "app/index.html", "app/files.html"].includes(f)
  ) {
    e.respondWith(Response.redirect(base.href));
    return;
  }
  if (files.includes(f))
    e.respondWith(
      caches
        .open(cacheName)
        .then(async (c) => (await c.match("./" + f)) || fetch(e.request)),
    );
});
