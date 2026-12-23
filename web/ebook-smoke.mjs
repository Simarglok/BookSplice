// Ebooks tab: open an EPUB, edit fields, replace the cover, save, read back.
// node ebook-smoke.mjs [iphone]
import { chromium, webkit, devices } from "playwright";
import assert from "node:assert/strict";
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { zip } from "./zip.test-helper.mjs";
import { mobi } from "./mobi.test-helper.mjs";
import { kfx } from "./kfx.test-helper.mjs";
import { load, open, cover } from "./epub.js";

const opf = `<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="u"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="u">x</dc:identifier><dc:title>Old title</dc:title><dc:creator>Anna Smith</dc:creator><dc:language>en</dc:language></metadata><manifest><item id="n" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="c" href="c.jpg" media-type="image/jpeg" properties="cover-image"/></manifest><spine><itemref idref="n"/></spine></package>`;
// A real 2×3 JPEG so the browser can show and re-encode it.
const jpeg = Buffer.from(
  "/9j/4AAQSkZJRgABAQEASABIAAD/2wBDAAMCAgICAgMCAgIDAwMDBAYEBAQEBAgGBgUGCQgKCgkICQkKDA8MCgsOCwkJDRENDg8QEBEQCgwSExIQEw8QEBD/yQALCAADAAIBAREA/8wABgAQEAX/2gAIAQEAAD8A0s8g/9k=",
  "base64",
);
const book = zip([
  ["mimetype", "application/epub+zip"],
  ["META-INF/container.xml", `<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>`],
  ["OPS/book.opf", opf],
  ["OPS/nav.xhtml", `<html><body><nav epub:type="toc"><ol><li><a href="#">Chapter One</a></li><li><a href="#">Chapter Two</a></li></ol></nav></body></html>`],
  ["OPS/c.jpg", new Uint8Array(jpeg)],
]);
// Contents of numbers; the first chapter has a heading in its text.
const numbered = zip([
  ["mimetype", "application/epub+zip"],
  ["META-INF/container.xml", `<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>`],
  ["OPS/book.opf", opf],
  ["OPS/nav.xhtml", `<html><body><nav epub:type="toc"><ol><li><a href="t.xhtml">1</a></li><li><a href="t.xhtml#b">2</a></li><li><a href="t.xhtml#c">3</a></li></ol></nav></body></html>`],
  ["OPS/t.xhtml", `<html><body><h1>1</h1><h2>The Storm</h2><p>Text.</p><p id="b">2</p><p>Snow.</p><h2 id="c">3: Wind</h2></body></html>`],
  ["OPS/c.jpg", new Uint8Array(jpeg)],
]);
const s = http
  .createServer((q, r) => {
    const p = q.url === "/" ? "index.html" : path.basename(q.url.split("?")[0]);
    if (!fs.existsSync("../docs/" + p)) return r.writeHead(404).end();
    r.setHeader(
      "content-type",
      { js: "text/javascript", wasm: "application/wasm", html: "text/html", css: "text/css", webmanifest: "application/manifest+json", png: "image/png" }[p.split(".").at(-1)] || "text/plain",
    );
    fs.createReadStream("../docs/" + p).pipe(r);
  })
  .listen(0, "127.0.0.1");
