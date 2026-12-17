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
