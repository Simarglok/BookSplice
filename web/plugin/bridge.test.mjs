import assert from "node:assert/strict";
import { test } from "node:test";
import { bridge } from "./bridge.mjs";
import example from "../example.json" with { type: "json" };
import reply from "../reply.json" with { type: "json" };
test("separate owners, one claim, one validated reply, expiry and cancellation", () => {
  let now = 0;
  const { client, rpc } = bridge(() => now);
  const start = () => {
    const request = {
      ...example,
      request: crypto.randomUUID(),
      revision: crypto.randomUUID(),
    };
    return { ...client("start", { request }), request };
  };
  const a = start(),
    b = start();
  const tool = (name, args) =>
    rpc({
      id: 1,
      method: "tools/call",
      params: { name: "booksplice." + name, arguments: args },
    }).result;
  const claim = (pair) => tool("claim", { pair });
  const message = claim(a.pair).content[0].text;
  assert.ok(!message.includes(a.owner) && !message.includes(a.pair));
  assert.ok(claim(a.pair).isError && claim(a.owner).isError);
  const ticket = message.match(/ticket ([a-f0-9]{64})/)[1];
  const submit = (j) =>
    tool("submit", {
      ticket,
      reply: JSON.stringify({
        ...reply,
        request: j.request.request,
        revision: j.request.revision,
      }),
    });
  assert.ok(submit(b).isError);
  assert.equal(submit(a).isError, undefined);
  assert.ok(submit(a).isError);
  assert.equal(client("result", b).reply, null);
  assert.throws(() => client("result", { owner: ticket }));
  assert.ok(client("result", a).reply);
  client("cancel", a);
  assert.throws(() => client("result", a));
  now = 1800001;
  assert.ok(claim(b.pair).isError);
  assert.throws(() => client("result", b));
  assert.throws(() =>
    client("start", { request: { ...b.request, path: "blocked" } }),
  );
});
test("a direct chat can retrieve the selected request and submit a reply", () => {
  const { rpc } = bridge();
  const tools = rpc({ id: 1, method: "tools/list" }).result.tools;
  const available = tools
    .filter(
      (t) =>
        !t._meta?.ui?.visibility || t._meta.ui.visibility.includes("model"),
    )
    .map((t) => t.name);
  assert.deepEqual(available, ["booksplice.claim", "booksplice.submit"]);
});
test("repair one mobile suggestion and keep retry available after invalid input", () => {
  const { rpc, client } = bridge();
  const request = {
    ...example,
    request: crypto.randomUUID(),
    revision: crypto.randomUUID(),
  };
  const job = client("start", { request });
  const tool = (name, args) =>
    rpc({
      id: 1,
      method: "tools/call",
      params: { name: "booksplice." + name, arguments: args },
    }).result;
  const message = tool("claim", { pair: job.pair }).content[0].text;
  const ticket = message.match(/ticket ([a-f0-9]{64})/)[1];
  const payload = {
    ...reply,
    request: request.request,
    revision: request.revision,
    changes: reply.changes[1],
  };
  const bad = tool("submit", {
    ticket,
    reply: JSON.stringify({ ...payload, batch: 2 }),
  });
  assert.equal(bad.isError, true);
  assert.match(bad.content[0].text, /batch/);
  assert.equal(client("result", job).reply, null);
  const ok = tool("submit", {
    ticket,
    reply: JSON.stringify(payload).replace(/"([^"]*)"/g, "“$1”"),
  });
  assert.ok(!ok.isError);
  const result = client("result", job);
  assert.match(result.notice, /repaired/);
  assert.deepEqual(JSON.parse(result.reply), {
    ...payload,
    changes: [payload.changes],
  });
});
test("order-only proposals reach desktop without invented timings", () => {
  const { rpc, client } = bridge();
  const request = {
    ...example,
    request: crypto.randomUUID(),
    revision: crypto.randomUUID(),
  };
  const job = client("start", { request });
  const tool = (name, args) =>
    rpc({
      id: 1,
      method: "tools/call",
      params: { name: "booksplice." + name, arguments: args },
    }).result;
  const message = tool("claim", { pair: job.pair }).content[0].text;
  const ticket = message.match(/ticket ([a-f0-9]{64})/)[1];
  const { duration, ...chapter } = reply.changes[0];
  const payload = {
    ...reply,
    request: request.request,
    revision: request.revision,
    count: 0,
    changes: [{ ...chapter, basis: "order" }],
  };
  assert.ok(
    !tool("submit", { ticket, reply: JSON.stringify(payload) }).isError,
  );
  const result = client("result", job);
  assert.match(result.coverage, /1 of 3/);
  assert.deepEqual(JSON.parse(result.reply), payload);
});
test("desktop accepts 256 compact rows and a final partial batch", () => {
  const { rpc, client } = bridge();
  for (const batch of [1, 2]) {
    const request = {
      ...example,
      request: crypto.randomUUID(),
      revision: crypto.randomUUID(),
      batch,
      count: 257,
      chapters: Array.from({ length: batch === 1 ? 256 : 1 }, (_, i) => ({
        id: "c0-" + (i + (batch - 1) * 256),
        position: i + 1 + (batch - 1) * 256,
        seconds: 120,
      })),
    };
    const job = client("start", { request });
    const tool = (name, args) =>
      rpc({
        id: 1,
        method: "tools/call",
        params: { name: "booksplice." + name, arguments: args },
      }).result;
    const message = tool("claim", { pair: job.pair }).content[0].text;
    const ticket = message.match(/ticket ([a-f0-9]{64})/)[1];
    const payload = {
      ...reply,
      request: request.request,
      revision: request.revision,
      batch,
      count: 257,
      trackSource: "https://example.org/index",
      trackReason: "A".repeat(190),
      changes: request.chapters.map((c) => [c.position, "Title", 120]),
    };
    assert.ok(
      !tool("submit", { ticket, reply: JSON.stringify(payload) }).isError,
    );
    const r = JSON.parse(client("result", job).reply);
    assert.equal(r.changes.length, request.chapters.length);
    assert.equal(r.changes.at(-1).id, request.chapters.at(-1).id);
    assert.ok(!("trackSource" in r));
  }
});
test("desktop accepts follow-up parts with gaps but not reordered positions", () => {
  const { client } = bridge();
  const request = {
    ...example,
    request: crypto.randomUUID(),
    revision: crypto.randomUUID(),
    batch: 1,
    count: 106,
    chapters: [31, 47, 106].map((position) => ({
      id: "c0-" + (position - 1),
      position,
      seconds: 120,
    })),
  };
  assert.ok(client("start", { request }).pair);
  for (const chapters of [
    [...request.chapters].reverse(),
    [request.chapters[0], request.chapters[0]],
    [{ ...request.chapters[0], position: 107 }],
  ])
    assert.throws(() =>
      client("start", {
        request: { ...request, request: crypto.randomUUID(), chapters },
      }),
    );
});
test("one chat covers every part and follows up on missing tracks", () => {
  const { rpc, client } = bridge();
  const id = crypto.randomUUID(),
    rev = crypto.randomUUID();
  const requests = [1, 2, 3].map((batch) => ({
    ...example,
    request: id,
    revision: rev,
    batch,
    count: 600,
    chapters: Array.from({ length: batch < 3 ? 256 : 88 }, (_, i) => {
      const position = (batch - 1) * 256 + i + 1;
      return { id: "c" + (position - 1) + "-0", position, seconds: 120 };
    }),
  }));
  const job = client("start", { requests, ru: false });
  assert.equal(client("result", { ...job, from: 0 }).state, "waiting");
  const tool = (name, args) =>
    rpc({
      id: 1,
      method: "tools/call",
      params: { name: "booksplice." + name, arguments: args },
    }).result;
  let text = tool("claim", { pair: job.pair }).content[0].text;
  assert.match(text, /several parts/);
  assert.equal(client("result", { ...job, from: 0 }).state, "working");
  const answer = (skip = () => false) => {
    const ticket = text.match(/ticket ([a-f0-9]{64})/)[1];
    const wire = JSON.parse(text.split("\n").at(-1));
    const positions =
      wire.positions ??
      Array.from(
        { length: wire.last - wire.first + 1 },
        (_, i) => wire.first + i,
      );
    const r = tool("submit", {
      ticket,
      reply: JSON.stringify({
        v: 1,
        request: id,
        revision: rev,
        batch: wire.batch,
        count: 600,
        trackSource: "https://example.org/index",
        trackReason: "Index",
        changes: positions
          .filter((p) => !skip(p))
          .map((p) => [p, "T" + p, 120]),
      }),
    });
    assert.ok(!r.isError, r.content[0].text);
    text = r.content[0].text;
    return wire;
  };
  const skip = (p) => p === 5 || p === 300 || p === 600;
  answer(skip);
  assert.match(text, /^Part 1 of 3 accepted/);
  answer(skip);
  answer(skip);
  // Follow-up lists the three missing positions with global numbers.
  assert.match(text, /3 tracks still have no verified title: 5, 300, 600/);
  const gap = answer((p) => p === 600);
  assert.deepEqual(gap.positions, [5, 300, 600]);
  assert.equal(gap.batch, 4);
  // Second follow-up for the last track. No progress then stops the chain.
  const last = answer((p) => p === 600);
  assert.deepEqual([last.first, last.last], [600, 600]);
  assert.match(text, /All parts done/);
  const done = client("result", { ...job, from: 4 });
  assert.equal(done.state, "done");
  assert.equal(done.total, 5);
  assert.equal(JSON.parse(done.part.reply).changes.length, 0);
  assert.deepEqual(
    done.part.request.chapters.map((c) => c.position),
    [600],
  );
  // Mixed requests are rejected.
  for (const bad of [
    [requests[0], { ...requests[1], request: crypto.randomUUID() }],
    [requests[0], requests[0]],
  ])
    assert.throws(() => client("start", { requests: bad }));
});

