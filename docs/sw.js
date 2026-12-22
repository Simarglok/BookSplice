const cacheName = "booksplice-ba02a90c831b9fde";
const files = ["index.html","picker.js","app.js","covers.js","updates.js","metadata.js","sources.js","exchange.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","epub.wasm","epub.js","ebook.js","catalog.js","batch.js","worker.js","notices.txt"];
const hashes = {"index.html":"a0bfca7a66b23f25b56f03e7a41c0e2de6df04cfbc6157ca8ae19d62298508ef","picker.js":"ced98d7d3967d4cdc177e8f0cb6d9cedef3b3a948883c82921b536fbf3fea8a2","app.js":"d3623efb5361fc103b4733e5eb1796c8352a845c62e56a267e2fd9560f328871","covers.js":"82cc992934784abb9584cfdba3672e9c95b8d70ab4602f664ac352e1351f54a4","updates.js":"56bd309de6f8a804b0c45bc812a91dddf739889df2188a47bd144656fcb2466f","metadata.js":"1b143494ff87fb1762707b1147a75a71a3369d7cbcaf9e1ed393935255ed1411","sources.js":"51e8141287ec538a84be5440fdc99c265207b0789810b55447cb5d61fce63258","exchange.js":"be453a1b8fb393149aec70f74f18b6e989db62d2ec3a0123097e45f4d066c56c","app.css":"4f059cfc65b849e062f16ac736a2e7a86b57796bbf5397aa299536017c86e7c1","manifest.webmanifest":"aa1a2735ada65f60b2dbb99dbf648233a6345efeadc46b186bc3262404e05d70","icon.png":"2967bb5965645a2bd891acb3b4ac8e3a46a8fedcc516e63c1e8c3ada9a4e0337","icon-192.png":"8a40c3b326276933b7c86244eefe735f8350cb91ba1afccc8c7805a4c3a22b7a","credits.wasm":"3a9894ca47ba1da77ea3afd8d05e022dabcfc45bbab4fd8e863304b2469b8aaf","epub.wasm":"413adfba1987345376bed205975f9639b791ad5a5d12275da9af7875473d606a","epub.js":"8b9788e4ae90139fe1afc00df7d0630800b9b4359dc7afb986d420b17c9d52d1","ebook.js":"e051207d04822f38275215e434a233cf046505c847601f441450a087feca920d","catalog.js":"fe819f7405f9c6a3fd3d6e8e6c0e68ff185cd51e4bf8bc546d8e8ef97d3a269c","batch.js":"6f2c1619f97d92b478fbd608e767f432de8070046f95c774bb42124a2e2d4f30","worker.js":"630d2f52a4a6c1653845a0f8eed3f9731179a8f775ce8d9acaef3198297678e2","notices.txt":"8df2f988a93f764935f1b7d209394d5ddda6b6ba8c037372478ec32b4b8afba3"};
self.addEventListener("message", (event) => {
  if (event.data?.type === "BOOKSPLICE_VERSION")
    event.source?.postMessage({
      type: "BOOKSPLICE_VERSION",
      build: "ba02a90c831b9fde",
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
