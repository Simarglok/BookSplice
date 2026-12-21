import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { load, open, save, cover } from "./epub.js";

import { zip } from "./zip.test-helper.mjs";
import { mobi } from "./mobi.test-helper.mjs";
import { kfx } from "./kfx.test-helper.mjs";
const opf = `<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="u"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="u">x</dc:identifier><dc:title>Old</dc:title><dc:creator>Анна Петрова</dc:creator><dc:language>ru</dc:language></metadata><manifest><item id="n" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="c" href="c.jpg" media-type="image/jpeg" properties="cover-image"/></manifest><spine><itemref idref="n"/></spine></package>`;
const book = zip([
  ["mimetype", "application/epub+zip"],
  ["META-INF/container.xml", `<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>`],
  ["OPS/book.opf", opf],
  ["OPS/nav.xhtml", `<html><body><nav epub:type="toc"><ol><li><a href="#">Глава 1</a></li></ol></nav></body></html>`],
  ["OPS/c.jpg", new Uint8Array([255, 216, 255, 1])],
]);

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
