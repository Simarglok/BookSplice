// The Ebooks tab: open an EPUB, edit its metadata and cover, save a new
// EPUB. The original file is never changed. Reading and writing happen in
// epub.wasm (src/epub.rs) on this device.
import { load, open, cover as coverBytes, save, FIELDS } from "./epub.js";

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
};
// Several authors are separated by "&", as in Calibre, because names may
// contain commas.
const toForm = {
  authors: (v) => v.join(" & "),
  subjects: (v) => v.join(", "),
};
const fromForm = {
  authors: (s) => s.split(/\s*&\s*/).map((x) => x.trim()).filter(Boolean),
  subjects: (s) => s.split(/\s*[,;]\s*/).map((x) => x.trim()).filter(Boolean),
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const clean = (k, v) =>
  fromForm[k] ? fromForm[k](v) : String(v).replace(/\s+/g, " ").trim();

export function isbnValid(s) {
  const d = String(s).replace(/^urn:isbn:/i, "").replace(/[^0-9Xx]/g, "").toUpperCase();
  if (/^97[89]\d{10}$/.test(d))
    return [...d].reduce((a, c, i) => a + +c * (i % 2 ? 3 : 1), 0) % 10 === 0;
  if (/^\d{9}[\dX]$/.test(d))
    return (
      [...d].reduce((a, c, i) => a + (10 - i) * (c === "X" ? 10 : +c), 0) %
        11 ===
      0
    );
  return false;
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
  (n / 1048576).toLocaleString(document.documentElement.lang, {
    maximumFractionDigits: 1,
  }) + say(" MB", " МБ");

export function ebooks({ gallery }) {
  let book = null, // what the file says
    name = "",
    size = 0,
    current = null, // cover bytes in the book
    replaced = null, // { bytes, media } chosen by the user
    loading = false,
    saving = false,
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
  function changed() {
    if (!book) return [];
    const m = form();
    const list = FIELDS.filter((k) => !same(m[k], clean(k, toForm[k]?.(book[k]) ?? book[k])));
    if (replaced) list.push("cover");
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
  function render() {
    const has = !!book;
    $("ebookDrop").hidden = has || loading;
    $("ebookInfo").hidden = !has;
    $("ebookOpen").hidden = !has;
    $("ebookName").textContent = has ? name : "";
    for (const id of [...Object.values(INPUTS), "ebookFindCover"])
      $(id).disabled = !has || saving;
    $("ebookCover").disabled = !has || saving;
    const list = changed();
    $("ebookSave").disabled = !has || saving || !list.length;
    $("ebookUndo").hidden = !list.length || saving;
    $("ebookState").textContent = !has
      ? say("No book", "Книга не выбрана")
      : saving
        ? say("Saving…", "Сохраняем…")
        : list.length
          ? say("Changed: ", "Изменено: ")
          : say("No changes", "Изменений нет");
    $("ebookChanges").textContent = list
      .map((k) => (k === "cover" ? say("cover", "обложка") : k === "isbn" ? "ISBN" : say(...LABELS[k]).toLowerCase()))
      .join(", ");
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
    toc.querySelector("ol").replaceChildren(
      ...book.toc.map((t) => {
        const li = document.createElement("li");
        li.textContent = t.title;
        li.style.paddingLeft = Math.min(t.depth, 4) * 16 + "px";
        return li;
      }),
    );
  }
  async function take(file) {
    if (saving || loading) return;
    if (changed().length && !confirm(say("Discard the changes to this book?", "Отменить правки этой книги?")))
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
      const b = open(bytes, ru);
      book = b;
      name = file.name;
      size = file.size;
      replaced = null;
      current = b.cover ? coverBytes() : null;
      fill(b);
      $("eMore").open = false;
      preview(current);
      if (!b.title && !b.authors.length)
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
      out = save(meta, replaced?.bytes || null, replaced?.media || "", document.documentElement.lang === "ru");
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
    } finally {
      saving = false;
      render();
    }
  }
  function reset() {
    if (changed().length && !confirm(say("Discard the changes to this book?", "Отменить правки этой книги?")))
      return false;
    book = null;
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
    const f = e.target.files[0];
    e.target.value = "";
    if (f) take(f);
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
    replaced = null;
    preview(current);
    note("");
    render();
  };
  $("ebookSave").onclick = store;
  render();
  return {
    take,
    reset,
    render,
    dirty: () => saving || loading || changed().length > 0,
  };
}
