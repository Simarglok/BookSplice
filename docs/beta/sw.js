const cacheName = "beta-booksplice-561164fb738ae788";
const files = ["index.html","text.js","picker.js","app.js","covers.js","updates.js","metadata.js","sources.js","exchange.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","epub.wasm","epub.js","ebook.js","catalog.js","batch.js","worker.js","notices.txt"];
const hashes = {"index.html":"6b8e772218a9cefdde57732ae3e91f416b9651df8e702106fdadb4d019bdb6f3","text.js":"f2397b432d6d48375f539962b9a92e00d9a7837e42525f11ea569bd2c2c7f732","picker.js":"ced98d7d3967d4cdc177e8f0cb6d9cedef3b3a948883c82921b536fbf3fea8a2","app.js":"ceed906412b86ac8f15ff025f11e1d7a54e6c4a2d5eb349525162f46723f3637","covers.js":"82cc992934784abb9584cfdba3672e9c95b8d70ab4602f664ac352e1351f54a4","updates.js":"56bd309de6f8a804b0c45bc812a91dddf739889df2188a47bd144656fcb2466f","metadata.js":"1b143494ff87fb1762707b1147a75a71a3369d7cbcaf9e1ed393935255ed1411","sources.js":"51e8141287ec538a84be5440fdc99c265207b0789810b55447cb5d61fce63258","exchange.js":"f76ac64f106332208335604e07beaf5f72faabe87a95430771709065d63a1a7c","app.css":"1bb34b42a5bd156e9371d86080eca1cc62a0a054b66d575bc3280356ca3bd078","manifest.webmanifest":"888e18a312f7337afff21f97ba969637dbafc8b05f11f0481451d6a98bfc9116","icon.png":"2967bb5965645a2bd891acb3b4ac8e3a46a8fedcc516e63c1e8c3ada9a4e0337","icon-192.png":"8a40c3b326276933b7c86244eefe735f8350cb91ba1afccc8c7805a4c3a22b7a","credits.wasm":"3a9894ca47ba1da77ea3afd8d05e022dabcfc45bbab4fd8e863304b2469b8aaf","epub.wasm":"48ab1fea420276c1e470a42d433b850e1e39f7b55d47b1ec84f680fc5b22b8e1","epub.js":"a944c386deb05f8665e6ce4b4cd406d62931ece25a13b9bf719f2ee9e5d33d06","ebook.js":"f40df09d012812272405c75523ff14f08871af15d309aff5832cdcb76b278522","catalog.js":"f76d3a803c86539732cdcd95249cc86acdb749c9523adca33bcbe7cbcfe3a955","batch.js":"6f2c1619f97d92b478fbd608e767f432de8070046f95c774bb42124a2e2d4f30","worker.js":"86bfafbf8076816f7ff30e07df4eb33396a274d815b108c8cb8f496432c3dc61","notices.txt":"029086d7e4b14749868cd7cfda4ec27dc3ba49e79165ef68007ed4d43fbab671"};
self.addEventListener("message", (event) => {
  if (event.data?.type === "BOOKSPLICE_VERSION")
    event.source?.postMessage({
      type: "BOOKSPLICE_VERSION",
      build: "561164fb738ae788",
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