import { handle } from "./relay.mjs";
import { local } from "./server.mjs";
import { once } from "node:events";
import { createServer } from "node:net";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
test("relay answers locally and forwards tool calls to the app", async () => {
  const path = join(mkdtempSync(join(tmpdir(), "bs-")), "mcp.sock");
  const list = await handle({ id: 1, method: "tools/list" }, path);
  assert.deepEqual(
    list.result.tools.map((t) => t.name),
    ["booksplice.draft", "booksplice.claim", "booksplice.submit"],
  );
  assert.equal(list.result.tools[1].annotations.readOnlyHint, true);
  const call = {
    jsonrpc: "2.0",
    id: 7,
    method: "tools/call",
    params: { name: "booksplice.claim", arguments: { pair: "x" } },
  };
  // No running search: a clear message for the model, never a hang.
  const offline = await handle(call, path);
  assert.match(offline.result.content[0].text, /not running this search/);
  const { server, rpc } = local("test-only");
  await once(server, "listening");
  const hub = createServer((conn) => {
    conn.on("data", (d) =>
      conn.write(JSON.stringify(rpc(JSON.parse(String(d)))) + "\n"),
    );
  });
  hub.listen(path);
  await once(hub, "listening");
  try {
    const forwarded = await handle(call, path);
    assert.equal(forwarded.id, 7);
    assert.match(forwarded.result.content[0].text, /expired or already used/);
    assert.equal(
      (await handle({ id: 2, method: "initialize" }, path)).result.serverInfo
        .version,
      "0.2.1",
    );
  } finally {
    hub.close();
    server.close();
  }
});
import { forward } from "./relay.mjs";
test("relay keeps UTF-8 intact across socket chunks", async () => {
  const path = join(mkdtempSync(join(tmpdir(), "bs-")), "u.sock");
  const text = "Глава «Пролог» — ".repeat(8000);
  const hub = createServer((conn) => {
    conn.once("data", () => {
      const data = Buffer.from(JSON.stringify({ text }) + "\n");
      // Split inside a multibyte character on purpose.
      conn.write(data.subarray(0, 8191));
      setTimeout(() => conn.end(data.subarray(8191)), 20);
    });
  });
  hub.listen(path);
  await once(hub, "listening");
  try {
    assert.equal(JSON.parse(await forward("{}", path)).text, text);
  } finally {
    hub.close();
  }
});
test("activity keeps a long chain alive", () => {
  let now = 0;
  const { rpc, client } = bridge(() => now);
  const request = {
    ...example,
    request: crypto.randomUUID(),
    revision: crypto.randomUUID(),
  };
  const job = client("start", {
    requests: [
      request,
      {
        ...request,
        batch: 2,
        chapters: [{ id: "c9-0", position: 3, seconds: 60 }],
      },
    ].map((q, i) => (i ? q : { ...q, chapters: q.chapters.slice(0, 2) })),
    rounds: 0,
  });
  const tool = (name, args) =>
    rpc({
      id: 1,
      method: "tools/call",
      params: { name: "booksplice." + name, arguments: args },
    }).result;
  now = 1700000;
  const text = tool("claim", { pair: job.pair }).content[0].text;
  now = 3400000;
  const ticket = text.match(/ticket ([a-f0-9]{64})/)[1];
  const r = tool("submit", {
    ticket,
    reply: JSON.stringify({
      ...reply,
      request: request.request,
      revision: request.revision,
      changes: [],
    }),
  });
  assert.ok(!r.isError, r.content[0].text);
  assert.equal(client("result", { ...job, from: 0 }).total, 1);
});
