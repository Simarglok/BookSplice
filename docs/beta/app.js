import { updates } from "./updates.js";
import { exchange } from "./exchange.js";
// Old installations may have cached the former root-to-app redirect.
// The migration entry bypasses that HTTP cache once.
if (location.search === "?migrate=web4") {
  history.replaceState(history.state, "", "./");
}

const $ = (id) => document.getElementById(id);
const dict = {
  updateApp: ["Check for updates", "Проверить обновления"],
  findCover: ["Find cover", "Найти обложку"],
  coverInfo: [
    "Open Library receives your search text. Images may load from Internet Archive. Check the edition.",
    "Open Library получит текст поиска. Обложки могут загружаться из Internet Archive. Проверьте издание.",
  ],
  coverHint: ["Title and author", "Название и автор"],
  search: ["Search", "Найти"],
  searching: ["Searching…", "Идёт поиск…"],
  noCovers: [
    "No covers found. Try a shorter query.",
    "Обложек нет. Попробуйте сократить запрос.",
  ],
  coverError: [
    "Could not load covers. Try again.",
    "Не удалось загрузить обложки. Повторите поиск.",
  ],
  applyCover: ["Use cover", "Выбрать"],
  new: ["New book", "Новая книга"],
  system: ["System", "Системный"],
  heading: ["Create an audiobook", "Создать аудиокнигу"],
  private: ["Your files stay on this device", "Файлы остаются на устройстве"],
  cover: ["Add cover", "Добавить обложку"],
  removeCover: ["Remove cover", "Убрать обложку"],
  title: ["Title", "Название"],
  titleHint: ["Book title", "Название книги"],
  author: ["Author", "Автор"],
  narrator: ["Narrator", "Чтец"],
  parts: ["Book parts", "Части книги"],
  add: ["Add", "Добавить"],
  drop: ["Drop files or a folder here", "Перетащите файлы или папку"],
  hint: [
    "All parts will become one M4B audiobook.",
    "Все части станут одной аудиокнигой в M4B.",
  ],
  files: ["Choose files", "Выбрать файлы"],
  folder: ["Folder", "Папка"],
  cancel: ["Cancel", "Отменить"],
  create: ["Create M4B", "Создать M4B"],
  download: ["Save M4B", "Сохранить M4B"],
  native: ["Desktop version", "Для компьютера"],
  automatic: [
    "Automatic format detection",
    "Формат определяется автоматически",
  ],
  copy: ["AAC · Original quality", "AAC · Без перекодирования"],
  encode: ["AAC · High quality", "AAC · Высокое качество"],
  scan: ["Reading files", "Чтение файлов"],
  run: ["Creating M4B", "Создание M4B"],
  working: ["Working", "Обработка"],
  up: ["Move up", "Выше"],
  down: ["Move down", "Ниже"],
  remove: ["Remove", "Удалить"],
  chapters: ["Chapters", "Глав"],
  failed: ["Could not finish", "Не удалось завершить"],
  saved: ["M4B saved", "M4B сохранён"],
  ready: [
    "Ready. Save the book before leaving this page.",
    "Готово. Сохраните книгу перед закрытием страницы.",
  ],
  skip: ["Skipped files", "Пропущено файлов"],
  mixed: [
    "Multiple albums. Review the list before creating one book.",
    "Несколько альбомов. Проверьте состав книги перед объединением.",
  ],
  confirm: ["Use these parts", "Состав верный"],
  duplicate: ["Already added", "Уже добавлено"],
  reset: ["Clear the current book?", "Очистить текущую книгу?"],
  image: [
    "Choose a JPEG or PNG under 12 MB.",
    "Выберите JPEG или PNG до 12 МБ.",
  ],
  stay: [
    "Keep this tab open until the file is ready.",
    "Оставьте вкладку открытой до окончания сборки.",
  ],
  unsupported: [
    "This browser cannot write the file locally. Try the desktop version or a recent Chrome or Safari in a regular window.",
    "Браузер не может записать файл локально. Используйте приложение или обычное окно новой версии Chrome или Safari.",
  ],
  quota: [
    "Not enough temporary storage. Try a regular Chrome window or the desktop version.",
    "Не хватает временного места. Попробуйте обычное окно Chrome или приложение.",
  ],
  saveFirst: [
    "Save the finished book before changing the project. Continue?",
    "Сохраните готовую книгу перед изменениями. Продолжить?",
  ],
  unavailable: [
    "No supported audio found.",
    "Не найдено подходящих аудиофайлов.",
  ],
  untitled: ["Enter a book title", "Введите название книги"],
  newName: [
    "Choose a new file name. Existing files are protected.",
    "Выберите новое имя. Существующие файлы защищены.",
  ],
};
let ru = false,
  tracks = [],
  cover = null,
  busy = "",
  review = false,
  worker,
  download = "",
  notice = "",
  detail = "",
  warn = false;
