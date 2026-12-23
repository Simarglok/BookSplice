import test from "node:test";
import assert from "node:assert/strict";
globalThis.document ??= { documentElement: { lang: "en" }, getElementById: () => null };
const { about, appleRows } = await import("./covers.js");
test("store results are matched to the book", () => {
  const q = "Edgedancer Brandon Sanderson";
  assert.ok(about(q, "Edgedancer (Stormlight Archive)", "Brandon Sanderson"));
  assert.ok(about("Tress", "Tress of the Emerald Sea", "Brandon Sanderson"));
  assert.ok(!about(q, "The Way of Kings", "Brandon Sanderson"));
  assert.ok(!about(q, "Edgedancer", "Somebody Else"));
  assert.ok(about("Чёрный лес Анна Петрова", "Черный лес", "Анна Петрова"));
  const art = "https://is1-ssl.mzstatic.com/image/c.jpg/100x100bb.jpg";
  const book = { trackId: 7, trackName: "Edgedancer", artistName: "Brandon Sanderson", artworkUrl100: art };
  const rows = appleRows({ results: [book, { ...book, trackName: "Elantris" }, { ...book, artworkUrl100: "https://evil.com/a/b" }] }, q, "other");
  assert.deepEqual(rows.map((r) => r.url), ["https://is1-ssl.mzstatic.com/image/c.jpg/2000x2000bb.jpg"]);
});
