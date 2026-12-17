import test from "node:test";
import assert from "node:assert/strict";
import {
  parse,
  overlay,
  timeline,
  safeTag,
  coverage,
  prompt,
} from "./metadata.js";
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
test("mobile quotes, a single edit and an unknown total", () => {
  const raw = JSON.stringify({
    ...good,
    count: 0,
    note: "Verified.",
    changes: good.changes[1],
  });
  const smart = raw.replace(/"([^"]*)"/g, "“$1”");
  for (const s of [
    smart,
    raw,
    smart.replace(/“id”.*$/, raw.slice(raw.indexOf('"id"'))),
  ]) {
    const result = parse(s, req);
    assert.equal(result.repaired, true);
    assert.equal(result.changes[0].id, "narrator");
    assert.equal(result.changes.length, 1);
  }
  const note = 'Keep “quoted text” and "straight" quotes';
  assert.equal(read({ ...good, note }).note, note);
  assert.throws(
    () => parse(smart.replace("demo-42", "other"), req),
    /another request/,
  );
  assert.throws(
    () => parse(raw.replace('"v":1', '"v":1,"\\u0076":1'), req),
    /Duplicate/,
  );
  assert.throws(() => parse(raw.slice(0, -1), req), /Invalid JSON/);
  assert.throws(() => parse(" ".repeat(262145), req), /256 KiB/);
});
test("Keep only independent valid edits and reject ambiguous identities", () => {
  const [chapter, narrator] = good.changes;
  for (const bad of [
    { ...chapter, source: "http://example.org/a" },
    { ...chapter, position: 0 },
    { ...chapter, reason: "x".repeat(251) },
    { ...chapter, id: "foreign" },
    null,
  ]) {
    const r = read({ ...good, changes: [bad, narrator] });
    assert.deepEqual(
      r.changes.map((c) => c.id),
      ["narrator"],
    );
    assert.equal(r.issues.length, 1);
  }
  const r = read({ ...good, changes: [chapter, narrator, chapter] });
  assert.deepEqual(
    r.changes.map((c) => c.id),
    ["narrator"],
  );
  assert.equal(r.issues.length, 2);
  for (const key of ["request", "revision", "batch", "v", "count"])
    assert.throws(() =>
      read({ ...good, [key]: null, changes: [null, narrator] }),
    );
  assert.equal(read({ ...good, changes: [] }).changes.length, 0);
  assert.match(prompt(req, false), /complete narrator cast/);
  assert.match(prompt(req, false), /MUST be an array/);
});
test("order suggestions need an explicit basis, the same track and a safe source", () => {
  const { duration, ...rest } = good.changes[0];
  const candidate = { ...rest, basis: "order" };
  const reply = (c) => read({ ...good, count: 0, changes: [c] });
  assert.equal(reply(candidate).changes[0].mismatch, false);
  assert.equal(
    reply({ ...candidate, id: "c2-0", position: 3 }).changes[0].mismatch,
    true,
  );
  for (const patch of [
    { basis: undefined },
    { basis: "guess" },
    { position: 1 },
    { duration },
    { source: "file:///a" },
    { id: "author" },
    { id: "c34-0" },
  ])
    assert.throws(() => reply({ ...candidate, ...patch }));
  const q = {
    ...req,
    batch: 2,
    count: 106,
    chapters: [{ id: "c30-0", position: 31, name: "Interlude" }],
  };
  const raw = JSON.stringify({
    ...good,
    batch: 2,
    count: 0,
    changes: [{ ...candidate, position: 31, id: "c30-0" }],
  });
  assert.equal(parse(raw, q).changes[0].mismatch, false);
  assert.throws(() => parse(raw, req));
  assert.match(prompt(q, false), /table of contents/);
  assert.match(prompt(q, false), /null,"alignment reason"/);
});
test("validate before answering, with different delivery formats", () => {
  for (const ru of [false, true]) {
    const p = prompt(req, ru);
    assert.match(p, /JSON.parse or json.loads/);
    assert.match(p, /explain missing positions/);
    assert.match(p, /one fenced ...json/);
    assert.match(
      prompt(req, ru, "abc"),
      /raw JSON serialized as reply \(no Markdown\)/,
    );
  }
});
test("repair missing brackets only for a complete list of changes", () => {
  const raw = JSON.stringify({ ...good, note: 'test { }, "ok"' })
    .replace('"changes":[', "“changes”:")
    .replace('],"note"', ",“note”");
  const r = parse("```json\n" + raw + "\n```", req);
  assert.ok(r.repaired);
  assert.deepEqual(r.changes, read(good).changes);
  assert.equal(r.note, 'test { }, "ok"');
  for (const bad of [
    raw.slice(0, -1),
    raw + "{}",
    raw.replace(req.request, "wrong"),
    raw.replace("“changes”", '"v":1,"changes"'),
    raw.replace("}," + "{", '},{"unrelated":1},{'),
  ])
    assert.throws(() => parse(bad, req));
});
test("coverage ignores book fields and unsupported claims in note", () => {
  const chapters = Array.from({ length: 30 }, (_, i) => ({
    id: "c0-" + i,
    position: i + 1,
    seconds: 2393,
  }));
  const q = { ...req, count: 106, chapters };
  const changes = [
    good.changes[1],
    ...chapters.slice(0, 17).map(({ id, position }) => ({
      ...good.changes[0],
      id,
      position,
      duration: position === 1 ? 2382 : 2392,
    })),
  ];
  const raw = JSON.stringify({
    ...good,
    count: 106,
    note: "All 30 match",
    changes,
  })
    .replace('"changes":[', "“changes”:")
    .replace("]", "");
  const r = parse(raw, q);
  assert.equal(r.changes.length, 18);
  assert.match(coverage(r.changes, q, false), /17 of 30.*18–30.*tracks 1\.$/);
  assert.match(coverage(r.changes, q, true), /17 из 30.*18–30.*с — 1\.$/);
  assert.match(
    coverage(
      [],
      { chapters: [{ position: 31 }, { position: 32 }, { position: 34 }] },
      true,
    ),
    /31–32, 34/,
  );
});