const tr = (k) => dict[k]?.[+ru] ?? k;
const fields = ["title", "author", "narrator"];
const duration = (n) =>
  [Math.floor(n / 3600), Math.floor(n / 60) % 60, Math.round(n) % 60]
    .map((x, i) => (i ? String(x).padStart(2, "0") : x))
    .join(":");
const lossless = () =>
  tracks.length &&
  tracks[0].copy &&
  tracks.every((t) => t.copy === tracks[0].copy);
const storage = "beta-booksplice-language";
try {
  $("language").value = localStorage.getItem(storage) || "auto";
} catch {}
function language() {
  const v = $("language").value;
  ru = v === "ru" || (v === "auto" && /^ru\b/i.test(navigator.language));
  document.documentElement.lang = ru ? "ru" : "en";
  for (const x of document.querySelectorAll("[data-t]"))
    x.textContent = tr(x.dataset.t);
  for (const x of document.querySelectorAll("[data-ph]"))
    x.placeholder = tr(x.dataset.ph);
  $("cover").setAttribute("aria-label", tr("cover"));
  render();
}
$("language").onchange = () => {
  try {
    localStorage.setItem(storage, $("language").value);
  } catch {}
  language();
};
function message(code = "", what = "", error = false) {
  notice = code;
  detail = what;
  warn = error;
  show();
}
function show() {
  if (review && !notice) notice = "mixed";
  const n = $("notice");
  n.hidden = !notice;
  n.classList.toggle("warn", warn);
  n.textContent = (notice ? tr(notice) : "") + (detail ? " · " + detail : "");
  if (review && tracks.length && !busy) {
    const b = document.createElement("button");
    b.textContent = tr("confirm");
    b.onclick = () => {
      review = false;
      message();
      render();
    };
    n.append(b);
  }
}
function clearDownload() {
  if (download) {
    URL.revokeObjectURL(download);
    download = "";
    worker?.postMessage({ type: "clean" });
  }
  $("download").removeAttribute("href");
}
function editable() {
  if (busy) return false;
  if (download && !confirm(tr("saveFirst"))) return false;
  clearDownload();
  return true;
}
function setCover(bytes) {
  if ($("preview").src) URL.revokeObjectURL($("preview").src);
  cover = bytes;
  $("coverText").hidden = !!cover;
  $("preview").hidden = $("clearCover").hidden = !cover;
  if (bytes)
    $("preview").src = URL.createObjectURL(
      new Blob([bytes], {
        type: bytes[0] === 137 ? "image/png" : "image/jpeg",
      }),
    );
  else $("preview").removeAttribute("src");
}
const lookup = exchange({
  tracks: () => tracks,
  editable,
  render,
  tr,
  duration,
});
function render() {
  lookup.sync(busy);
  const full = !!tracks.length;
  $("count").textContent = tracks.length;
  $("add").hidden = $("addFolder").hidden = !full || !!busy;
  $("drop").hidden = full || !!busy;
  $("busy").hidden = !busy;
  $("stage").textContent = tr(busy);
  $("list").hidden = !full || !!busy;
  $("reset").disabled = !!busy;
  for (const id of [...fields, "cover", "clearCover", "findCover"])
    $(id).disabled = !!busy;
  $("duration").textContent = duration(
    Math.round(tracks.reduce((sum, t) => sum + t.seconds, 0)),
  );
  $("mode").textContent = tr(
    full ? (lossless() ? "copy" : "encode") : "automatic",
  );
  $("create").disabled = !!busy || !full || review || !$("title").value.trim();
  $("create").hidden = !!download;
  $("download").hidden = !download;
  const list = $("list"),
    scroll = list.scrollTop;
  list.replaceChildren();
  tracks.forEach((t, i) => {
    const li = document.createElement("li"),
      number = document.createElement("span"),
      div = document.createElement("div"),
      name = document.createElement("span"),
      meta = document.createElement("small");
    name.textContent = t.title;
    name.title = t.file.name;
    number.textContent = String(i + 1).padStart(2, "0");
    meta.textContent = [
      t.codec.toUpperCase(),
      duration(Math.round(t.seconds)),
      tr("chapters") + " " + (t.chapters.length || 1),
    ].join(" · ");
    div.append(name, meta);
    li.append(number, div);
    for (const [k, s, d] of [
      ["up", "↑", -1],
      ["down", "↓", 1],
      ["remove", "×", 0],
    ]) {
      const b = document.createElement("button");
      b.textContent = s;
      b.title = tr(k);
      b.setAttribute("aria-label", tr(k) + " " + t.title);
      b.disabled = i + d < 0 || i + d >= tracks.length;
      b.onclick = () => {
        if (!editable()) return;
        lookup.clear();
        tracks.splice(i, 1);
        if (d) tracks.splice(i + d, 0, t);
        if (!tracks.length) {
          review = false;
          message();
        } else if (!review) message();
        render();
      };
      li.append(b);
    }
    list.append(li);
  });
  list.scrollTop = scroll;
  show();
}
function error(e) {
  console.error(e);
  busy = "";
  const text = e.message || String(e);
  if (text === "cancel" || e.name === "AbortError") message();
  else if (/quota|no space/i.test(text)) message("quota", "", true);
  else message("failed", text, true);
  render();
}
function receive({ data: d }) {
  if (d.type === "progress") {
    const percent = Math.round(Math.min(d.p, 1) * 100);
    $("percent").textContent = percent + "%";
    $("current").textContent = d.label;
    $("busy").querySelector("progress").value = d.p;
    return;
  }
  if (d.type === "error") return error(Error(d.message));
  busy = "";
  if (d.type === "scan") {
    const key = (f) => [f.name, f.size, f.lastModified].join("/");
    const known = new Set(tracks.map((x) => key(x.file)));
    const added = d.tracks.filter((t) => {
      if (known.has(key(t.file))) return false;
      known.add(key(t.file));
      return true;
    });
    if (!tracks.length && added.length) {
      const x = added[0];
      $("title").value ||=
        x.album ||
        (added.length > 1 && x.file.webkitRelativePath.split("/").at(-2)) ||
        x.title;
    }
    if (added.length && tracks.length) lookup.clear();
    tracks.push(...added);
    $("author").value ||= tracks.find((x) => x.artist)?.artist || "";
    $("narrator").value ||= tracks.find((x) => x.narrator)?.narrator || "";
    if (!cover && d.cover) setCover(d.cover);
    review =
      !!tracks.length &&
      (review ||
        !!d.skipped.length ||
        new Set(tracks.map((t) => t.album).filter(Boolean)).size > 1);
    if (d.skipped.length)
      message(
        "skip",
        d.skipped.length + " · " + d.skipped.slice(0, 2).join(", "),
        true,
      );
    else if (review) message("mixed", "", true);
    else if (!added.length && !d.cover)
      message(tracks.length ? "duplicate" : "unavailable", "", true);
    else message();
  } else {
    if (d.file) {
      download = URL.createObjectURL(d.file);
      $("download").href = download;
      $("download").download = filename();
    }
    message(
      download ? "ready" : "saved",
      duration(Math.round(d.frames / d.rate)) +
        " · " +
        tr("chapters") +
        " " +
        d.chapters +
        " · " +
        (d.bytes < 1e6
          ? Math.ceil(d.bytes / 1000) + " KB"
          : (d.bytes / 1e6).toFixed(1) + " MB"),
    );
  }
  render();
}
function start(type, payload) {
  if (!worker) {
    worker = new Worker("./worker.js");
    worker.onmessage = receive;
    worker.onerror = (e) => {
      worker.terminate();
      worker = null;
      error(e);
    };
  }
  busy = type;
  $("percent").textContent = "";
  $("current").textContent = "";
  $("busy").querySelector("progress").value = 0;
  $("cancel").disabled = false;
  message(type === "run" ? "stay" : "");
  render();
  worker.postMessage({ type, ru, ...payload });
}
function add(files) {
  if (!files.length || !editable()) return;
  start("scan", { files: [...files] });
}
for (const [src, dst] of [
  ["choose", "files"],
  ["add", "files"],
  ["folderBtn", "folderFiles"],
  ["addFolder", "folderFiles"],
  ["cover", "imageFile"],
])
  $(src).onclick = () => $(dst).click();
