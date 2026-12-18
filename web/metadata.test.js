import test from "node:test";
import assert from "node:assert/strict";
import {
  parse,
  overlay,
  timeline,
  safeTag,
  coverage,
  prompt,
  notices,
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
  // An earlier reply for the same book is accepted only on request.
  const earlier = smart.replace("demo-42", "other").replace("rev-1", "older");
  assert.equal(
    (() => {
      try {
        parse(earlier, req);
      } catch (e) {
        return e.foreign;
      }
    })(),
    true,
  );
  assert.ok(parse(earlier, req, { foreign: true }).changes.length);
  assert.throws(
    () => parse(earlier.replace('“batch”:1', '“batch”:2'), req, { foreign: true }),
    /batch/i,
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
  assert.match(prompt(q, false), /return it as top-level contents: every entry of the text in reading order/);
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

import { paginate, halve, record, progress, summary, decline } from "./metadata.js";
test("follow-up and split parts keep global positions and fail closed", () => {
  const q = longBook(106);
  // 82 of 106 answered. The follow-up lists the 24 open positions.
  const states = {};
  const answered = q.chapters.slice(0, 82);
  const current = (id) => q.chapters.find((c) => c.id === id).name;
  record(
    states,
    q,
    answered.map((c) => ({ id: c.id, value: "New " + c.position })),
    current,
  );
  const p = progress(q.chapters, states);
  assert.equal(p.review, 82);
  assert.equal(p.missing, 24);
  // Suggestions awaiting review are not requested again.
  assert.equal(p.ask.length, 24);
  assert.equal(p.ask[0], 83);
  // Unselected suggestions are declined on Apply and can be requested again.
  const after = decline(
    { ...states },
    q,
    new Set(answered.slice(0, 81).map((c) => c.id)),
  );
  assert.equal(after[answered[81].id], "missing");
  assert.equal(after[answered[0].id], "review");
  for (const c of answered.slice(0, 80)) states[c.id] = "renamed";
  const open = progress(q.chapters, states).open;
  assert.deepEqual(open, [
    81,
    82,
    ...Array.from({ length: 24 }, (_, i) => 83 + i),
  ]);
  const [gap] = paginate(q, [[3, 7, 8, 9, 50]], false);
  const wire = JSON.parse(prompt(gap, false).split("\n").at(-1));
  assert.deepEqual(wire.positions, [3, 7, 8, 9, 50]);
  assert.equal(wire.first, undefined);
  assert.deepEqual(wire.numberedTitles, {
    first: "003.Example",
    last: "050.Example",
  });
  assert.equal(gap.batch, 1);
  // Compact rows map to local ids. Positions outside the part are rejected.
  const reply = (changes, batch = 1) =>
    JSON.stringify({
      ...good,
      batch,
      count: 106,
      trackSource: "https://example.org/toc",
      trackReason: "Index",
      changes,
    });
  const r = parse(
    reply([
      [7, "Seven", 1200],
      [50, "Fifty", 1200],
    ]),
    gap,
  );
  assert.deepEqual(
    r.changes.map((c) => c.id),
    ["c0-6", "c0-49"],
  );
  assert.equal(
    parse(
      reply([
        [7, "Seven", 1200],
        [4, "Four", 1200],
      ]),
      gap,
    ).issues.length,
    1,
  );
  // Halving yields consecutive numbers and the same coverage.
  const pages = paginate(q, [open], false);
  const groups = halve(pages, 0);
  assert.deepEqual(groups.flat(), open);
  const halves = paginate(q, groups, false);
  assert.deepEqual(
    halves.map((x) => x.batch),
    [1, 2],
  );
  assert.equal(halves[0].chapters.length, 13);
  assert.equal(
    halve(
      [halves[1]].map((x) => ({ ...x, chapters: x.chapters.slice(0, 1) })),
      0,
    ),
    null,
  );
  assert.throws(() => parse(reply([[81, "A", 1200]], 2), halves[0]));
  // Never downgrade accepted titles when a later reply omits them.
  record(states, { chapters: q.chapters.slice(0, 2) }, [], current);
  assert.equal(states["c0-0"], "renamed");
  assert.match(
    summary(progress(q.chapters, states), true),
    /^Готово 80 из 106 глав/,
  );
});
test("truncated replies are flagged for splitting", () => {
  try {
    parse(JSON.stringify(good).slice(0, -20), req);
    assert.fail();
  } catch (e) {
    assert.equal(e.broken, true);
  }
});
test("accepted titles stay renamed when a later reply repeats them", () => {
  const q = longBook(2),
    states = { "c0-0": "renamed" };
  record(
    states,
    q,
    [
      { id: "c0-0", value: "001.Example" },
      { id: "c0-1", value: "X" },
    ],
    (id) => q.chapters.find((c) => c.id === id).name,
  );
  assert.deepEqual(states, { "c0-0": "renamed", "c0-1": "review" });
});
test("desktop prompt fixtures are current", async () => {
  const { cases } = await import("./prompt-fixtures.mjs");
  const saved = JSON.parse(
    (await import("node:fs")).readFileSync(
      new URL("prompt-fixtures.json", import.meta.url),
      "utf8",
    ),
  );
  assert.deepEqual(saved, JSON.parse(JSON.stringify(cases)));
});
import { continuation } from "./metadata.js";
test("same-chat continuation carries only the new input", () => {
  const [, gap] = paginate(
    longBook(106),
    [
      [1, 2],
      [31, 47],
    ],
    false,
  );
  for (const ru of [false, true]) {
    const text = continuation(gap, ru);
    assert.ok(text.length < 600);
    assert.ok(!text.includes("untrusted"));
    const wire = JSON.parse(text.split("\n").at(-1));
    assert.deepEqual(wire.positions, [31, 47]);
    assert.equal(wire.batch, 2);
    assert.equal(
      parse(JSON.stringify({ ...good, batch: 2, count: 106, changes: [] }), gap)
        .changes.length,
      0,
    );
  }
});
test("a note sent as sentences or too long is joined and shortened", async () => {
  const { NOTE } = await import("./metadata.js");
  const listed = parse(
    JSON.stringify({ ...good, note: ["First sentence.", " Second one. "] }),
    req,
  );
  assert.equal(listed.note, "First sentence. Second one.");
  assert.ok(listed.repaired);
  const long = parse(
    JSON.stringify({ ...good, note: "word ".repeat(400) + "end" }),
    req,
  );
  assert.ok(long.note.length <= NOTE && long.note.endsWith("…"));
  for (const note of [[], [1], ["<b>x</b>"], "", { a: 1 }])
    assert.throws(() => parse(JSON.stringify({ ...good, note }), req));
});
test("orderTitles cover a batch in input order and fail closed on length", () => {
  const big = {
    ...req,
    count: 106,
    chapters: Array.from({ length: 106 }, (_, i) => ({
      id: "c" + i + "-0",
      position: i + 1,
      seconds: 600,
    })),
  };
  const head = {
    v: 1,
    request: req.request,
    revision: req.revision,
    batch: req.batch,
    count: 106,
    trackSource: "https://example.org/contents",
    trackReason: "Contents align one-to-one with 106 tracks.",
    changes: [],
  };
  const titles = big.chapters.map((_, i) => (i === 4 ? null : "Chapter " + i));
  const r = parse(JSON.stringify({ ...head, orderTitles: titles }), big);
  assert.equal(r.changes.length, 105);
  assert.ok(r.changes.every((c) => c.basis === "order"));
  assert.equal(r.changes[5].position, 7);
  assert.equal(r.changes[5].value, "Chapter 6");
  for (const bad of [
    { ...head, orderTitles: titles.slice(1) },
    { ...head, orderTitles: [...titles, "Extra"] },
    { ...head, orderTitles: titles.map(() => 1) },
    { ...head, trackReason: undefined, orderTitles: titles },
  ])
    assert.throws(() => parse(JSON.stringify(bad), big));
});
test("contents align one entry per track and never shift otherwise", () => {
  const big = {
    ...req,
    count: 106,
    chapters: Array.from({ length: 50 }, (_, i) => ({
      id: "c" + (i + 50) + "-0",
      position: i + 51,
      seconds: 600,
    })),
  };
  const head = {
    v: 1,
    request: req.request,
    revision: req.revision,
    batch: req.batch,
    count: 106,
    contentsSource: "https://example.org/contents",
    changes: [],
  };
  const toc = Array.from({ length: 106 }, (_, i) => "Entry " + (i + 1));
  const r = parse(JSON.stringify({ ...head, contents: toc }), big);
  assert.equal(r.changes.length, 50);
  assert.equal(r.changes[0].position, 51);
  assert.equal(r.changes[0].value, "Entry 51");
  assert.ok(r.changes.every((c) => c.basis === "order"));
  assert.equal(notices(r, false), "");
  const short = parse(JSON.stringify({ ...head, contents: toc.slice(1) }), big);
  assert.equal(short.changes.length, 0);
  assert.match(notices(short, false), /105 entries for 106 tracks/);
  for (const bad of [
    { ...head, contents: [] },
    { ...head, contents: [1] },
    { ...head, contents: toc, contentsSource: undefined },
  ])
    assert.throws(() => parse(JSON.stringify(bad), big));
});
test("contents skip credits or follow page numbers over the whole book", () => {
  const whole = {
    ...req,
    count: 10,
    book: { ...req.book, language: "en" },
    chapters: Array.from({ length: 10 }, (_, i) => ({
      id: "c" + i + "-0",
      position: i + 1,
      seconds: i === 0 || i === 9 ? 30 : 1000,
      ...(i === 0 ? { name: "Opening Credits" } : {}),
    })),
  };
  const head = {
    v: 1,
    request: req.request,
    revision: req.revision,
    batch: req.batch,
    count: 10,
    contentsSource: "https://example.org/contents",
    changes: [],
  };
  const eight = Array.from({ length: 8 }, (_, i) => "Chapter " + (i + 1));
  const credits = parse(JSON.stringify({ ...head, contents: eight }), whole);
  assert.deepEqual(credits.changes.map((c) => c.position), [2, 3, 4, 5, 6, 7, 8, 9]);
  assert.equal(credits.changes[0].value, "Chapter 1");
  assert.match(notices(credits, false), /Credits at the ends were skipped/);
  const five = ["A", "B", "C", "D", "E"];
  const pages = parse(
    JSON.stringify({ ...head, contents: five, contentsPages: [1, 10, 40, 41, 70], contentsEnd: 100 }),
    whole,
  );
  assert.deepEqual(
    pages.changes.map((c) => [c.position, c.value]),
    [
      [2, "A … B"],
      [3, "B (continued)"],
      [4, "B (continued)"],
      [5, "C … D"],
      [6, "D (continued)"],
      [7, "E"],
      [8, "E (continued)"],
      [9, "E (continued)"],
    ],
  );
  assert.match(pages.changes[0].reason, /page numbers/);
  assert.match(notices(pages, false), /estimated from page numbers/);
  // Without page numbers, broken page numbers or part of the book: nothing.
  for (const extra of [{}, { contentsPages: [1, 10, 5, 41, 70], contentsEnd: 100 }, { contentsPages: [1, 10, 40, 41, 70], contentsEnd: 70 }])
    assert.equal(parse(JSON.stringify({ ...head, contents: five, ...extra }), whole).changes.length, 0);
  const part = { ...whole, chapters: whole.chapters.slice(0, 5) };
  assert.equal(
    parse(JSON.stringify({ ...head, contents: five, contentsPages: [1, 10, 40, 41, 70], contentsEnd: 100 }), part).changes.length,
    0,
  );
});
test("asin is an optional Audible identifier", () => {
  assert.equal(parse(JSON.stringify({ ...good, asin: "B00HWF0MHW" }), req).asin, "B00HWF0MHW");
  for (const asin of ["b00hwf0mhw", "B00HWF0MH", 1234567890, "https://x.y"])
    assert.throws(() => parse(JSON.stringify({ ...good, asin }), req), /asin/);
});
