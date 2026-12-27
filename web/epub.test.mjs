import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { load, open, save, cover } from "./epub.js";

import { zip } from "./zip.test-helper.mjs";
import { mobi } from "./mobi.test-helper.mjs";
import { kfx } from "./kfx.test-helper.mjs";
const opf = `<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="u"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="u">x</dc:identifier><dc:title>Old</dc:title><dc:creator>Анна Петрова</dc:creator><dc:language>ru</dc:language></metadata><manifest><item id="n" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="c" href="c.jpg" media-type="image/jpeg" properties="cover-image"/></manifest><spine><itemref idref="n"/></spine></package>`;
const numbered = zip([
  ["mimetype", "application/epub+zip"],
  ["META-INF/container.xml", `<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>`],
  ["OPS/book.opf", opf],
  ["OPS/nav.xhtml", `<html><body><nav epub:type="toc"><ol><li><a href="t.xhtml">1</a></li><li><a href="t.xhtml#b">2</a></li></ol></nav></body></html>`],
  ["OPS/t.xhtml", `<html><body><h1>1</h1><h2>Гроза</h2><p>Он шёл.</p><p id="b">2</p><p>Снег.</p></body></html>`],
]);
const book = zip([
  ["mimetype", "application/epub+zip"],
  ["META-INF/container.xml", `<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>`],
  ["OPS/book.opf", opf],
  ["OPS/nav.xhtml", `<html><body><nav epub:type="toc"><ol><li><a href="#">Глава 1</a></li></ol></nav></body></html>`],
  ["OPS/c.jpg", new Uint8Array([255, 216, 255, 1])],
]);

test("edits the contents and offers headings from the text", async () => {
  await load(readFileSync(new URL("../docs/epub.wasm", import.meta.url)));
  const b = open(numbered, true);
  assert.deepEqual(b.toc, [
    { depth: 0, title: "1", heading: "1. Гроза" },
    { depth: 0, title: "2" },
  ]);
  const out = save(b, null, "", true, ["1. Гроза & ветер", " "]);
  assert.deepEqual(open(out, true).toc.map((t) => t.title), ["1. Гроза & ветер", "2"]);
  open(numbered, true);
  assert.throws(() => save(b, null, "", true, ["1"]), /повреждён/);
});

test("numbers become chapters", async () => {
  const nav = `<html><body><nav epub:type="toc"><ol>${[1, 2, 3].map((n) => `<li><a href="t.xhtml#a${n}">${n}</a></li>`).join("")}</ol></nav></body></html>`;
  const b = open(
    zip([
      ["mimetype", "application/epub+zip"],
      ["META-INF/container.xml", `<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>`],
      ["OPS/book.opf", opf],
      ["OPS/nav.xhtml", nav],
    ]),
  );
  assert.deepEqual(b.toc.map((t) => t.heading), ["Глава 1", "Глава 2", "Глава 3"]);
});

test("opens, edits and saves an EPUB through WebAssembly", async () => {
  await load(readFileSync(new URL("../docs/epub.wasm", import.meta.url)));
  const b = open(book, true);
  assert.equal(b.title, "Old");
  assert.deepEqual(b.authors, ["Анна Петрова"]);
  assert.equal(b.cover, "image/jpeg");
  assert.deepEqual(b.toc, [{ depth: 0, title: "Глава 1" }]);
  assert.deepEqual([...cover()], [255, 216, 255, 1]);
  const m = { ...b, title: "Новое & название", series: "Цикл", series_index: "2", subjects: ["Фэнтези"] };
  const out = save(m, new Uint8Array([255, 216, 255, 2]), "image/jpeg", true);
  const again = open(out, true);
  assert.equal(again.title, "Новое & название");
  assert.equal(again.series, "Цикл");
  assert.equal(again.series_index, "2");
  assert.deepEqual(again.subjects, ["Фэнтези"]);
  assert.deepEqual([...cover()], [255, 216, 255, 2]);
  assert.throws(() => open(new TextEncoder().encode("plain text file"), true), /не является ZIP/);
});

test("converts an FB2 to an EPUB through WebAssembly", async () => {
  await load(readFileSync(new URL("../docs/epub.wasm", import.meta.url)));
  const fb2 = new TextEncoder().encode(`<?xml version="1.0" encoding="utf-8"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">
<description><title-info><genre>sf_fantasy</genre><author><first-name>Анна</first-name><last-name>Петрова</last-name></author>
<book-title>Тёмный лес</book-title><lang>ru</lang><sequence name="Хроники" number="2"/></title-info></description>
<body><section><title><p>Глава 1</p></title><p>Текст.</p></section></body></FictionBook>`);
  const b = open(fb2, true);
  assert.equal(b.from, "FB2");
  assert.equal(b.title, "Тёмный лес");
  assert.deepEqual(b.authors, ["Анна Петрова"]);
  assert.deepEqual(b.subjects, ["Фэнтези"]);
  assert.equal(b.series_index, "2");
  assert.deepEqual(b.toc, [{ depth: 0, title: "Глава 1" }]);
  assert.ok(b.size > 1000);
  // The quick check finds only the missing cover, in both languages.
  assert.deepEqual(b.issues.map((i) => i.kind), ["cover"]);
  assert.match(b.issues[0].ru, /Нет обложки/);
  assert.match(b.issues[0].en, /No cover/);
  const out = save({ ...b, title: "Новое" });
  const again = open(out);
  assert.equal(again.title, "Новое");
  assert.equal(again.from, "");
  assert.throws(() => open(new TextEncoder().encode("<FictionBook></FictionBook>"), true), /сконвертировать FB2/);
});

