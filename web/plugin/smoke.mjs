// Simulates the ChatGPT host and model only. Uses the actual PWA, panel and tool handlers.
import { chromium } from "playwright";
import { local } from "./server.mjs";
import { once } from "node:events";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
const { server, rpc } = local("test-only");
await once(server, "listening");
let browser;
try {
  browser = await chromium.launch({ channel: "chrome" });
  const p = await browser.newPage();
  // The catalog search runs when the metadata window opens. Keep it offline.
  await p.route(/musicbrainz\.org|api\.audnex\.us/, (r) =>
    r.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: '{"releases":[]}' }),
  );
  p.setDefaultTimeout(5000);
  const url = "http://127.0.0.1:" + server.address().port;
  await p.goto(url);
  await p.selectOption("#language", "en");
  const audio = execFileSync("ffmpeg", [
    "-v",
    "error",
    "-f",
    "lavfi",
    "-i",
    "sine=duration=3",
    "-metadata",
    "album=Fictional",
    "-f",
    "mp3",
    "-",
  ]);
  await p.setInputFiles(
    "#files",
    [1, 2, 3].map((i) => ({
      name: "private" + i + ".mp3",
      mimeType: "audio/mpeg",
      buffer: audio,
    })),
  );
  await p.click("#lookup");
  assert.ok(await p.isHidden("#copyRequest"));
  assert.ok(await p.isHidden("#response"));
  await p.click("#startPlugin");
  await p.waitForSelector("#openPlugin");
  const direct = new URL(await p.getAttribute("#openPlugin", "href"));
  assert.equal(direct.host + direct.pathname, "threads/new");
  assert.ok(
    !direct.href.includes("Fictional") && !direct.href.includes("private1"),
  );
  const link = await p.getAttribute("#panelFallback", "href");
  assert.match(
    link,
    /^codex:\/\/plugins\/test-only\/app\/booksplice\.draft\?path=%2Fsearch%2F[a-f0-9]{64}$/,
  );
  const path = new URL(link).searchParams.get("path");
  assert.ok(
    direct.searchParams.get("prompt").includes("pair=" + path.slice(8)),
  );
  const host = await browser.newPage();
  const tool = (name, args) =>
    rpc({ id: 1, method: "tools/call", params: { name, arguments: args } })
      .result;
  assert.equal(tool("booksplice.draft", {}).content[0].text, "BookSplice");
  const uri = rpc({ id: 2, method: "tools/list" }).result.tools[0]._meta.ui
    .resourceUri;
  assert.match(uri, /^ui:\/\/booksplice\/draft-[a-f0-9]{16}$/);
  const html = rpc({ id: 3, method: "resources/read", params: { uri } }).result
    .contents[0].text;
  let rejected = false;
  const messages = [];
  await host.exposeFunction("fixture", ({ method, params }) => {
    if (method === "ui/initialize")
      return {
        hostCapabilities: {
          experimental: { "openai/message": {} },
          message: { text: {} },
        },
        hostContext: { "openai/deepLink": { url: path } },
      };
    if (method === "tools/call") return tool(params.name, params.arguments);
    if (method === "ui/message") {
      if (process.argv.includes("retry") && !rejected) {
        rejected = true;
        return { isError: true };
      }
      messages.push(params);
      return {};
    }
  });
  await host.evaluate((html) => {
    window.addEventListener("message", async (e) => {
      if (e.data.method === "ui/notifications/initialized") {
        // postMessage preserves undefined properties. Check before serialization.
        window.initializedKeys = Object.keys(e.data).sort();
        return;
      }
      if (e.data.id === undefined) return;
      const result = await window.fixture(e.data);
      e.source.postMessage({ jsonrpc: "2.0", id: e.data.id, result }, "*");
    });
    const panel = document.createElement("iframe");
    panel.srcdoc = html;
    document.body.append(panel);
  }, html);
  const frame = host.frameLocator("iframe");
  await host.waitForFunction(() => window.initializedKeys !== undefined, null, {
    timeout: 5000,
  });
  assert.deepEqual(await host.evaluate(() => window.initializedKeys), [
    "jsonrpc",
    "method",
    "params",
  ]);
  if (process.argv.includes("retry")) {
    await frame
      .getByRole("button", { name: "Open draft" })
      .click({ timeout: 5000 });
  }
  await frame
    .getByText("Press Send in the new chat", { exact: false })
    .waitFor({ timeout: 5000 });
  await host.evaluate((path) => {
    const f = document.querySelector("iframe").contentWindow;
    f.postMessage(
      {
        jsonrpc: "2.0",
        method: "openai/notifications/navigate",
        params: { url: path },
      },
      "*",
    );
  }, path);
  assert.equal(messages.length, 1);
  const [draft] = messages;
  assert.deepEqual(draft._meta["openai/message"], {
    target: "new",
    send: false,
  });
  assert.equal(draft.role, "user");
  assert.equal(draft.content.length, 1);
  assert.deepEqual(Object.keys(draft.content[0]).sort(), ["text", "type"]);
  assert.equal(draft.content[0].type, "text");
  assert.ok(await frame.locator("#go").isDisabled());
  const msg = draft.content[0].text;
  assert.ok(!msg.includes("private1") && !msg.includes(path.slice(8)));
  const { request, revision, batch, count } = JSON.parse(
    msg.split("\n").at(-1),
  );
  assert.equal(count, 3);
  const ticket = msg.match(/ticket ([a-f0-9]{64})/)[1];
  const reply = JSON.stringify({
    v: 1,
    request,
    revision,
    batch,
    count,
    changes: [
      {
        id: "narrator",
        source: "https://example.org/cast",
        value: "Example reader",
        reason: "Synthetic test",
      },
    ],
  });
  assert.ok(!tool("booksplice.submit", { ticket, reply }).isError);
  await p.bringToFront();
  await p.waitForSelector("#changes article");
  assert.equal(await p.inputValue("#narrator"), "");
  await p.check("#changes input[type=checkbox]");
  await p.click("#applyChanges");
  assert.equal(await p.inputValue("#narrator"), "Example reader");
  console.log(
    "PASS: simulated host, one unsent draft, three chapters, no clipboard, review before apply",
  );
} finally {
  await browser?.close();
  server.close();
}