for (const id of ["files", "folderFiles"])
  $(id).onchange = (e) => {
    add(e.target.files);
    e.target.value = "";
  };
let coverReads = 0;
$("imageFile").onchange = async (e) => {
  const f = e.target.files[0];
  e.target.value = "";
  if (!f || !editable()) return;
  if (
    !["image/png", "image/jpeg"].includes(f.type) ||
    f.size > 12 * 1024 ** 2
  ) {
    message("image", "", true);
    render();
    return;
  }
  coverReads++;
  try {
    setCover(new Uint8Array(await f.arrayBuffer()));
  } finally {
    coverReads--;
  }
  message();
  render();
};
$("clearCover").onclick = () => {
  if (editable()) {
    setCover(null);
    message();
    render();
  }
};
$("reset").onclick = () => {
  if (
    (tracks.length || cover || fields.some((id) => $(id).value)) &&
    !confirm(tr(download ? "saveFirst" : "reset"))
  )
    return;
  clearDownload();
  lookup.clear();
  tracks = [];
  setCover(null);
  review = false;
  fields.forEach((id) => ($(id).value = ""));
  message();
  render();
};
for (const id of fields)
  $(id).oninput = () => {
    if (download || notice === "saved") {
      clearDownload();
      message();
    }
    $("create").disabled = !tracks.length || review || !$("title").value.trim();
    $("create").hidden = false;
    $("download").hidden = true;
  };
