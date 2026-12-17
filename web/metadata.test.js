import test from "node:test";
import assert from "node:assert/strict";
import { parse, overlay, timeline, safeTag, prompt } from "./metadata.js";
import req from "./example.json" with { type: "json" };
import good from "./reply.json" with { type: "json" };
const read = (x) => parse(JSON.stringify(x), req);
test("fixture and edition disagreement", () => {
  assert.equal(read(good).changes[0].mismatch, false);
  const c = good.changes[0];
  for (const patch of [{ duration: 120 }, { position: 1 }])
    assert.ok(
      read({ ...good, changes: [{ ...c, ...patch }] }).changes[0].mismatch,
    );
});
test("reject malformed, stale, unsafe and duplicate data", () => {
  const c = good.changes[0];
  for (const patch of [
    { batch: 2 },
    { v: 2 },
    { revision: "old" },
    { request: "other" },
    { order: [] },
    { changes: [c, c] },
    ...[
      { id: "c8" },
      { start: 1 },
      { source: "javascript:alert(1)" },
      { source: "https://127.0.0.1/" },
      { value: "<script>" },
      { value: " " },
      { value: "x".repeat(251) },
    ].map((x) => ({ changes: [{ ...c, ...x }] })),
  ])
    assert.throws(() => read({ ...good, ...patch }));
  assert.throws(() => parse("{", req));
  for (const s of ["/Users/a", "C:\\temp", "api_key=xxx", "a@b.com"])
    assert.equal(safeTag(s), false);
  assert.ok(prompt(req, true).includes("demo-42"));
});
test("join markers resolved before renaming, changed structure fails closed", () => {
  const t = {
    rate: 44100,
    title: "Part",
    seconds: 1,
    chapters: [
      { name: "A", start: 0 },
      { name: "B", start: 0.98 },
    ],
  };
  const layout = timeline([t, { ...t, title: "B", chapters: [] }]);
  assert.deepEqual(
    layout.map((c) => c.id),
    ["c0-0", "c1-0"],
  );
  const s = {
      rate: 100,
      chapters: layout.map((c) => ({ ...c, start: c.start * 100 })),
    },
    edits = { layout, names: { "c1-0": "New" } };
  assert.ok(overlay(s, edits));
  assert.equal(s.chapters[1].name, "New");
  s.chapters[1].name = "B";
  s.chapters[1].offset += 0.04;
  assert.ok(!overlay(s, edits));
});
