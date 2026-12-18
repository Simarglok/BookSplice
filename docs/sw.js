const cacheName = "booksplice-6535aa11da1d3e06";
const files = ["index.html","picker.js","app.js","covers.js","updates.js","metadata.js","sources.js","exchange.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","worker.js","notices.txt"];
const hashes = {"index.html":"d49b2aa4b72f866cc285210aeab5faa03b7593ad7a68c273d7fd3127c36448ba","picker.js":"ced98d7d3967d4cdc177e8f0cb6d9cedef3b3a948883c82921b536fbf3fea8a2","app.js":"610076694687653bb2065c657bec152e14c5d0f1373e6850b123a70a8c0d38a9","covers.js":"07ec390167fa2dac1007f892d65d73d979252a57d3d99b81b13619e82e05be16","updates.js":"56bd309de6f8a804b0c45bc812a91dddf739889df2188a47bd144656fcb2466f","metadata.js":"07010df0918dba5daeab09089ee99919c9e90323eb02810b9a2a9a17787757f2","sources.js":"ee713a860125f4eb4b1028a282b8f814ac56b727071bc6f55e6b622d7d810bd1","exchange.js":"f0c3eebedf166150565127e7468bbea8f89e45331ba20d3b7dc470050513d746","app.css":"a539b52043b099a1309f18cebf1e9b7239b50e3a3b675e7cc14fd4f1d99cbaab","manifest.webmanifest":"aa1a2735ada65f60b2dbb99dbf648233a6345efeadc46b186bc3262404e05d70","icon.png":"2967bb5965645a2bd891acb3b4ac8e3a46a8fedcc516e63c1e8c3ada9a4e0337","icon-192.png":"8a40c3b326276933b7c86244eefe735f8350cb91ba1afccc8c7805a4c3a22b7a","credits.wasm":"3a9894ca47ba1da77ea3afd8d05e022dabcfc45bbab4fd8e863304b2469b8aaf","worker.js":"40db292e3aea5ab714abeafcdd487545cef1acf3b3e4efd0c98f31e47ae52b6c","notices.txt":"45e70564689b783d11a3afea5389321e0e79ce89b0e2759e6449a765406aecec"};
self.addEventListener("message", (event) => {
  if (event.data?.type === "BOOKSPLICE_VERSION")
    event.source?.postMessage({
      type: "BOOKSPLICE_VERSION",
      build: "6535aa11da1d3e06",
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
