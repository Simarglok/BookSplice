// Each page only listens to the worker for its own installation scope.
export function updates(inUse) {
  const sw = navigator.serviceWorker;
  const button = document.querySelector("#updateApp");
  if (!sw || !button) {
    if (button) button.hidden = true;
    return;
  }
  const status = document.querySelector("#updateStatus");
  const scope = new URL("./", location.href).href;
  const script = new URL("sw.js", scope).href;
  const build = document.documentElement.dataset.build;
  const say = (en, ru) => (document.documentElement.lang === "ru" ? ru : en);
  let registration,
    loading = false,
    pending = false,
    reloading = false,
    last = 0;
  const text = (en, ru) => {
    status.textContent = say(en, ru);
  };
  function apply() {
    if (!pending || reloading) return;
    if (inUse()) {
      text(
        "Update ready. Finish your book and choose New book to update.",
        "Обновление готово. Завершите работу и нажмите «Новая книга» для обновления.",
      );
      return;
    }
    if (document.hidden) return;
    reloading = true;
    location.reload();
  }
  function identify() {
    const worker = sw.controller;
    if (worker?.scriptURL === script)
      worker.postMessage({ type: "BOOKSPLICE_VERSION" });
  }
  sw.addEventListener("message", (event) => {
    if (
      event.source !== sw.controller ||
      event.source?.scriptURL !== script ||
      event.data?.type !== "BOOKSPLICE_VERSION" ||
      !event.data.build ||
      !build
    )
      return;
    pending = event.data.build !== build;
    if (pending) apply();
  });
  sw.addEventListener("controllerchange", identify);
  function watch(worker) {
    if (!worker) return;
    worker.addEventListener("statechange", () => {
      if (worker.state === "activated") identify();
      if (worker.state === "redundant" && !pending)
        text(
          "Update unavailable. Try again later.",
          "Не удалось обновить. Повторите позже.",
        );
    });
  }
  async function check(manual = false) {
    apply();
    if (
      loading ||
      pending ||
      reloading ||
      (!manual && Date.now() - last < 30000)
    )
      return;
    loading = true;
    last = Date.now();
    button.disabled = true;
    if (manual) text("Checking…", "Проверка…");
    try {
      if (navigator.onLine === false) throw Error("offline");
      if (!registration) {
        registration = await sw.register(script, {
          scope,
          updateViaCache: "none",
        });
        registration.addEventListener("updatefound", () =>
          watch(registration.installing),
        );
        watch(registration.installing);
      }
      if (!registration.installing) await registration.update();
      identify();
      if (manual && !pending) {
        if (registration.installing || registration.waiting)
          text("Downloading update…", "Загрузка обновления…");
        else text("Up to date", "Установлена последняя версия");
      }
    } catch {
      registration = null;
      last = 0;
      if (manual)
        text(
          "Could not check. Try again online.",
          "Не удалось проверить. Проверьте подключение.",
        );
    } finally {
      loading = false;
      button.disabled = false;
    }
  }
  button.onclick = () => check(true);
  window.addEventListener("online", () => {
    last = 0;
    check();
  });
  window.addEventListener("pageshow", () => {
    identify();
    check();
  });
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) {
      identify();
      check();
    }
  });
  document
    .querySelector("#reset")
    .addEventListener("click", () => setTimeout(apply, 0));
  window.setInterval(
    () => {
      if (!document.hidden) check();
    },
    15 * 60 * 1000,
  );
  identify();
  check();
}
