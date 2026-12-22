const cacheName = "beta-booksplice-b5d6c17a278817b7";
const files = ["index.html","picker.js","app.js","covers.js","updates.js","metadata.js","sources.js","exchange.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","epub.wasm","epub.js","ebook.js","catalog.js","batch.js","worker.js","notices.txt"];
const hashes = {"index.html":"8cea9738ce9963f47c45e7d257ae8e18617bb1d7d6b644ac3c7a208a7a4e5b75","picker.js":"ced98d7d3967d4cdc177e8f0cb6d9cedef3b3a948883c82921b536fbf3fea8a2","app.js":"c60c3418d4733fb5937470ef11df85a281a331629be3b0e81159f5f713227780","covers.js":"82cc992934784abb9584cfdba3672e9c95b8d70ab4602f664ac352e1351f54a4","updates.js":"56bd309de6f8a804b0c45bc812a91dddf739889df2188a47bd144656fcb2466f","metadata.js":"1b143494ff87fb1762707b1147a75a71a3369d7cbcaf9e1ed393935255ed1411","sources.js":"51e8141287ec538a84be5440fdc99c265207b0789810b55447cb5d61fce63258","exchange.js":"f76ac64f106332208335604e07beaf5f72faabe87a95430771709065d63a1a7c","app.css":"82de225234cdfc9f9d0738cb8f98b9e2d782a674e4343aaa0a168dfd139bf643","manifest.webmanifest":"888e18a312f7337afff21f97ba969637dbafc8b05f11f0481451d6a98bfc9116","icon.png":"2967bb5965645a2bd891acb3b4ac8e3a46a8fedcc516e63c1e8c3ada9a4e0337","icon-192.png":"8a40c3b326276933b7c86244eefe735f8350cb91ba1afccc8c7805a4c3a22b7a","credits.wasm":"3a9894ca47ba1da77ea3afd8d05e022dabcfc45bbab4fd8e863304b2469b8aaf","epub.wasm":"43b652ce325fbed5be7b774b389e3db8884689735db4eee277b3e306d2b5052d","epub.js":"da470e29564c4bd6594eca2c058a608bbaf1c5b0639c4581f1deb4e76e6c4413","ebook.js":"6b33fd0b5b92f2447394a9674d71b731371e6d3250dd9d05b4e9bd0dd7ae284b","catalog.js":"fe819f7405f9c6a3fd3d6e8e6c0e68ff185cd51e4bf8bc546d8e8ef97d3a269c","batch.js":"6f2c1619f97d92b478fbd608e767f432de8070046f95c774bb42124a2e2d4f30","worker.js":"86bfafbf8076816f7ff30e07df4eb33396a274d815b108c8cb8f496432c3dc61","notices.txt":"416fb3184c245433f56cb5e16d31a1ecb845a2bd05240a0173632b14c18d8a73"};
self.addEventListener("message", (event) => {
  if (event.data?.type === "BOOKSPLICE_VERSION")
    event.source?.postMessage({
      type: "BOOKSPLICE_VERSION",
      build: "b5d6c17a278817b7",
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
