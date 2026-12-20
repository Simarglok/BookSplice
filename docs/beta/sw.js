const cacheName = "beta-booksplice-2dc40984036c0cbe";
const files = ["index.html","picker.js","app.js","covers.js","updates.js","metadata.js","sources.js","exchange.js","app.css","manifest.webmanifest","icon.png","icon-192.png","credits.wasm","epub.wasm","epub.js","ebook.js","worker.js","notices.txt"];
const hashes = {"index.html":"8b8874e89619d28c3c14d86efe358a8ea104d0c2a5763ccfcd756dac9a3553a6","picker.js":"ced98d7d3967d4cdc177e8f0cb6d9cedef3b3a948883c82921b536fbf3fea8a2","app.js":"5a4436eba9879c2322e68bf135e4d438bd02c35abbbb572eb0af213c74ff0b28","covers.js":"c5b74ca9fa210ad0820bc78c6a0d012fe58c633d27c640e67826fb4bfc82b1fd","updates.js":"56bd309de6f8a804b0c45bc812a91dddf739889df2188a47bd144656fcb2466f","metadata.js":"1b143494ff87fb1762707b1147a75a71a3369d7cbcaf9e1ed393935255ed1411","sources.js":"51e8141287ec538a84be5440fdc99c265207b0789810b55447cb5d61fce63258","exchange.js":"f76ac64f106332208335604e07beaf5f72faabe87a95430771709065d63a1a7c","app.css":"7102a94f00fb964bc09f711f154e5219ae67ac7dea184c38969f9a627f42c4d2","manifest.webmanifest":"888e18a312f7337afff21f97ba969637dbafc8b05f11f0481451d6a98bfc9116","icon.png":"2967bb5965645a2bd891acb3b4ac8e3a46a8fedcc516e63c1e8c3ada9a4e0337","icon-192.png":"8a40c3b326276933b7c86244eefe735f8350cb91ba1afccc8c7805a4c3a22b7a","credits.wasm":"3a9894ca47ba1da77ea3afd8d05e022dabcfc45bbab4fd8e863304b2469b8aaf","epub.wasm":"5bb37ca4ed3ece9ecf22907d713becf9d0979b7bf201253b3cc1b3d83f338957","epub.js":"54d332ac98ea677e063caed33412494b3c23c938d2f97164de124aa0ced379ab","ebook.js":"ae90cf2e5a91c73be8067593c21cca0d9d34ef254716fc85ac85f488ac33fe54","worker.js":"33661371fc0165c869b67916c0b978a29f905713c2cef75cc59cba8965faaa3c","notices.txt":"f457109f2e3c83a71e62835b8666d5e34c01bcf980f942d8dc2cbfcec8fa963c"};
self.addEventListener("message", (event) => {
  if (event.data?.type === "BOOKSPLICE_VERSION")
    event.source?.postMessage({
      type: "BOOKSPLICE_VERSION",
      build: "2dc40984036c0cbe",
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