const iphone = process.argv.includes("iphone");
const b = await (iphone ? webkit : chromium).launch(iphone ? {} : { channel: "chrome" });
const shots = process.env.BOOKSPLICE_SHOTS;
try {
  const ctx = await b.newContext({ ...(iphone ? devices["iPhone 13"] : { viewport: { width: 1100, height: 860 } }), acceptDownloads: true, locale: "ru-RU", serviceWorkers: "block" });
  const p = await ctx.newPage();
  p.setDefaultTimeout(15000);
  p.on("pageerror", (e) => console.log("pageerror", e));
  // Force the download path, which every browser has.
  await p.addInitScript(() => {
    delete window.showSaveFilePicker;
    window.showSaveFilePicker = undefined;
  });
  await p.goto("http://127.0.0.1:" + s.address().port + "/");
  await p.selectOption("#language", "ru");
  await p.click("#tabEbook");
  assert.equal(await p.isVisible("#ebookDrop"), true);
  assert.equal(await p.isVisible("#drop"), false);
  if (shots) await p.screenshot({ path: shots + "/ebook-empty" + (iphone ? "-iphone" : "") + ".png", fullPage: true });
  await p.setInputFiles("#ebookFile", { name: "old.epub", mimeType: "application/epub+zip", buffer: Buffer.from(book) });
  await p.waitForFunction(() => document.querySelector("#eTitle").value === "Old title");
  assert.equal(await p.inputValue("#eAuthors"), "Anna Smith");
  assert.match(await p.innerText("#ebookState"), /Изменений нет/);
  assert.ok(await p.isDisabled("#ebookSave"));
  assert.match(await p.innerText("#ebookToc summary"), /Оглавление · 2/);
  await p.fill("#eTitle", "New title");
  await p.fill("#eAuthors", "Anna Smith & Bob Jones");
  await p.fill("#eSeries", "Saga");
  await p.fill("#eSeriesIndex", "3");
  await p.click("#eMore summary");
  await p.fill("#eIsbn", "978-0-7653-2636-3");
  assert.match(await p.innerText("#ebookWarnings"), /ISBN/);
  await p.fill("#eIsbn", "978-0-7653-2636-2");
  assert.doesNotMatch(await p.innerText("#ebookWarnings"), /ISBN/);
  assert.match(await p.innerText("#ebookWarnings"), /маленькая/);
  // A PNG replaces the JPEG cover and is converted to JPEG.
  await p.setInputFiles("#ebookImage", "../icon.png");
  await p.waitForFunction(() => /обложка/.test(document.querySelector("#ebookChanges").textContent));
  assert.match(await p.innerText("#ebookChanges"), /название, авторы, серия, номер в серии, ISBN, обложка/);
  if (shots) await p.screenshot({ path: shots + "/ebook-edit" + (iphone ? "-iphone" : "") + ".png", fullPage: true });
  const [download] = await Promise.all([p.waitForEvent("download"), p.click("#ebookSave")]);
  assert.equal(download.suggestedFilename(), "Anna Smith - New title.epub");
  const saved = fs.readFileSync(await download.path());
  await p.waitForFunction(() => /Сохранено/.test(document.querySelector("#ebookNotice").textContent));
  await load(fs.readFileSync("../docs/epub.wasm"));
  const m = open(new Uint8Array(saved));
  assert.equal(m.title, "New title");
  assert.deepEqual(m.authors, ["Anna Smith", "Bob Jones"]);
  assert.equal(m.series, "Saga");
  assert.equal(m.series_index, "3");
  assert.equal(m.isbn, "9780765326362");
  const c = cover();
  assert.ok(c[0] === 0xff && c[1] === 0xd8, "cover is JPEG");
  assert.ok(c.length > jpeg.length);
  // Undo restores the file's values; a damaged or non-EPUB file is refused.
  await p.click("#ebookUndo");
  assert.equal(await p.inputValue("#eTitle"), "Old title");
  // The contents: headings from the text, own titles, undo, save.
  await p.setInputFiles("#ebookFile", { name: "n.epub", mimeType: "application/epub+zip", buffer: Buffer.from(numbered) });
  await p.waitForFunction(() => /· 3/.test(document.querySelector("#ebookToc summary").textContent));
  const names = () => p.$$eval("#ebookToc input", (l) => l.map((i) => i.value));
  // Improved at once; the file's titles and back.
  const better = ["Chapter 1. The Storm", "Chapter 2", "Chapter 3: Wind"];
  assert.deepEqual(await names(), better);
  assert.match(await p.innerText("#ebookToc p"), /Исправлено автоматически: 3\. Например: 1 → Chapter 1\. The Storm/);
  assert.match(await p.innerText("#ebookChanges"), /^оглавление$/);
  await p.click("#ebookTocFile");
  assert.deepEqual(await names(), ["1", "2", "3"]);
  assert.match(await p.innerText("#ebookToc p"), /взяты из файла/);
  assert.ok(await p.isHidden("#ebookTocFile"));
  await p.click("#ebookTocAuto");
  assert.deepEqual(await names(), better);
  assert.ok(await p.isHidden("#ebookTocAuto"));
  await p.locator("#ebookToc input").nth(1).click();
  await p.keyboard.press("End");
  await p.keyboard.type(". Snow & ice");
  assert.deepEqual(await names(), ["Chapter 1. The Storm", "Chapter 2. Snow & ice", "Chapter 3: Wind"]);
  assert.match(await p.innerText("#ebookChanges"), /^оглавление$/);
  if (shots) await p.screenshot({ path: shots + "/ebook-toc" + (iphone ? "-iphone" : "") + ".png", fullPage: true });
  const [nDownload] = await Promise.all([p.waitForEvent("download"), p.click("#ebookSave")]);
  assert.deepEqual(
    open(new Uint8Array(fs.readFileSync(await nDownload.path()))).toc.map((t) => t.title),
    ["Chapter 1. The Storm", "Chapter 2. Snow & ice", "Chapter 3: Wind"],
  );
  await p.click("#ebookUndo");
  assert.deepEqual(await names(), ["1", "2", "3"]);
  assert.match(await p.innerText("#ebookState"), /Изменений нет/);
  await p.setInputFiles("#ebookFile", { name: "old.epub", mimeType: "application/epub+zip", buffer: Buffer.from(book) });
  await p.waitForFunction(() => /· 2/.test(document.querySelector("#ebookToc summary").textContent));
  // Find details: Open Library answers are stubbed; empty fields are ticked.
  const asked = [];
  await p.route("https://openlibrary.org/**", (r) => {
    const u = r.request().url();
    asked.push(u);
    const ed = (title, isbn, publisher, cover) => ({
      key: "/works/OL1W",
      title,
      author_name: ["Anna Smith"],
      subject: ["Fantasy", "nyt:x"],
      editions: { docs: [{ key: "/books/OL1M", title, language: ["eng"], publisher: [publisher], publish_date: ["March 4, 2014"], isbn: [isbn], cover_i: cover }] },
    });
    const body = u.includes("/works/")
      ? { description: { value: "A long story.\r\n\r\n----------\r\nSee also" } }
      : { docs: [ed("Old Title", "9780765326362", "Tor", 42), ed("Old title, part two", "9781938570308", "Other")] };
    r.fulfill({ contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify(body) });
  });
  // The series comes from Wikidata.
  let wiki = true;
  await p.route("https://www.wikidata.org/**", (r) => {
    const u = new URL(r.request().url()).searchParams;
    const ref = (id, n) => ({ mainsnak: { datavalue: { value: { id } } }, qualifiers: { P1545: [{ datavalue: { value: n } }] } });
    const label = (value) => ({ labels: { en: { value } } });
    const item = { ...label("Old Title"), claims: { P50: [ref("Q2", "1")], P179: [ref("Q3", "2.5")] } };
    const body = u.get("action") === "query"
      ? wiki ? { query: { pages: [{ index: 1, revisions: [{ slots: { main: { content: JSON.stringify(item) } } }] }] } } : {}
      : { entities: { Q2: label("Anna Smith"), Q3: label("Long Saga") } };
    r.fulfill({ contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify(body) });
  });
  // The edition's cover comes from Open Library's cover host.
  const coverAsked = [];
  await p.route("https://covers.openlibrary.org/**", (r) => {
    coverAsked.push(r.request().url());
    r.fulfill({ contentType: "image/png", headers: { "access-control-allow-origin": "*" }, body: fs.readFileSync("../icon.png") });
  });
  await p.click("#ebookFind");
  await p.waitForSelector("#ebookFound button", { timeout: 5000 }).catch(async (e) => {
    console.log("state:", await p.innerText("#ebookFindState"), asked);
    throw e;
  });
  assert.equal(await p.locator("#ebookFound button").count(), 2);
  assert.ok(!(await p.isVisible("#ebookInfo")));
  assert.match(asked[0], /title=Old\+title&author=Anna\+Smith&lang=eng/);
  await p.locator("#ebookFound button").first().click();
  await p.waitForSelector("#ebookTakeList label img");
  assert.deepEqual(coverAsked, ["https://covers.openlibrary.org/b/id/42.jpg?default=false"]);
  assert.match(await p.innerText("#ebookTakeList label:first-child"), /512 × 512/);
  const take = await p.$$eval("#ebookTakeList label", (ls) => ls.map((l) => [l.children[1].textContent, l.children[0].checked]));
  assert.deepEqual(take, [
    ["обложка", true],
    ["серия", true],
    ["номер в серии", true],
    ["издательство", true],
    ["дата издания", true],
    ["ISBN", true],
    ["аннотация", true],
    ["жанры", true],
    ["название", false],
  ]);
  if (shots) await p.screenshot({ path: shots + "/ebook-find" + (iphone ? "-iphone" : "") + ".png", fullPage: true });
  await p.click("#ebookApply");
  await p.waitForFunction(() => /Подставлено/.test(document.querySelector("#ebookNotice").textContent));
  assert.equal(await p.inputValue("#eTitle"), "Old title");
  assert.equal(await p.inputValue("#ePublisher"), "Tor");
  assert.equal(await p.inputValue("#eDate"), "2014-03-04");
  assert.equal(await p.inputValue("#eDescription"), "A long story.");
  assert.match(await p.innerText("#ebookNotice"), /Подставлено из Open Library \+ Wikidata: обложка, серия, номер в серии, издательство, дата издания, ISBN, аннотация, жанры/);
  assert.ok(await p.isVisible("#ebookInfo"));
  assert.match(await p.innerText("#ebookChanges"), /издательство, дата издания, ISBN, аннотация, жанры, обложка/);
  if (shots) await p.screenshot({ path: shots + "/ebook-filled" + (iphone ? "-iphone" : "") + ".png", fullPage: true });
  assert.equal(await p.inputValue("#eSeries"), "Long Saga");
  // Nothing found offers another search.
  wiki = false;
  await p.unroute("https://openlibrary.org/**");
  await p.route("https://openlibrary.org/**", (r) =>
    r.fulfill({ contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: '{"docs":[]}' }),
  );
  await p.click("#ebookFind");
  await p.waitForFunction(() => /Ничего не нашлось/.test(document.querySelector("#ebookFindState").textContent));
  assert.ok(await p.isVisible("#ebookFindAgain"));
  await p.click("#ebookFindClose");
  assert.ok(await p.isVisible("#ebookInfo"));
  await p.click("#ebookUndo");
  // A book chosen in the Audiobooks tab opens in the Ebooks tab.
  await p.click("#tabAudio");
  await p.setInputFiles("#files", { name: "chosen.epub", mimeType: "application/epub+zip", buffer: Buffer.from(book) });
  await p.waitForFunction(() => /chosen/.test(document.querySelector("#ebookName")?.textContent || document.body.innerText));
  assert.ok(await p.isVisible("#eTitle"));
  await p.setInputFiles("#ebookFile", { name: "x.epub", mimeType: "application/epub+zip", buffer: Buffer.from("not a zip") });
  await p.waitForFunction(() => /не является ZIP/.test(document.querySelector("#ebookNotice").textContent));
  // An FB2 is converted and saved as a new EPUB.
  const fb2 = `<?xml version="1.0" encoding="utf-8"?><FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink"><description><title-info><author><first-name>Анна</first-name><last-name>Петрова</last-name></author><book-title>Тёмный лес</book-title><lang>ru</lang><sequence name="Хроники" number="2"/></title-info></description><body><section><title><p>Глава 1</p></title><p>Текст<a l:href="#n1" type="note">1</a>.</p></section></body><body name="notes"><section id="n1"><p>Сноска.</p></section></body></FictionBook>`;
  await p.setInputFiles("#ebookFile", { name: "forest.fb2", mimeType: "application/octet-stream", buffer: Buffer.from(fb2) });
  await p.waitForFunction(() => document.querySelector("#eTitle").value === "Тёмный лес");
  assert.match(await p.innerText("#ebookNotice"), /сконвертирована из FB2/);
  assert.match(await p.innerText("#ebookFacts"), /FB2, сконвертирован в EPUB/);
  assert.match(await p.innerText("#ebookChanges"), /^формат EPUB$/);
  assert.match(await p.innerText("#ebookFacts"), /\d+ КБ/);
  assert.ok(!(await p.isDisabled("#ebookSave")));
  assert.ok(!(await p.isVisible("#ebookUndo")));
  assert.match(await p.innerText("#ebookToc summary"), /Оглавление · 2/);
  const [fbDownload] = await Promise.all([p.waitForEvent("download"), p.click("#ebookSave")]);
  // WebKit reports the name decomposed (ё as е + accent).
  assert.equal(fbDownload.suggestedFilename().normalize("NFC"), "Анна Петрова - Тёмный лес.epub");
  const fbBook = open(new Uint8Array(fs.readFileSync(await fbDownload.path())));
  assert.equal(fbBook.series, "Хроники");
  assert.deepEqual(fbBook.authors, ["Анна Петрова"]);
  if (shots) await p.screenshot({ path: shots + "/ebook-fb2" + (iphone ? "-iphone" : "") + ".png", fullPage: true });
  // A Russian book is looked up on FantLab too.
  const fl = JSON.parse(fs.readFileSync("fantlab.sample.json", "utf8").replaceAll("Слова сияния", "Тёмный лес").replaceAll("Брендон Сандерсон", "Анна Петрова"));
  await p.route("https://api.fantlab.ru/**", (r) => {
    const u = r.request().url();
    const body = u.includes("search-works") ? fl.search : u.includes("224234") ? fl.series : fl.work;
    r.fulfill({ contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify(body) });
  });
  await p.click("#ebookFind");
  await p.waitForSelector("#ebookTakeList label");
  assert.match(await p.innerText("#ebookFound"), /Тёмный лес\s+FantLab · Анна Петрова · 2017 · Азбука/);
  if (shots) await p.screenshot({ path: shots + "/ebook-fantlab" + (iphone ? "-iphone" : "") + ".png", fullPage: true });
  await p.click("#ebookApply");
  await p.waitForFunction(() => /Подставлено из FantLab/.test(document.querySelector("#ebookNotice").textContent));
  assert.equal(await p.inputValue("#ePublisher"), "Азбука");
  p.once("dialog", (d) => d.accept());
  // A Kindle book is converted too; one with DRM is refused.
  const kindle = mobi({ title: "Ночной сад", author: "Ольга Иванова", html: "<html><body><h1>Глава 1</h1><p>Текст.<mbp:pagebreak/><h1>Глава 2</h1><p>Конец.</body></html>" });
  await p.setInputFiles("#ebookFile", { name: "garden.mobi", mimeType: "application/octet-stream", buffer: Buffer.from(kindle) });
  await p.waitForFunction(() => document.querySelector("#eTitle").value === "Ночной сад");
  assert.match(await p.innerText("#ebookNotice"), /сконвертирована из MOBI/);
  assert.match(await p.innerText("#ebookFacts"), /MOBI, сконвертирован в EPUB/);
  assert.match(await p.innerText("#ebookToc summary"), /Оглавление · 2/);
  const [kDownload] = await Promise.all([p.waitForEvent("download"), p.click("#ebookSave")]);
  assert.equal(kDownload.suggestedFilename().normalize("NFC"), "Ольга Иванова - Ночной сад.epub");
  assert.deepEqual(open(new Uint8Array(fs.readFileSync(await kDownload.path()))).authors, ["Ольга Иванова"]);
  // KFX, the newest Kindle format, too.
  const kbook = kfx({ title: "Белый город", author: "Смирнова, Вера", language: "ru", chapters: [{ title: "Начало", text: ["Первый абзац."] }, { title: "Конец", text: ["Последний абзац."] }] });
  await p.setInputFiles("#ebookFile", { name: "city.kfx", mimeType: "application/octet-stream", buffer: Buffer.from(kbook) });
  await p.waitForFunction(() => document.querySelector("#eTitle").value === "Белый город");
  assert.match(await p.innerText("#ebookNotice"), /сконвертирована из KFX/);
  assert.match(await p.innerText("#ebookToc summary"), /Оглавление · 2/);
  const [xDownload] = await Promise.all([p.waitForEvent("download"), p.click("#ebookSave")]);
  assert.equal(xDownload.suggestedFilename().normalize("NFC"), "Вера Смирнова - Белый город.epub");
  // A plain text file is recognised by its name.
  const txt = Buffer.from("Глава 1\n\nНачало истории.\n\nГлава 2\n\nКонец истории.\n");
  await p.setInputFiles("#ebookFile", { name: "Ольга Иванова - Тихий дом.txt", mimeType: "text/plain", buffer: txt });
  await p.waitForFunction(() => document.querySelector("#eTitle").value === "Тихий дом");
  assert.match(await p.innerText("#ebookNotice"), /сконвертирована из TXT/);
  const [tDownload] = await Promise.all([p.waitForEvent("download"), p.click("#ebookSave")]);
  assert.equal(tDownload.suggestedFilename().normalize("NFC"), "Ольга Иванова - Тихий дом.epub");
  const locked = mobi({ title: "x", author: "y", html: "<p>x</p>", encryption: 2 });
  await p.setInputFiles("#ebookFile", { name: "locked.azw", mimeType: "application/octet-stream", buffer: Buffer.from(locked) });
  await p.waitForFunction(() => /DRM/.test(document.querySelector("#ebookNotice").textContent));
  // Several books at once: converted, checked and saved as one ZIP.
  await p.setInputFiles("#ebookFile", [
    { name: "forest.fb2", mimeType: "application/octet-stream", buffer: Buffer.from(fb2) },
    { name: "Ольга Иванова - Тихий дом.txt", mimeType: "text/plain", buffer: txt },
    { name: "locked.azw", mimeType: "application/octet-stream", buffer: Buffer.from(locked) },
  ]);
  await p.waitForFunction(() => /Сконвертировано 2, не удалось 1/.test(document.querySelector("#ebookBatchState").textContent));
  const rows = await p.$$eval("#ebookBatchList li", (ls) => ls.map((l) => l.className + " " + l.textContent));
  assert.match(rows[0], /^fail locked\.azw — .*DRM/);
  assert.ok(rows.some((r) => /forest\.fb2 → forest\.epub \(FB2\)Нет обложки/.test(r)), rows.join("\n"));
  assert.ok(await p.isHidden("#ebookDrop"));
  if (shots) await p.screenshot({ path: shots + "/ebook-batch" + (iphone ? "-iphone" : "") + ".png", fullPage: true });
  const [zDownload] = await Promise.all([p.waitForEvent("download"), p.click("#ebookBatchSave")]);
  assert.equal(zDownload.suggestedFilename(), "BookSplice EPUB.zip");
  const z = fs.readFileSync(await zDownload.path());
  assert.equal(z.readUInt32LE(0), 0x04034b50);
  assert.ok(z.includes(Buffer.from("forest.epub")) && z.includes(Buffer.from("Отчёт BookSplice.txt")));
  await p.click("#ebookBatchClose");
  assert.ok(await p.isVisible("#ebookDrop"));
  // The audiobook tab is untouched.
  await p.click("#tabAudio");
  assert.equal(await p.isVisible("#drop"), true);
  console.log((iphone ? "webkit iphone" : "chrome") + " PASS ebook open, edit, cover, save, read back");
} finally {
  await b.close();
  s.close();
}
