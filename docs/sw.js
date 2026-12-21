const cacheName = "booksplice-8cecaf1058f72763";
const files = ["index.html","picker.js","app.js","covers.js","updates.js","metadata.js","sources.js","exchange.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","epub.wasm","epub.js","ebook.js","catalog.js","batch.js","worker.js","notices.txt"];
const hashes = {"index.html":"b4614d1cc4ed2bb9d35d748a5faaa881513f5bfca5091b84c45204c986812fb2","picker.js":"ced98d7d3967d4cdc177e8f0cb6d9cedef3b3a948883c82921b536fbf3fea8a2","app.js":"29eeec9f40c25978f07b2b2c13cfa019d450643c1733e5fba925f4124564eefc","covers.js":"c5b74ca9fa210ad0820bc78c6a0d012fe58c633d27c640e67826fb4bfc82b1fd","updates.js":"56bd309de6f8a804b0c45bc812a91dddf739889df2188a47bd144656fcb2466f","metadata.js":"1b143494ff87fb1762707b1147a75a71a3369d7cbcaf9e1ed393935255ed1411","sources.js":"51e8141287ec538a84be5440fdc99c265207b0789810b55447cb5d61fce63258","exchange.js":"be453a1b8fb393149aec70f74f18b6e989db62d2ec3a0123097e45f4d066c56c","app.css":"4f059cfc65b849e062f16ac736a2e7a86b57796bbf5397aa299536017c86e7c1","manifest.webmanifest":"aa1a2735ada65f60b2dbb99dbf648233a6345efeadc46b186bc3262404e05d70","icon.png":"2967bb5965645a2bd891acb3b4ac8e3a46a8fedcc516e63c1e8c3ada9a4e0337","icon-192.png":"8a40c3b326276933b7c86244eefe735f8350cb91ba1afccc8c7805a4c3a22b7a","credits.wasm":"3a9894ca47ba1da77ea3afd8d05e022dabcfc45bbab4fd8e863304b2469b8aaf","epub.wasm":"02f88528069600c6e92c5dbe351d2aca17b3ab2eb905317f5f611d0622795b0c","epub.js":"8b9788e4ae90139fe1afc00df7d0630800b9b4359dc7afb986d420b17c9d52d1","ebook.js":"4ad004e74690c908c66dbedc3efbd9494fe1611f9ffed2f8c7dba0e50a27f002","catalog.js":"fe819f7405f9c6a3fd3d6e8e6c0e68ff185cd51e4bf8bc546d8e8ef97d3a269c","batch.js":"6f2c1619f97d92b478fbd608e767f432de8070046f95c774bb42124a2e2d4f30","worker.js":"40db292e3aea5ab714abeafcdd487545cef1acf3b3e4efd0c98f31e47ae52b6c","notices.txt":"8df2f988a93f764935f1b7d209394d5ddda6b6ba8c037372478ec32b4b8afba3"};
self.addEventListener("message", (event) => {
  if (event.data?.type === "BOOKSPLICE_VERSION")
    event.source?.postMessage({
      type: "BOOKSPLICE_VERSION",
      build: "8cecaf1058f72763",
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