$("cancel").onclick = () => {
  $("cancel").disabled = true;
  worker.postMessage({ type: "stop" });
};
function filename() {
  return (
    $("title")
      .value.trim()
      .replace(/[\\/:*?"<>|]/g, "-")
      .slice(0, 160) + ".m4b"
  );
}
$("create").onclick = async () => {
  if (busy || review || !tracks.length) return;
  try {
    let handle;
    if (window.showSaveFilePicker) {
      handle = await window.showSaveFilePicker({ suggestedName: filename() });
      if ((await handle.getFile()).size) {
        message("newName", "", true);
        return;
      }
    } else {
      if (!navigator.storage?.getDirectory) {
        message("unsupported", "", true);
        return;
      }
      const { quota, usage } = await navigator.storage.estimate();
      const stereo = tracks.some((t) => t.channels === 2);
      const need = tracks.reduce(
        (sum, t) =>
          sum +
          (lossless() ? t.file.size : t.seconds * (stereo ? 24000 : 16000)),
        0,
      );
      if (quota && quota - usage < need) {
        message("quota", "", true);
        return;
      }
    }
    start("run", {
      handle,
      tracks,
      info: {
        edits: lookup.edits(),
        title: $("title").value.trim(),
        author: $("author").value.trim(),
        narrator: $("narrator").value.trim(),
        cover,
      },
    });
  } catch (e) {
    error(e);
  }
};
async function collect(entry, arr) {
  if (!entry || entry.name.startsWith(".")) return;
  if (entry.isFile) {
    arr.push(
      await new Promise((resolve, reject) => entry.file(resolve, reject)),
    );
    return;
  }
  const reader = entry.createReader();
  while (true) {
    const batch = await new Promise((resolve, reject) =>
      reader.readEntries(resolve, reject),
    );
    if (!batch.length) break;
    for (const item of batch) await collect(item, arr);
  }
}
window.ondragover = (e) => {
  e.preventDefault();
  if (!busy) document.body.classList.add("drag");
};
window.ondragleave = (e) => {
  if (!e.relatedTarget) document.body.classList.remove("drag");
};
window.ondrop = async (e) => {
  e.preventDefault();
  document.body.classList.remove("drag");
  if (busy) return;
  const entries = [...e.dataTransfer.items]
    .map((x) => x.webkitGetAsEntry?.())
    .filter(Boolean);
  if (!entries.length) return add(e.dataTransfer.files);
  try {
    const arr = [];
    for (const entry of entries) await collect(entry, arr);
    add(arr);
  } catch (e) {
    error(e);
  }
};
window.onbeforeunload = (e) => {
  if (busy) {
    e.preventDefault();
    e.returnValue = "";
  }
};
window.addEventListener("pagehide", (e) => {
  if (!e.persisted) worker?.postMessage({ type: "clean" });
});
language();
updates(
  () =>
    !!(
      busy ||
      coverReads ||
      tracks.length ||
      cover ||
      download ||
      fields.some((id) => $(id).value) ||
      document.querySelector("dialog[open]") ||
      [...document.querySelectorAll("input[type=file]")].some(
        (el) => el.files.length,
      ) ||
      document.body.classList.contains("drag")
    ),
);

// Search only after explicit confirmation. Never fetch URLs supplied by a result.
const coverDialog = $("coverSearch"),
  results = $("coverResults"),
  query = $("coverQuery"),
  statusLine = $("coverStatus");
let coverJob;
function resetCovers() {
  coverJob?.abort();
  coverJob = null;
  for (const img of results.querySelectorAll("img"))
    URL.revokeObjectURL(img.src);
  results.replaceChildren();
  statusLine.textContent = "";
}
$("findCover").onclick = () => {
  resetCovers();
  query.value = [$("title").value, $("author").value]
    .join(" ")
    .trim()
    .slice(0, 250);
  coverDialog.showModal();
  query.focus();
};
$("closeCovers").onclick = () => coverDialog.close();
coverDialog.onclose = resetCovers;
query.oninput = resetCovers;
async function coverData(url, job, max, image = false) {
  const response = await fetch(url, {
    signal: job.signal,
    credentials: "omit",
    referrerPolicy: "no-referrer",
    redirect: image ? "follow" : "error",
  });
  if (!response.ok) throw Error();
  if (image) {
    // Open Library redirects cover IDs through Internet Archive storage hosts.
    const { protocol, hostname, port } = new URL(response.url);
    if (
      protocol !== "https:" ||
      port ||
      !(
        hostname === "covers.openlibrary.org" ||
        hostname === "archive.org" ||
        hostname.endsWith(".archive.org")
      )
    )
      throw Error("Unexpected cover origin");
  }
  const reader = response.body.getReader();
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if ((total += value.length) > max) {
      await reader.cancel();
      throw Error();
    }
    chunks.push(value);
  }
  return new Blob(chunks, { type: "image/jpeg" });
}
$("coverForm").onsubmit = async (event) => {
  event.preventDefault();
  resetCovers();
  if (!query.value.trim()) return;
  const job = (coverJob = new AbortController());
  const timeout = setTimeout(() => job.abort(), 30000);
  statusLine.textContent = tr("searching");
  try {
    const params = new URLSearchParams({
      q: query.value.trim(),
      fields: "title,author_name,cover_i",
      limit: "12",
    });
    const data = await coverData(
      "https://openlibrary.org/search.json?" + params,
      job,
      524288,
    );
    const { docs } = JSON.parse(await data.text());
    const ids = new Set();
    for (const item of docs) {
      if (job !== coverJob || job.signal.aborted || ids.size >= 6) break;
      const id = item.cover_i;
      if (!Number.isSafeInteger(id) || id < 1 || ids.has(id)) continue;
      ids.add(id);
      let src;
      try {
        const blob = await coverData(
          "https://covers.openlibrary.org/b/id/" + id + "-L.jpg?default=false",
          job,
          5242880,
          true,
        );
        const bytes = new Uint8Array(await blob.arrayBuffer());
        if (bytes[0] !== 255 || bytes[1] !== 216 || bytes[2] !== 255) continue;
        const img = new Image();
        src = img.src = URL.createObjectURL(blob);
        img.alt = [item.title, item.author_name?.[0]]
          .filter(Boolean)
          .join(" · ")
          .slice(0, 220);
        await img.decode();
        if (
          job !== coverJob ||
          img.naturalWidth < 32 ||
          img.naturalHeight < 32 ||
          img.naturalWidth * img.naturalHeight > 10000000
        )
          continue;
        const card = document.createElement("article"),
          caption = document.createElement("span"),
          use = document.createElement("button");
        caption.textContent = img.alt;
        use.textContent = tr("applyCover");
        use.onclick = () => {
          if (job !== coverJob || busy || !editable()) return;
          setCover(bytes);
          coverDialog.close();
          message();
          render();
        };
        card.append(img, caption, use);
        results.append(card);
        src = null;
      } catch {
      } finally {
        if (src) URL.revokeObjectURL(src);
      }
    }
    if (job === coverJob)
      statusLine.textContent = results.childElementCount
        ? ""
        : tr(ids.size ? "coverError" : "noCovers");
  } catch {
    if (job === coverJob) statusLine.textContent = tr("coverError");
  } finally {
    clearTimeout(timeout);
  }
};
