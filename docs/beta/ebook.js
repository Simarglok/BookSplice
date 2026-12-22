// The Ebooks tab: open an EPUB, edit its metadata and cover, save a new
// EPUB. The original file is never changed. Reading and writing happen in
// epub.wasm (src/epub.rs) on this device.
import { load, open, cover as coverBytes, save, FIELDS } from "./epub.js";
import { search, isbnOk } from "./catalog.js";
import { books as bookFiles, convert as convertAll, zip, report } from "./batch.js";

const $ = (id) => document.getElementById(id);
const say = (en, ru) => (document.documentElement.lang === "ru" ? ru : en);

// Form fields and how they map to book metadata.
const INPUTS = {
  title: "eTitle",
  authors: "eAuthors",
  series: "eSeries",
  series_index: "eSeriesIndex",
  language: "eLanguage",
  publisher: "ePublisher",
  date: "eDate",
  isbn: "eIsbn",
  subjects: "eSubjects",
  description: "eDescription",
};
const LABELS = {
  title: ["Title", "Название"],
  authors: ["Authors", "Авторы"],
  series: ["Series", "Серия"],
  series_index: ["Number in series", "Номер в серии"],
  language: ["Language", "Язык"],
  publisher: ["Publisher", "Издательство"],
  date: ["Published", "Дата издания"],
  isbn: ["ISBN", "ISBN"],
  subjects: ["Genres", "Жанры"],
  description: ["Description", "Аннотация"],
  format: ["EPUB format", "Формат EPUB"],
};
// Several authors are separated by "&", as in Calibre, because names may
// contain commas.
const toForm = {
  authors: (v) => v.join(" & "),
  subjects: (v) => v.join(", "),
};
const tidy = (x) => x.replace(/\s+/g, " ").trim();
const fromForm = {
  authors: (s) => s.split("&").map(tidy).filter(Boolean),
  subjects: (s) => s.split(/[,;]/).map(tidy).filter(Boolean),
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const clean = (k, v) =>
  fromForm[k] ? fromForm[k](v) : String(v).replace(/\s+/g, " ").trim();

export const isbnValid = isbnOk;
const digits = (s) => String(s).replace(/[^0-9Xx]/g, "").toUpperCase();
const label = (k) =>
  k === "isbn" ? "ISBN" : k === "format" ? say("EPUB format", "формат EPUB") : say(...LABELS[k]).toLowerCase();
/** What a catalog result would change: the field, its new text, and whether
 * it is ticked at first. Empty fields and a broken ISBN are filled by
 * default; what the user already has is replaced only when they tick it. */
export function offer(form, found) {
  const out = [];
  for (const k of FIELDS) {
    const value = toForm[k] ? toForm[k](found[k] || []) : found[k] || "";
    if (!String(value).trim()) continue;
    const current = String(form[k] ?? "").trim();
    if (same(clean(k, value), clean(k, current))) continue;
    if (k === "isbn" && isbnValid(current) && digits(current) === digits(value)) continue;
    out.push({ k, value, tick: !current || (k === "isbn" && !isbnValid(current)) });
  }
  // What will be filled in comes first, so it is in view.
  return [...out.filter((t) => t.tick), ...out.filter((t) => !t.tick)];
}
const sniff = (b) =>
  b[0] === 0x89 && b[1] === 0x50 ? "image/png" : b[0] === 0xff && b[1] === 0xd8 ? "image/jpeg" : "";
// Re-encode an image so it replaces the book's cover file in its format.
async function convert(bytes, media) {
  const bitmap = await createImageBitmap(new Blob([bytes]));
  const c = document.createElement("canvas");
  c.width = bitmap.width;
  c.height = bitmap.height;
  c.getContext("2d").drawImage(bitmap, 0, 0);
  bitmap.close?.();
  const blob = await new Promise((r) => c.toBlob(r, media, 0.92));
  return new Uint8Array(await blob.arrayBuffer());
}
function fileName(meta, original) {
  const pick = (s) =>
    s.replace(/[\\/:*?"<>|\u0000-\u001f]+/g, " ").replace(/\s+/g, " ").trim().slice(0, 120);
  const title = pick(meta.title),
    author = pick(meta.authors[0] || "");
  if (title)
    return (author ? author + " - " : "") + title + ".epub";
  return original.replace(/\.epub$/i, "") + " (BookSplice).epub";
}
const megabytes = (n) =>
  n < 1048576
    ? Math.max(1, Math.round(n / 1024)) + say(" KB", " КБ")
    : (n / 1048576).toLocaleString(document.documentElement.lang, {
        maximumFractionDigits: 1,
      }) + say(" MB", " МБ");

// A catalog cover, only from Open Library and its Internet Archive storage.
// The "-L" copy ends at 500 pixels, so the original is tried first.
async function catalogCover(url) {
  const full = url.replace("-L.jpg", ".jpg");
  if (full !== url)
    try {
      return await loadCover(full);
    } catch {}
  return loadCover(url);
}
async function loadCover(url) {
  const r = await fetch(url, { credentials: "omit", referrerPolicy: "no-referrer", signal: AbortSignal.timeout(20000) });
  if (!r.ok) throw Error("HTTP " + r.status);
  const { protocol, hostname, port } = new URL(r.url);
  if (
    protocol !== "https:" ||
    port ||
    !(hostname === "covers.openlibrary.org" || hostname === "archive.org" || hostname.endsWith(".archive.org"))
  )
    throw Error("Unexpected cover origin");
  const bytes = new Uint8Array(await r.arrayBuffer());
  if (!sniff(bytes) || bytes.length > 12 * 1048576) throw Error("Not a picture");
  const bitmap = await createImageBitmap(new Blob([bytes]));
  const size = [bitmap.width, bitmap.height];
  bitmap.close?.();
  if (size[0] * size[1] > 10000000) throw Error("Too large");
  return { bytes, size };
}
// Whether a catalog cover replaces the book's one by default: the book has
// none, or a small one and the catalog's is larger.
export function betterCover(now, size) {
  const side = (s) => Math.max(s[0], s[1]);
  if (!now) return true;
  return side(now) < 600 && side(size) > side(now);
}

export function ebooks({ gallery }) {
  let book = null, // what the file says
    name = "",
    size = 0,
    current = null, // cover bytes in the book
    replaced = null, // { bytes, media } chosen by the user
    titles = [], // contents titles as edited
    loading = false,
    saving = false,
    find = null, // { busy, failed, results, pick, take }
    ready = load().catch(() => null);
  const note = (text, state = "") => {
    const n = $("ebookNotice");
    n.hidden = !text;
    n.textContent = text;
    n.classList.toggle("warn", state === "warn");
    n.classList.toggle("ok", state === "ok");
  };
  function form() {
    const m = {};
    for (const [k, id] of Object.entries(INPUTS)) m[k] = clean(k, $(id).value);
    return m;
  }
  // The details and cover of the last saved file.
  let saved = null;
  const snapshot = () => JSON.stringify([form(), titles]);
  const oneLine = (s) => s.split(/\s+/).filter(Boolean).join(" ");
  // An emptied title keeps the old one.
  const retitled = () =>
    book.toc.some((t, i) => oneLine(titles[i]) && oneLine(titles[i]) !== t.title);
  // The contents as BookSplice improves them, and whether they are used.
  const better = () => book.toc.map((t) => t.heading || t.title);
  const improvable = () => book.toc.some((t) => t.heading);
  const automatic = () => improvable() && better().every((t, i) => t === titles[i]);
  // The fields for the contents. They stay in place while the user types, so
  // only a new book, undo or the buttons above them draw them again.
  function drawToc() {
    titles = book.toc.map((t, i) => titles[i] ?? t.title);
    $("ebookToc").querySelector("ol").replaceChildren(
      ...book.toc.map((t, i) => {
        const li = document.createElement("li"),
          input = document.createElement("input");
        input.value = titles[i];
        input.setAttribute("aria-label", t.title);
        input.oninput = () => {
          titles[i] = input.value;
          render();
        };
        input.onchange = () => {
          if (!oneLine(input.value)) input.value = titles[i] = t.title;
          render();
        };
        li.append(input);
        li.style.paddingLeft = 3 + Math.min(t.depth, 4) * 16 + "px";
        return li;
      }),
    );
  }
  // Changes that are not in a saved file yet.
  function unsaved() {
    // Automatic contents titles alone are not the user's work.
    const own = changed().filter((k) => k !== "toc" || !automatic());
    return own.length > 0 && !(saved && saved.form === snapshot() && saved.cover === replaced);
  }
  function changed() {
    if (!book) return [];
    const m = form();
    const list = FIELDS.filter((k) => !same(m[k], clean(k, toForm[k]?.(book[k]) ?? book[k])));
    if (retitled()) list.push("toc");
    if (replaced) list.push("cover");
    // A converted book is not saved yet.
    if (book.from) list.unshift("format");
    return list;
  }
  function fill(meta) {
    for (const [k, id] of Object.entries(INPUTS))
      $(id).value = toForm[k] ? toForm[k](meta[k] || []) : meta[k] || "";
  }
  function preview(bytes) {
    const img = $("ebookPreview"),
      box = $("ebookCover");
    if (img.src) URL.revokeObjectURL(img.src);
    box.style.removeProperty("--cover-ratio");
    $("ebookCoverText").hidden = !!bytes?.length;
    img.hidden = !bytes?.length;
    if (!bytes?.length) return img.removeAttribute("src");
    img.onload = () => {
      const { naturalWidth: w, naturalHeight: h } = img;
      if (w && h)
        box.style.setProperty("--cover-ratio", Math.min(2, Math.max(0.5, w / h)));
      render();
    };
    img.onerror = () => {
      img.hidden = true;
      $("ebookCoverText").hidden = false;
    };
    img.src = URL.createObjectURL(new Blob([bytes], { type: sniff(bytes) || "image/jpeg" }));
  }
  // The raw text of each field, as offer() compares it.
  const raw = () => Object.fromEntries(Object.entries(INPUTS).map(([k, id]) => [k, $(id).value]));
  function renderFind() {
    const on = !!book && !!find;
    $("ebookCatalog").hidden = !on;
    $("ebookInfo").hidden = !book || on;
    $("ebookFind").hidden = !book || on;
    if (!on) return;
    const { busy, failed, results, pick } = find;
    $("ebookFindState").textContent = busy
      ? say("Searching Open Library…", "Ищем в Open Library…")
      : failed
        ? say("Open Library did not answer. Check the internet connection and try again.", "Open Library не ответил. Проверьте интернет и попробуйте ещё раз.")
        : results.length
          ? ""
          : say("Nothing found. Correct the title and author or enter the ISBN, then try again.", "Ничего не нашлось. Уточните название и автора или впишите ISBN и попробуйте снова.");
    $("ebookFindAgain").hidden = busy || (!failed && results.length > 0);
    $("ebookFound").replaceChildren(
      ...results.map((r, i) => {
        const m = r.meta;
        const b = document.createElement("button");
        b.type = "button";
        b.setAttribute("aria-pressed", pick === i);
        const t = document.createElement("b"),
          d = document.createElement("span");
        t.textContent = m.title;
        d.textContent = [r.source, m.authors.join(", "), m.date.slice(0, 4), m.publisher, m.isbn]
          .filter(Boolean)
          .join(" · ");
        b.append(t, d);
        b.onclick = () => choose(i);
        return b;
      }),
    );
    $("ebookTake").hidden = pick == null;
    if (pick == null) return;
    $("ebookLink").href = results[pick].link;
    const form = raw();
    const list = $("ebookTakeList");
    const pic = find.covers[pick];
    const coverRow = () => {
      const l = document.createElement("label"),
        c = document.createElement("input"),
        n = document.createElement("span"),
        v = document.createElement("span");
      l.className = "cover";
      n.textContent = say("cover", "обложка");
      if (pic.busy) {
        c.type = "checkbox";
        c.disabled = true;
        v.textContent = say("Loading the cover…", "Загружаем обложку…");
      } else {
        c.type = "checkbox";
        c.checked = pic.tick;
        c.onchange = () => {
          pic.tick = c.checked;
          $("ebookApply").disabled = !canApply();
        };
        const img = document.createElement("img");
        img.src = pic.url;
        img.alt = "";
        const now = coverSize();
        v.append(
          img,
          `${pic.size[0]} × ${pic.size[1]} · ` +
            (now ? say(`now ${now[0]} × ${now[1]}`, `сейчас ${now[0]} × ${now[1]}`) : say("the book has none", "в книге нет обложки")),
        );
      }
      l.append(c, n, v);
      return l;
    };
    const showCover = pic && (pic.busy || pic.bytes);
    if (!find.take.length && !showCover) {
      const p = document.createElement("p");
      p.textContent = say("Everything here already matches the book.", "Здесь всё уже совпадает с книгой.");
      list.replaceChildren(p);
    } else
      list.replaceChildren(
        ...(showCover ? [coverRow()] : []),
        ...find.take.map((t) => {
          const l = document.createElement("label"),
            c = document.createElement("input"),
            n = document.createElement("span"),
            v = document.createElement("span");
          c.type = "checkbox";
          c.checked = t.tick;
          c.onchange = () => {
            t.tick = c.checked;
            $("ebookApply").disabled = !canApply();
          };
          n.textContent = label(t.k);
          v.textContent = t.value.replace(/\n+/g, " ");
          const now = String(form[t.k] ?? "").trim();
          l.title = now ? t.value + "\n\n" + say("Now", "Сейчас") + ": " + now : t.value;
          l.append(c, n, v);
          return l;
        }),
      );
    $("ebookApply").disabled = !canApply();
  }
  const canApply = () =>
    find.take.some((x) => x.tick) || !!(find.covers[find.pick]?.tick && find.covers[find.pick]?.bytes);
  // The size of the cover the book shows now, or null.
  function coverSize() {
    const img = $("ebookPreview");
    return (replaced || current?.length) && img.naturalWidth && !img.hidden
      ? [img.naturalWidth, img.naturalHeight]
      : null;
  }
  function choose(i) {
    find.pick = i;
    find.take = offer(raw(), find.results[i].meta);
    const url = find.results[i].cover;
    if (url && !find.covers[i]) {
      const mine = find;
      const pic = (find.covers[i] = { busy: true });
      catalogCover(url)
        .then(({ bytes, size }) => {
          const now = coverSize();
          // A tiny picture or the same one as the book's is not offered.
          if (Math.max(...size) < 300 || (now && now[0] === size[0] && now[1] === size[1])) return;
          Object.assign(pic, { bytes, size, url: URL.createObjectURL(new Blob([bytes])), tick: betterCover(now, size) });
        })
        .catch(() => {})
        .finally(() => {
          pic.busy = false;
          if (find === mine) renderFind();
        });
    }
    renderFind();
  }
  async function lookup() {
    if (!book) return;
    const m = form();
    const mine = (find = { busy: true, failed: false, results: [], pick: null, take: [], covers: {} });
    renderFind();
    try {
      mine.results = await search({ title: m.title, author: m.authors[0] || "", isbn: m.isbn, language: m.language });
    } catch {
      mine.failed = true;
    }
    mine.busy = false;
    if (find !== mine) return;
    if (mine.results.length === 1) return choose(0);
    renderFind();
  }
  async function apply() {
    const f = find;
    if (!f || f.pick == null) return;
    const names = [];
    for (const t of f.take)
      if (t.tick) {
        $(INPUTS[t.k]).value = t.value;
        names.push(label(t.k));
        if (!["title", "authors", "series", "series_index"].includes(t.k)) $("eMore").open = true;
      }
    find = null;
    render();
    // The cover last: it may need converting to the book's format.
    const pic = f.covers[f.pick];
    if (pic?.tick && pic.bytes) {
      if (!(await setCover(pic.bytes))) return;
      names.unshift(say("cover", "обложка"));
    }
    note(
      say("Filled in from Open Library: ", "Подставлено из Open Library: ") +
        names.join(", ") +
        say(". Check them and save a new EPUB.", ". Проверьте и сохраните новый EPUB."),
      "ok",
    );
    render();
  }
  // Many books to EPUB: { busy, done, total, items, stop }.
  let batch = null;
  async function runBatch(files) {
    if (saving || loading || batch?.busy) return;
    const list = bookFiles(files);
    if (!list.length) {
      note(
        say(
          "There are no books to convert here: FB2, Kindle, DOCX, RTF, TXT and others. EPUB needs no converting.",
          "Здесь нет книг для конвертации: FB2, Kindle, DOCX, RTF, TXT и других. EPUB конвертировать не нужно.",
        ),
        "warn",
      );
      return;
    }
    // epub.wasm holds one book, so the open one is closed first.
    if (book && !reset()) return;
    const ru = document.documentElement.lang === "ru";
    const mine = (batch = { busy: true, done: 0, total: list.length, items: [], stop: false, ru });
    renderBatch();
    try {
      await ready;
      mine.items = await convertAll(list, {
        open,
        save,
        ru,
        stopped: () => mine.stop,
        progress: async (done) => {
          mine.done = done;
          renderBatch();
          await new Promise((r) => setTimeout(r, 0));
        },
      });
    } catch (e) {
      note(say("Could not convert: ", "Не удалось сконвертировать: ") + (e.message || e), "warn");
    }
    mine.busy = false;
    renderBatch();
  }
  function renderBatch() {
    const b = batch;
    $("ebookBatch").hidden = !b;
    if (!b) return;
    $("ebookDrop").hidden = true;
    $("ebookInfo").hidden = true;
    $("ebookCatalog").hidden = true;
    $("ebookFind").hidden = true;
    const done = b.items.filter((x) => x.bytes).length,
      failed = b.items.length - done;
    $("ebookBatchState").textContent = b.busy
      ? say(`Converting… ${b.done} of ${b.total}`, `Конвертируем… ${b.done} из ${b.total}`)
      : (b.items.length < b.total
          ? say(`Stopped: ${b.items.length} of ${b.total} done. `, `Остановлено: обработано ${b.items.length} из ${b.total}. `)
          : "") + say(`Converted ${done}, failed ${failed}`, `Сконвертировано ${done}, не удалось ${failed}`);
    $("ebookBatchBar").hidden = !b.busy;
    $("ebookBatchBar").value = b.total ? b.done / b.total : 0;
    // Failures first, then books with notes, then the rest.
    const order = [...b.items].sort(
      (x, y) => (x.bytes ? (x.issues.length ? 1 : 2) : 0) - (y.bytes ? (y.issues.length ? 1 : 2) : 0),
    );
    $("ebookBatchList").replaceChildren(
      ...order.map((x) => {
        const li = document.createElement("li");
        const name = x.source.split("/").pop();
        if (!x.bytes) {
          li.className = "fail";
          li.textContent = `${name} — ${x.error}`;
        } else {
          li.textContent = `${name} → ${x.out.split("/").pop()} (${x.from})`;
          for (const i of x.issues) {
            const s = document.createElement("small");
            s.textContent = say(i.en, i.ru);
            li.append(s);
          }
        }
        return li;
      }),
    );
    $("ebookBatchSave").hidden = b.busy || !done;
    $("ebookBatchStop").hidden = !b.busy;
    $("ebookBatchClose").hidden = b.busy;
  }
  async function saveBatch() {
    const b = batch;
    if (!b || b.busy) return;
    const files = b.items.filter((x) => x.bytes).map((x) => [x.out, x.bytes]);
    files.push([say("BookSplice report.txt", "Отчёт BookSplice.txt"), new TextEncoder().encode(report(b.items, b.ru))]);
    const blob = new Blob([zip(files)], { type: "application/zip" });
    const suggested = "BookSplice EPUB.zip";
    try {
      if (window.showSaveFilePicker) {
        const handle = await showSaveFilePicker({
          suggestedName: suggested,
          types: [{ description: "ZIP", accept: { "application/zip": [".zip"] } }],
        });
        const w = await handle.createWritable();
        await w.write(blob);
        await w.close();
        note(say("Saved: ", "Сохранено: ") + handle.name, "ok");
      } else {
        const a = document.createElement("a");
        a.href = URL.createObjectURL(blob);
        a.download = suggested;
        document.body.append(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(a.href), 60000);
        note(say("Saved to Downloads: ", "Сохранено в Загрузки: ") + suggested, "ok");
      }
    } catch (e) {
      if (e?.name !== "AbortError") note(say("Could not save: ", "Не удалось сохранить: ") + (e.message || e), "warn");
    }
  }
  function render() {
    if (batch) return renderBatch();
    const has = !!book;
    $("ebookDrop").hidden = has || loading;
    $("ebookInfo").hidden = !has;
    $("ebookOpen").hidden = !has;
    $("ebookName").textContent = has ? name : "";
    for (const id of [...Object.values(INPUTS), "ebookFindCover", "ebookFind"])
      $(id).disabled = !has || saving;
    $("ebookCover").disabled = !has || saving;
    const list = changed();
    $("ebookSave").disabled = !has || saving || !list.length;
    $("ebookUndo").hidden = !list.some((k) => k !== "format") || saving;
    $("ebookState").textContent = !has
      ? say("No book", "Книга не выбрана")
      : saving
        ? say("Saving…", "Сохраняем…")
        : list.length
          ? say("Changed: ", "Изменено: ")
          : say("No changes", "Изменений нет");
    $("ebookChanges").textContent = list
      .map((k) => (k === "cover" ? say("cover", "обложка") : k === "toc" ? say("contents", "оглавление") : label(k)))
      .join(", ");
    renderFind();
    if (!has) return;
    // Facts about the file.
    const facts = [
      [say("Size", "Размер"), megabytes(size)],
      ["EPUB", book.version],
      [say("Files in reading order", "Файлов в порядке чтения"), String(book.chapters)],
      [
        say("Cover", "Обложка"),
        replaced
          ? say("new, not saved yet", "новая, ещё не сохранена")
          : current?.length
            ? say("yes", "есть")
            : say("none", "нет"),
      ],
    ];
    const img = $("ebookPreview");
    if (img.naturalWidth && !img.hidden)
      facts[3][1] += " · " + img.naturalWidth + " × " + img.naturalHeight;
    if (book.from)
      facts.unshift([
        say("Source file", "Исходный файл"),
        book.from + say(", converted to EPUB, not saved yet", ", сконвертирован в EPUB, ещё не сохранён"),
      ]);
    $("ebookFacts").replaceChildren(
      ...facts.flatMap(([k, v]) => {
        const dt = document.createElement("dt"),
          dd = document.createElement("dd");
        dt.textContent = k;
        dd.textContent = v;
        return [dt, dd];
      }),
    );
    const warnings = [];
    if (book.damaged.length)
      warnings.push(
        say(
          "Already damaged in this file and copied as is: ",
          "Уже повреждено в этом файле и будет скопировано как есть: ",
        ) + book.damaged.join(", "),
      );
    const isbn = $("eIsbn").value.trim();
    if (isbn && !isbnValid(isbn))
      warnings.push(say("The ISBN checksum does not match. Check the number.", "Контрольная цифра ISBN не сходится. Проверьте номер."));
    if (img.naturalWidth && !img.hidden && Math.max(img.naturalWidth, img.naturalHeight) < 600)
      warnings.push(say("The cover is small; readers may show it blurred.", "Обложка маленькая, в читалках она может выглядеть размытой."));
    // The quick check of the EPUB: XML, missing files, links, contents, cover.
    for (const i of book.issues || [])
      if (i.kind !== "cover" || !replaced) warnings.push(say(i.en, i.ru));
    $("ebookWarnings").replaceChildren(
      ...warnings.map((w) => {
        const p = document.createElement("p");
        p.className = "warn";
        p.textContent = w;
        return p;
      }),
    );
    const toc = $("ebookToc");
    toc.querySelector("summary").textContent =
      say("Table of contents", "Оглавление") +
      " · " +
      (book.toc.length || say("none", "нет"));
    toc.hidden = !book.toc.length;
    for (const i of toc.querySelectorAll("input")) i.disabled = saving;
    const auto = automatic(),
      first = book.toc.find((t) => t.heading);
    toc.querySelector("p").textContent = auto
      ? say(
          `Improved automatically: ${book.toc.filter((t) => t.heading).length}. For example: ${first.title} → ${first.heading}. Check before saving.`,
          `Исправлено автоматически: ${book.toc.filter((t) => t.heading).length}. Например: ${first.title} → ${first.heading}. Проверьте перед сохранением.`,
        )
      : retitled()
        ? say("The titles are changed. They go into the new EPUB when you save.", "Названия изменены. Они попадут в новый EPUB при сохранении.")
        : say("The titles come from the book file. You can edit them.", "Названия взяты из файла книги. Их можно исправить.");
    $("ebookTocFile").hidden = !retitled() || saving;
    $("ebookTocAuto").hidden = !improvable() || auto || saving;
  }
  async function take(file) {
    if (saving || loading || batch?.busy) return;
    if (batch) {
      batch = null;
      $("ebookBatch").hidden = true;
    }
    if (unsaved() && !confirm(say("Discard the changes to this book?", "Отменить правки этой книги?")))
      return;
    loading = true;
    note("");
    render();
    try {
      await ready;
      ready = load();
      await ready;
      const bytes = new Uint8Array(await file.arrayBuffer());
      const ru = document.documentElement.lang === "ru";
      const b = open(bytes, ru, file.name);
      book = b;
      saved = null;
      name = file.name;
      size = b.size || file.size;
      replaced = null;
      find = null;
      current = b.cover ? coverBytes() : null;
      fill(b);
      titles = better();
      drawToc();
      // Changed titles are worth seeing at once.
      $("ebookToc").open = automatic();
      $("eMore").open = false;
      preview(current);
      if (b.from)
        note(say(`The book was converted from ${b.from}. Check the details and save the EPUB.`, `Книга сконвертирована из ${b.from}. Проверьте данные и сохраните EPUB.`), "ok");
      else if (!b.title && !b.authors.length)
        note(say("The book has no title or author yet. Fill them in before saving.", "У книги нет названия и автора. Заполните их перед сохранением."), "warn");
    } catch (e) {
      note(e.code ? e.message : say("Could not open this file: ", "Не удалось открыть файл: ") + (e.message || e), "warn");
    } finally {
      loading = false;
      render();
    }
  }
  async function setCover(bytes) {
    const type = sniff(bytes);
    if (!type || bytes.length > 12 * 1048576) {
      note(say("Choose a JPEG or PNG under 12 MB.", "Выберите JPEG или PNG до 12 МБ."), "warn");
      return false;
    }
    // A book with a cover keeps its cover file and format.
    const media = book.cover || type;
    try {
      replaced = { bytes: type === media ? bytes : await convert(bytes, media), media };
    } catch {
      note(say("Could not read this image.", "Не удалось прочитать изображение."), "warn");
      return false;
    }
    note("");
    preview(replaced.bytes);
    render();
    return true;
  }
  async function store() {
    const meta = form();
    if (!meta.title) {
      note(say("Enter a title before saving.", "Введите название перед сохранением."), "warn");
      $("eTitle").focus();
      return;
    }
    saving = true;
    note("");
    render();
    // Let the state paint before the synchronous save.
    await new Promise((r) => setTimeout(r, 30));
    let out;
    try {
      out = save(meta, replaced?.bytes || null, replaced?.media || "", document.documentElement.lang === "ru", retitled() ? titles : null);
    } catch (e) {
      saving = false;
      render();
      return note(e.message, "warn");
    }
    const suggested = fileName(meta, name);
    const blob = new Blob([out], { type: "application/epub+zip" });
    try {
      if (window.showSaveFilePicker) {
        const handle = await showSaveFilePicker({
          suggestedName: suggested,
          types: [{ description: "EPUB", accept: { "application/epub+zip": [".epub"] } }],
        });
        const w = await handle.createWritable();
        await w.write(blob);
        await w.close();
        note(say("Saved: ", "Сохранено: ") + handle.name, "ok");
        saved = { form: snapshot(), cover: replaced };
      } else {
        const a = document.createElement("a");
        a.href = URL.createObjectURL(blob);
        a.download = suggested;
        document.body.append(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(a.href), 60000);
        note(say("Saved to Downloads: ", "Сохранено в Загрузки: ") + suggested, "ok");
        saved = { form: snapshot(), cover: replaced };
      }
    } catch (e) {
      if (e?.name !== "AbortError") note(say("Could not save: ", "Не удалось сохранить: ") + (e.message || e), "warn");
    } finally {
      saving = false;
      render();
    }
  }
  function reset() {
    if (unsaved() && !confirm(say("Discard the changes to this book?", "Отменить правки этой книги?")))
      return false;
    book = saved = null;
    find = null;
    current = replaced = null;
    name = "";
    fill({});
    preview(null);
    note("");
    render();
    return true;
  }
  for (const id of Object.values(INPUTS)) $(id).addEventListener("input", render);
  $("ebookChoose").onclick = $("ebookOpen").onclick = () => $("ebookFile").click();
  $("ebookFile").onchange = (e) => {
    const all = [...e.target.files];
    e.target.value = "";
    if (all.length > 1) runBatch(all);
    else if (all[0]) take(all[0]);
  };
  // Choosing a folder needs a desktop browser.
  $("ebookFolder").hidden = !("webkitdirectory" in document.createElement("input")) || matchMedia("(pointer: coarse)").matches;
  $("ebookFolder").onclick = () => $("ebookFolderFiles").click();
  $("ebookFolderFiles").onchange = (e) => {
    const all = [...e.target.files];
    e.target.value = "";
    if (all.length) runBatch(all);
  };
  $("ebookBatchSave").onclick = saveBatch;
  $("ebookBatchStop").onclick = () => batch && (batch.stop = true);
  $("ebookBatchClose").onclick = () => {
    batch = null;
    $("ebookBatch").hidden = true;
    note("");
    render();
  };
  $("ebookCover").onclick = () => book && $("ebookImage").click();
  $("ebookImage").onchange = async (e) => {
    const f = e.target.files[0];
    e.target.value = "";
    if (f) setCover(new Uint8Array(await f.arrayBuffer()));
  };
  $("ebookFindCover").onclick = () =>
    gallery.open([$("eTitle").value, fromForm.authors($("eAuthors").value)[0] || ""].join(" "), {
      language: () => $("eLanguage").value.trim().slice(0, 2).toLowerCase(),
      apply: (bytes) => {
        setCover(bytes);
        return true;
      },
    });
  $("ebookUndo").onclick = () => {
    if (!book) return;
    fill(book);
    titles = [];
    drawToc();
    replaced = null;
    preview(current);
    note("");
    render();
  };
  const useTitles = (list) => {
    titles = list;
    drawToc();
    render();
  };
  $("ebookTocFile").onclick = () => useTitles([]);
  $("ebookTocAuto").onclick = () => useTitles(better());
  $("ebookSave").onclick = store;
  $("ebookFind").onclick = $("ebookFindAgain").onclick = lookup;
  $("ebookFindClose").onclick = () => {
    find = null;
    render();
  };
  $("ebookApply").onclick = apply;
  render();
  return {
    take,
    batch: runBatch,
    reset,
    render,
    dirty: () => saving || loading || !!batch?.busy || (!!book && changed().some((k) => k !== "toc" || !automatic())),
  };
}
