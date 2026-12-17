import { chromium, webkit } from "playwright";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import assert from "node:assert/strict";
const server = createServer(async (req, res) => {
  let name =
    new URL(req.url, "http://localhost").pathname.slice(1) || "index.html";
  if (!/^[a-zA-Z0-9.-]+$/.test(name) || name.includes(".."))
    return res.writeHead(404).end();
  try {
    const data = await readFile(
      new URL("../docs/beta/" + name, import.meta.url),
    );
    res.setHeader(
      "Content-Type",
      {
        html: "text/html",
        js: "application/javascript",
        css: "text/css",
        wasm: "application/wasm",
        png: "image/png",
      }[name.split(".").at(-1)] || "text/plain",
    );
    res.end(data);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
try {
  for (const engine of [chromium, webkit]) {
    const b = await engine.launch(
      engine === chromium ? { channel: "chrome" } : {},
    );
    try {
      const p = await b.newPage({ viewport: { width: 390, height: 844 } });
      p.on("requestfailed", (r) =>
        console.log(
          new URL(r.url()).hostname,
          r.failure().errorText.slice(0, 120),
        ),
      );
      p.on("pageerror", (e) => console.log(e.message.slice(0, 160)));
      p.on("response", (r) => {
        if (
          r.url().startsWith("https:") &&
          new URL(r.url()).hostname !== "simarglok.github.io"
        )
          console.log(new URL(r.url()).hostname, r.status());
      });
      await p.goto(
        process.argv[2] || "http://127.0.0.1:" + server.address().port,
      );
      await p.fill("#title", "Words of Radiance");
      await p.fill("#author", "Brandon Sanderson");
      await p.click("#findCover");
      assert.equal(
        await p.inputValue("#coverQuery"),
        "Words of Radiance Brandon Sanderson",
      );
      await p.click("#coverForm button");
      const card = p
        .locator("#coverResults article")
        .filter({ hasText: "Words of Radiance · Brandon Sanderson" })
        .first();
      await card.waitFor({ timeout: 32000 });
      assert.ok(await p.isHidden("#preview"));
      await card.locator("button").click();
      await p.waitForFunction(
        () => document.querySelector("#preview").naturalWidth > 32,
      );
      assert.ok(await p.isVisible("#preview"));
      assert.ok(await p.isHidden("#coverSearch"));
      console.log(engine.name(), "PASS cover search, preview, apply");
    } finally {
      await b.close();
    }
  }
} finally {
  server.close();
}
