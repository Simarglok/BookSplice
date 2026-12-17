import { chromium, webkit } from "playwright";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import http from "node:http";
import assert from "node:assert/strict";
const digest = (b) => createHash("sha256").update(b).digest("hex");
const read = (f) => readFileSync(new URL("../docs/" + f, import.meta.url));
const next = "abcdef0123456789";
const changed = new Set();
const server = http.createServer((req, res) => {
  let file = new URL(req.url, "http://localhost").pathname.slice(1);
  if (file.endsWith("/") || !file) file += "index.html";
  if (!/^(beta\/)?[a-zA-Z0-9.-]+$/.test(file) || file.includes(".."))
    return res.writeHead(404).end();
  const prefix = file.startsWith("beta/") ? "beta/" : "";
  let bytes;
  try {
    bytes = read(file);
  } catch {
    return res.writeHead(404).end();
  }
  if (
    changed.has(prefix) &&
    ["sw.js", "index.html"].includes(file.slice(prefix.length))
  ) {
    const html = read(prefix + "index.html").toString();
    const old = html.match(/data-build="(.*?)"/)[1];
    bytes = bytes
      .toString()
      .replaceAll(old, next)
      .replace(digest(html), digest(html.replace(old, next)));
  }
  res.setHeader("Cache-Control", "no-store");
  res.setHeader(
    "Content-Type",
    {
      html: "text/html",
      js: "application/javascript",
      css: "text/css",
      wasm: "application/wasm",
      png: "image/png",
    }[file.split(".").at(-1)] || "text/plain",
  );
  res.end(bytes);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
try {
  for (const engine of [chromium, webkit]) {
    changed.clear();
    const browser = await engine.launch(
      engine === chromium ? { channel: "chrome" } : {},
    );
    try {
      const ctx = await browser.newContext({
        viewport: { width: 390, height: 844 },
        locale: "en-US",
      });
      const [stable, beta] = await Promise.all([ctx.newPage(), ctx.newPage()]);
      for (const p of [stable, beta]) {
        p.setDefaultTimeout(15000);
        p.on("dialog", (d) => d.accept());
        await p.goto(
          "http://127.0.0.1:" +
            server.address().port +
            "/" +
            (p === beta ? "beta/" : ""),
        );
        await p.waitForFunction(
          () =>
            navigator.serviceWorker.controller?.scriptURL ===
              new URL("sw.js", location.href).href &&
            !document.querySelector("#updateApp").disabled,
        );
      }
      const updated = (p) =>
        p.waitForFunction(
          (id) => document.documentElement.dataset.build === id,
          next,
        );
      changed.add("");
      await stable.click("#updateApp");
      await updated(stable);
      assert.notEqual(await beta.getAttribute("html", "data-build"), next);
      console.log(engine.name(), "idle update passed");
      await beta.fill("#title", "Keep");
      changed.add("beta/");
      await beta.evaluate(() => dispatchEvent(new Event("online")));
      await beta.waitForFunction(() =>
        document
          .querySelector("#updateStatus")
          .textContent.includes("Update ready"),
      );
      assert.equal(await beta.inputValue("#title"), "Keep");
      await beta.click("#reset");
      await updated(beta);
      console.log(engine.name(), "deferred update passed");
      const buffer = execFileSync("ffmpeg", [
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
      await beta.setInputFiles("#files", {
        name: "private1.mp3",
        mimeType: "audio/mpeg",
        buffer,
      });
      await beta.click("#lookup");
      const request = async () => {
        await beta.waitForSelector("#sendToChat");
        const url = new URL(await beta.getAttribute("#sendToChat", "href"));
        assert.equal(url.origin, "https://chatgpt.com");
        assert.equal(
          url.searchParams.get("q"),
          await beta.inputValue("#request"),
        );
        assert.ok(!url.searchParams.get("q").includes("private1.mp3"));
        return url.href;
      };
      const before = await request();
      await beta.click("#send-time");
      assert.ok(before !== (await request()));
      assert.equal(
        await beta.getAttribute("#openChatApp", "href"),
        "https://chatgpt.com/open-app",
      );
      console.log(engine.name(), "links passed");
    } finally {
      await browser.close();
    }
  }
} finally {
  server.close();
}
