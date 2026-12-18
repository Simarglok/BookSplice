import test from "node:test";
import assert from "node:assert/strict";
import {
  detectLanguage,
  audibleRegion,
  alignChapters,
  audibleChanges,
  audibleChapters,
  cleanTitle,
  chaptersURL,
} from "./sources.js";

test("language comes from tag codes first, then from title and author", () => {
  assert.equal(detectLanguage("rus", "Words", "Author"), "ru");
  assert.equal(detectLanguage("en-US", "Мастер и Маргарита", ""), "en");
  assert.equal(detectLanguage("Russian", "", ""), "ru");
  assert.equal(detectLanguage("", "Мастер и Маргарита", "Михаил Булгаков"), "ru");
  assert.equal(detectLanguage("", "Кобзар", "Тарас Шевченко, її"), "uk");
  assert.equal(detectLanguage("", "Words of Radiance", "Brandon Sanderson"), "en");
  assert.equal(detectLanguage("", "Die Straße", "Autor"), "de");
  assert.equal(detectLanguage("", "", ""), "");
  assert.equal(audibleRegion("de"), "de");
  assert.equal(audibleRegion("ru"), "us");
  assert.equal(chaptersURL("B00HWF0MHW", "uk"), "https://api.audnex.us/books/B00HWF0MHW/chapters?region=uk");
});

test("credits and part headings merge into the neighbouring track", () => {
  const chapters = [
    { title: "Opening Credits", seconds: 46 },
    { title: "Prologue", seconds: 2339 },
    { title: "Part One", seconds: 8 },
    { title: "1. Start", seconds: 3469 },
    { title: "2. Middle", seconds: 2158 },
    { title: "Epilogue", seconds: 781 },
    { title: "End Credits", seconds: 59 },
  ];
  const a = alignChapters([2384, 3476, 2157, 841], chapters);
  assert.deepEqual(
    a.map((x) => [x.title, x.first, x.last, x.timed]),
    [
      ["Prologue", 1, 2, true],
      ["1. Start", 3, 4, true],
      ["2. Middle", 5, 5, true],
      ["Epilogue", 6, 7, true],
    ],
  );
  // A different track count or wrong durations never shift titles.
  assert.equal(alignChapters([2384, 3476, 2157], chapters), null);
  assert.equal(alignChapters([600, 600, 600, 600], chapters), null);
  // One track off by a few percent stays in place but is order-only.
  const off = alignChapters([2384, 3476, 2157, 870], chapters);
  assert.equal(off[3].timed, false);
  const q = {
    count: 4,
    chapters: [3, 4].map((p) => ({ id: "c" + p, position: p, seconds: [0, 0, 2157, 870][p - 1] })),
  };
  const changes = audibleChanges(q, off, "B00HWF0MHW", "us");
  assert.equal(changes[0].duration, 2158);
  assert.equal(changes[1].basis, "order");
  assert.equal(changes[1].duration, undefined);
  assert.match(changes[1].reason, /chapters 6–7 merged by duration/);
});

test("Audible titles are cleaned and failures return null", async () => {
  assert.equal(cleanTitle("8. Knives &#x2022; Field &amp; <b>x</b>"), "8. Knives • Field & bx/b");
  const ok = async () => ({
    ok: true,
    json: async () => ({ chapters: [{ title: "Prologue", lengthMs: 1000 }] }),
  });
  assert.deepEqual(await audibleChapters("B00HWF0MHW", "us", ok), [
    { title: "Prologue", seconds: 1 },
  ]);
  assert.equal(await audibleChapters("bad", "us", ok), null);
  assert.equal(await audibleChapters("B00HWF0MHW", "us", async () => ({ ok: false })), null);
  assert.equal(
    await audibleChapters("B00HWF0MHW", "us", async () => {
      throw Error("offline");
    }),
    null,
  );
});
