const cacheName = "beta-booksplice-31db37614df2ef4b";
const files = ["index.html","picker.js","app.js","metadata.js","exchange.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","worker.js","notices.txt","updates.js"];
const hashes = {"index.html":"709a33f190b39baae5c9c19715f181e82ec1369d8111a4740b97d8c0ed6e5bf9","picker.js":"ced98d7d3967d4cdc177e8f0cb6d9cedef3b3a948883c82921b536fbf3fea8a2","app.js":"1b3fc461d401b28a93f7ac8204f06504f6b2d3c369dd7da3ce32b5fc96c1a3fd","metadata.js":"eed076d17e0871f6701575e59a068f56ef26c1a5f17e3cdd6f93396157b528b5","exchange.js":"63122dd7686ca416da81d8504902397b52b61fd335f6c88d60803d31781308ca","app.css":"a210a6cf1cbc93d92f21d5addad84a1979623b6ec99576c412adb291a7cbec63","manifest.webmanifest":"888e18a312f7337afff21f97ba969637dbafc8b05f11f0481451d6a98bfc9116","icon.png":"2967bb5965645a2bd891acb3b4ac8e3a46a8fedcc516e63c1e8c3ada9a4e0337","icon-192.png":"8a40c3b326276933b7c86244eefe735f8350cb91ba1afccc8c7805a4c3a22b7a","credits.wasm":"3a9894ca47ba1da77ea3afd8d05e022dabcfc45bbab4fd8e863304b2469b8aaf","worker.js":"589241aa818b8220dcbff3316b8deef0487f3bac299cc8c099fce70b7451c1a2","notices.txt":"332a04b3c9eba3ed2e2c82828b5f2d911c192f55847e14f93af5db1f36ab3f3c","updates.js":"56bd309de6f8a804b0c45bc812a91dddf739889df2188a47bd144656fcb2466f"};
self.addEventListener("message", (event) => {
  if (event.data?.type === "BOOKSPLICE_VERSION")
    event.source?.postMessage({
      type: "BOOKSPLICE_VERSION",
      build: "31db37614df2ef4b",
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