import { batches, requestURL } from "./metadata.js";
const longBook = (n) => ({
  ...req,
  count: n,
  chapters: Array.from({ length: n }, (_, i) => ({
    id: "c0-" + i,
    position: i + 1,
    seconds: 1200,
    name: String(i + 1).padStart(3, "0") + ".Example",
  })),
});
test("compact links retain global positions across 256-track boundaries", () => {
  for (const n of [31, 106, 256, 257, 512, 600])
    for (const ru of [true, false]) {
      const q = longBook(n),
        parts = batches(q, ru);
      assert.equal(parts.length, Math.ceil(n / 256));
      assert.deepEqual(
        parts.flatMap((x) => x.chapters),
        q.chapters,
      );
      for (const [i, part] of parts.entries()) {
        const p = prompt(part, ru),
          wire = JSON.parse(p.split("\n").at(-1));
        assert.ok(requestURL(p).length <= 8000);
        assert.equal(wire.first, 1 + i * 256);
        assert.equal(wire.last, Math.min(n, (i + 1) * 256));
        assert.equal(wire.seconds.length, part.chapters.length);
        assert.equal(wire.batch, i + 1);
      }
    }
  const q = longBook(106);
  q.chapters.forEach((c, i) => (c.name = "Длинное название ".repeat(8) + i));
  const parts = batches(q, true);
  assert.ok(parts.length > 1);
  assert.deepEqual(parts, batches(q, false));
  assert.deepEqual(
    parts.flatMap((x) => x.chapters),
    q.chapters,
  );
  assert.ok(parts.every((x) => requestURL(prompt(x, true)).length <= 8000));
});
test("shared evidence, duplicates, invalid URLs and stale replies", () => {
  const [first, second] = batches(longBook(257), false);
  const payload = {
    ...good,
    count: 257,
    trackSource: "https://example.org/toc",
    trackReason: "Index",
    changes: first.chapters.map((c) => [
      c.position,
      "Chapter " + c.position,
      1200,
    ]),
  };
  const read = (q, patch = {}) =>
    parse(JSON.stringify({ ...payload, ...patch }), q);
  assert.equal(read(first).changes.length, 256);
  assert.throws(() => read(first, { trackSource: "javascript:bad" }));
  assert.throws(() =>
    read(first, {
      changes: [
        [1, "A", 1200],
        [1, "B", 1200],
      ],
    }),
  );
  assert.throws(() => read(second));
  assert.throws(() => read(second, { batch: 2, changes: [[1, "A", 1200]] }));
  const result = read(second, {
    batch: 2,
    changes: [[257, "Finale", null, "Contents"]],
  });
  assert.equal(result.changes[0].id, "c0-256");
  assert.equal(result.changes[0].basis, "order");
  assert.equal(result.changes[0].source, payload.trackSource);
});