test("converts a Kindle book to an EPUB through WebAssembly", async () => {
  await load(readFileSync(new URL("../docs/epub.wasm", import.meta.url)));
  const html = `<html><head><guide></guide></head><body><h1>Глава 1</h1><p>Текст&nbsp;книги.<mbp:pagebreak/><h1>Глава 2</h1><p>Конец.</body></html>`;
  const b = open(mobi({ title: "Тёмный лес", author: "Анна Петрова", html }), true);
  assert.equal(b.from, "MOBI");
  assert.equal(b.title, "Тёмный лес");
  assert.deepEqual(b.authors, ["Анна Петрова"]);
  assert.equal(b.language, "ru");
  assert.deepEqual(b.toc, [{ depth: 0, title: "Глава 1" }, { depth: 0, title: "Глава 2" }]);
  const again = open(save({ ...b, title: "Новое" }));
  assert.equal(again.title, "Новое");
  assert.throws(() => open(mobi({ title: "x", author: "y", html, encryption: 2 }), true), /DRM/);
  assert.throws(() => open(new TextEncoder().encode("CONT\x02\x00 kfx"), true), /KFX/);
});

test("converts text documents and comics to EPUB through WebAssembly", async () => {
  await load(readFileSync(new URL("../docs/epub.wasm", import.meta.url)));
  // A Windows-1251 text file: the name tells it is text.
  const cp1251 = (s) => new Uint8Array([...s].map((c) => (c >= "А" && c <= "я" ? c.charCodeAt(0) - 0x410 + 0xc0 : c.charCodeAt(0))));
  const txt = cp1251("Глава 1\n\nПервый абзац книги.\n\nГлава 2\n\nВторой абзац книги.\n");
  const t = open(txt, true, "Анна Петрова - Тёмный лес.txt");
  assert.equal(t.from, "TXT");
  assert.equal(t.title, "Тёмный лес");
  assert.deepEqual(t.authors, ["Анна Петрова"]);
  assert.equal(t.language, "ru");
  assert.equal(t.toc.length, 2);
  // RTF with Cyrillic in \\uN escapes.
  const rtf = new TextEncoder().encode("{\\rtf1\\ansi{\\info{\\title Book}{\\author Jane Doe}}\\pard Hello \\u1052?\\u1080?\\u1088?.\\par}");
  const r = open(rtf, true, "x.rtf");
  assert.equal(r.from, "RTF");
  assert.equal(r.title, "Book");
  assert.deepEqual(r.authors, ["Jane Doe"]);
  // HTML.
  const h = open(new TextEncoder().encode("<html lang=en><title>Work</title><meta name=author content='Jane Doe'><body><h2>One</h2><p>A<h2>Two</h2>B"), true, "w.html");
  assert.equal(h.from, "HTML");
  assert.equal(h.title, "Work");
  assert.deepEqual(h.authors, ["Jane Doe"]);
  assert.deepEqual(h.toc.map((t) => t.title), ["One", "Two"]);
  // DOCX.
  const docx = zip([
    ["[Content_Types].xml", `<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>`],
    ["docProps/core.xml", `<?xml version="1.0"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Отчёт</dc:title><dc:creator>Иванов, Иван</dc:creator><dc:language>ru</dc:language></cp:coreProperties>`],
    ["word/document.xml", `<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:r><w:t>Начало</w:t></w:r></w:p><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Жирный</w:t></w:r><w:r><w:t xml:space="preserve"> текст.</w:t></w:r></w:p></w:body></w:document>`],
  ]);
  const w = open(docx, true, "report.docx");
  assert.equal(w.from, "DOCX");
  assert.equal(w.title, "Отчёт");
  assert.deepEqual(w.authors, ["Иван Иванов"]);
  // A comic: pictures in name order.
  const png = (n) => new Uint8Array([0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10, ...Array(16).fill(n)]);
  const c = open(zip([["p10.png", png(3)], ["p2.png", png(2)], ["p1.png", png(1)]]), true, "Night_City 01.cbz");
  assert.equal(c.from, "CBZ");
  assert.equal(c.title, "Night City 01");
  assert.equal(c.cover, "image/png");
  assert.deepEqual([...cover()].slice(8, 10), [1, 1]);
  assert.equal(open(save({ ...c, title: "New" })).title, "New");
});

test("converts a KFX book to an EPUB through WebAssembly", async () => {
  await load(readFileSync(new URL("../docs/epub.wasm", import.meta.url)));
  const chapters = [{ title: "Глава 1", text: ["Текст книги.", "Ещё абзац."] }, { title: "Глава 2", text: ["Конец."] }];
  const b = open(kfx({ title: "Тёмный лес", author: "Петрова, Анна", language: "ru-RU", chapters }), true);
  assert.equal(b.from, "KFX");
  assert.equal(b.title, "Тёмный лес");
  assert.deepEqual(b.authors, ["Анна Петрова"]);
  assert.equal(b.language, "ru");
  assert.deepEqual(b.toc, [{ depth: 0, title: "Глава 1" }, { depth: 0, title: "Глава 2" }]);
  assert.equal(open(save({ ...b, title: "Новое" })).title, "Новое");
  assert.throws(() => open(new Uint8Array([0xea, ...new TextEncoder().encode("DRMION"), 0xee, 0, 0]), true), /DRM/);
});
