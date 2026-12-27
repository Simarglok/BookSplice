const cacheName = "beta-booksplice-c365dc01549488cf";
const files = ["index.html","text.js","picker.js","app.js","covers.js","updates.js","metadata.js","sources.js","exchange.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","epub.wasm","epub.js","ebook.js","catalog.js","batch.js","worker.js","notices.txt"];
const hashes = {"index.html":"26cb38605924ae58e5fb33e637f2326dd8847d1d505a6a779a8d35e1b3f7fdd3","text.js":"a4fcfd0b3f6b95b0a2bd1d4949635064c49695cc1644290133b17cf1b2de41e5","picker.js":"ced98d7d3967d4cdc177e8f0cb6d9cedef3b3a948883c82921b536fbf3fea8a2","app.js":"01b1cc04e225ddd4dcfed8309f15e61a30bbccb588c894bacc38055b2be18d8b","covers.js":"82cc992934784abb9584cfdba3672e9c95b8d70ab4602f664ac352e1351f54a4","updates.js":"56bd309de6f8a804b0c45bc812a91dddf739889df2188a47bd144656fcb2466f","metadata.js":"1b143494ff87fb1762707b1147a75a71a3369d7cbcaf9e1ed393935255ed1411","sources.js":"51e8141287ec538a84be5440fdc99c265207b0789810b55447cb5d61fce63258","exchange.js":"f76ac64f106332208335604e07beaf5f72faabe87a95430771709065d63a1a7c","app.css":"1bb34b42a5bd156e9371d86080eca1cc62a0a054b66d575bc3280356ca3bd078","manifest.webmanifest":"888e18a312f7337afff21f97ba969637dbafc8b05f11f0481451d6a98bfc9116","icon.png":"2967bb5965645a2bd891acb3b4ac8e3a46a8fedcc516e63c1e8c3ada9a4e0337","icon-192.png":"8a40c3b326276933b7c86244eefe735f8350cb91ba1afccc8c7805a4c3a22b7a","credits.wasm":"3a9894ca47ba1da77ea3afd8d05e022dabcfc45bbab4fd8e863304b2469b8aaf","epub.wasm":"db0ac004d24baded06d0a76ae4001d3a027c97dd86002ffb2b29f0f85773f400","epub.js":"a944c386deb05f8665e6ce4b4cd406d62931ece25a13b9bf719f2ee9e5d33d06","ebook.js":"501fe4e0376b8921bde8eccb6925b56af80c33004cec5807fe23c815201193ad","catalog.js":"f76d3a803c86539732cdcd95249cc86acdb749c9523adca33bcbe7cbcfe3a955","batch.js":"2aed2e5082ab752fb5948fa9e5ed3a8addbea02dc5c20d36765aa7ad7a9647f0","worker.js":"86bfafbf8076816f7ff30e07df4eb33396a274d815b108c8cb8f496432c3dc61","notices.txt":"2f92373be0a65d958e7b31fd97ed81b94ae426c0d617b8d933502899fe123d38"};
self.addEventListener("message", (event) => {
  if (event.data?.type === "BOOKSPLICE_VERSION")
    event.source?.postMessage({
      type: "BOOKSPLICE_VERSION",
      build: "c365dc01549488cf",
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
