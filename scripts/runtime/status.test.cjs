const test = require("node:test");
const assert = require("node:assert/strict");
const { endpoint, status } = require("./status.cjs");
const rows = (...versions) => [
  {
    commands: versions.map(
      (v) =>
        "node /user/.codex/plugins/cache/booksplice-local/booksplice/" +
        v +
        "/web/plugin/server.mjs booksplice@booksplice-local",
    ),
  },
];
test("stdio Desktop never refreshes an unrelated daemon", () => {
  assert.equal(endpoint("codex app-server"), undefined);
  assert.equal(endpoint("codex app-server --listen stdio://"), undefined);
});
test("helper alone cannot establish readiness", async () => {
  assert.equal((await status([], "0.2.0")).state, "unknown");
});
test("older chats keep plugin 0.1 while new chats use the relay", async () => {
  assert.deepEqual(await status(rows("0.1.6", "0.2.0"), "0.2.0"), {
    state: "active",
    version: "0.2.0",
  });
  assert.deepEqual(await status(rows("0.1.6"), "0.2.0"), {
    state: "stale",
    version: "0.1.6",
  });
});
test("any relay of the same protocol is active", async () => {
  for (const [version, state] of [
    ["0.1.11", "stale"],
    ["0.2.0", "active"],
    ["0.2.3", "active"],
    ["0.3.0", "stale"],
  ])
    assert.equal((await status(rows(version), "0.2.1")).state, state);
  const relay = [
    {
      commands: [
        "node C:\\Users\\a\\.codex\\plugins\\cache\\booksplice-local\\booksplice\\0.2.0\\web\\plugin\\relay.mjs booksplice@booksplice-local",
      ],
    },
  ];
  assert.deepEqual(await status(relay, "0.2.0"), {
    state: "active",
    version: "0.2.0",
  });
});
