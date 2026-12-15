// Existing installations may still launch inside the old /app/ scope.
// Take over on upgrade without interrupting an in-progress conversion.
self.addEventListener("install", (event) =>
  event.waitUntil(self.skipWaiting()),
);
self.addEventListener("activate", (event) =>
  event.waitUntil(self.clients.claim()),
);
self.addEventListener("fetch", (event) => {
  if (event.request.mode === "navigate") {
    event.respondWith(
      Response.redirect(
        new URL("../?migrate=web4", self.registration.scope).href,
      ),
    );
  }
});
