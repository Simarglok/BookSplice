import { chromium } from "playwright";
import { local } from "./plugin/server.mjs";
import { once } from "node:events";
import assert from "node:assert/strict";
const { server } = local("test-only");
await once(server, "listening");
const b = await chromium.launch({ channel: "chrome" });
try {
  const p = await b.newPage({ viewport: { width: 390, height: 844 } });
  p.on("pageerror", (e) => console.log(e.message));
  p.on("requestfailed", (r) => console.log(r.failure().errorText));
  await p.goto("http://127.0.0.1:" + server.address().port);
  await p.fill("#title", "The Hobbit");
  await p.fill("#author", "Tolkien");
  await p.click("#findCover");
  assert.equal(await p.inputValue("#coverQuery"), "The Hobbit Tolkien");
  await p.click("#coverForm button");
  await p.waitForSelector("#coverResults button", { timeout: 24000 });
  assert.ok(await p.isHidden("#preview"));
  await p.locator("#coverResults button").first().click();
  assert.ok(await p.isVisible("#preview"));
  assert.ok(await p.isHidden("#coverSearch"));
  console.log("PASS live cover search, preview, apply at 390px");
} finally {
  await b.close();
  server.close();
}
