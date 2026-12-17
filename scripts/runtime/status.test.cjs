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
  assert.equal(
    (await status([], "0.1.6", async () => "0.1.6")).state,
    "unknown",
  );
});
test("mixed plugin processes cannot mask a stale desktop", async () => {
  assert.deepEqual(
    await status(rows("0.1.4", "0.1.6"), "0.1.6", async () => "0.1.6"),
    { state: "stale", version: "0.1.4" },
  );
});
test("only a responding server of the expected version is active", async () => {
  for (const [version, state] of [
    [null, "unknown"],
    ["0.1.4", "stale"],
    ["0.1.6", "active"],
  ]) {
    assert.equal(
      (await status(rows("0.1.6"), "0.1.6", async () => version)).state,
      state,
    );
  }
});
