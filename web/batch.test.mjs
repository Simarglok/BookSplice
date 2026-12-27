import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { books, names, stem, zip, convert, report } from "./batch.js";
import { load, open, save } from "./epub.js";

const file = (name, text, rel = "", size) => ({
  name,
  webkitRelativePath: rel,
  size: size ?? text.length,
  arrayBuffer: async () => new TextEncoder().encode(text).buffer,
});

test("books and their EPUB names", () => {
  assert.equal(stem("Книга.fb2.zip"), "Книга");
  assert.equal(stem("a.b.mobi"), "a.b");
  const list = books([
    file("a.fb2", "x", "Lib/a.fb2"),
    file("a.mobi", "x", "Lib/a.mobi"),
    file("b.epub", "x", "Lib/b.epub"),
    file("Readme.txt", "x", "Lib/Readme.txt"),
    file("long.txt", "x", "Lib/sub/long.txt", 20000),
    file("page.html", "x", "Lib/page.html", 20000),
    file("note.txt", "x"),
    file("work.html", "x"),
    file(".hidden.fb2", "x", "Lib/.hidden.fb2"),
  ]);
  assert.deepEqual(list.map((f) => f.name), ["a.fb2", "a.mobi", "long.txt", "note.txt", "work.html"]);
  assert.deepEqual(names(list), ["a.epub", "a (MOBI).epub", "sub/long.epub", "note.epub", "work.epub"]);
});

test("a stored ZIP has UTF-8 names and a directory", () => {
  const z = zip([["Тест/a.epub", new Uint8Array([1, 2, 3])], ["r.txt", new TextEncoder().encode("hi")]]);
  const v = new DataView(z.buffer);
  assert.equal(v.getUint32(0, true), 0x04034b50);
  assert.equal(v.getUint16(6, true), 0x0800);
  const end = z.length - 22;
  assert.equal(v.getUint32(end, true), 0x06054b50);
  assert.equal(v.getUint16(end + 10, true), 2);
});

test("converts several books through WebAssembly", async () => {
  await load(readFileSync(new URL("../docs/epub.wasm", import.meta.url)));
  const fb2 = `<?xml version="1.0" encoding="utf-8"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><description><title-info><author><first-name>Анна</first-name><last-name>Петрова</last-name></author>
<book-title>Тёмный лес</book-title><lang>ru</lang></title-info></description><body><section><title><p>Глава 1</p></title><p>Текст.</p></section></body></FictionBook>`;
  const steps = [];
  const items = await convert([file("Лес.fb2", fb2), file("bad.fb2", "<FictionBook></FictionBook>")], {
    open,
    save,
    ru: true,
    progress: async (d, t) => steps.push(`${d}/${t}`),
  });
  assert.deepEqual(steps, ["0/2", "1/2", "2/2"]);
  assert.equal(items[0].from, "FB2");
  assert.equal(open(items[0].bytes).title, "Тёмный лес");
  assert.deepEqual(items[0].issues.map((i) => i.kind), ["cover"]);
  assert.match(items[1].error, /сконвертировать FB2/);
  const r = report(items, true);
  assert.match(r, /^BookSplice: сконвертировано 1, не удалось 1/);
  assert.match(r, /bad\.fb2 — Не удалось сконвертировать FB2/);
  assert.match(r, /Лес\.fb2 \(FB2\) → Лес\.epub\n    Нет обложки/);
});
