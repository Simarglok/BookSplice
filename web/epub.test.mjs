import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { load, open, save, cover } from "./epub.js";

import { zip } from "./zip.test-helper.mjs";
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
