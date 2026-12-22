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
      const p = await b.newPage({
        serviceWorkers: process.argv.includes("--fixture") ? "block" : "allow",
        viewport: { width: 390, height: 844 },
      });
      if (process.argv.includes("--fixture")) {
        const errors = [];
        p.on("pageerror", (e) => errors.push(e.message));
        const rows = [
          ["eAudiobook", "eng", 1],
          ["Audio CD", "rus", 2],
          ["Paperback", "eng", 3],
          ["Hardcover", "rus", 4],
        ];
        await p.route("https://openlibrary.org/**", (r) =>
          r.fulfill({
            headers: { "access-control-allow-origin": "*" },
            json: r.request().url().includes("search.json")
              ? { docs: [{ key: "/works/OL1W", title: "Sample" }] }
              : {
                  entries: rows.map(([physical_format, l, id]) => ({
                    physical_format,
                    languages: [{ key: "/languages/" + l }],
                    title: "Sample " + id,
                    covers: [id],
                    publish_date: "2024",
                    publishers: ["Publisher " + id],
                  })),
                },
          }),
        );
        // Apple Books: one matching ebook among other books of the author.
        await p.route("https://itunes.apple.com/**", (r) =>
          r.fulfill({
            headers: { "access-control-allow-origin": "*" },
            json: {
              results: r.request().url().includes("media=ebook")
                ? ["Sample", "Another book"].map((trackName, i) => ({
                    trackId: 10 + i,
                    trackName,
                    artistName: "Some Author",
                    artworkUrl100:
                      "https://is1-ssl.mzstatic.com/a/" + i + ".jpg/100x100bb.jpg",
                  }))
                : [],
            },
          }),
        );
        await p.goto("http://127.0.0.1:" + server.address().port);
        const pictures = await p.evaluate(() =>
          [1, 2, 3, 4].map((i) => {
            const canvas = document.createElement("canvas");
            canvas.width = i === 2 ? 240 : 120;
            canvas.height = canvas.width * 1.5;
            const ctx = canvas.getContext("2d");
            ctx.fillStyle = i < 3 ? "#762734" : i === 3 ? "#387830" : "#283758";
            ctx.fillRect(0, 0, canvas.width, canvas.height);
            ctx.fillStyle = "#e6ba64";
            ctx.fillRect(0, 0, canvas.width, canvas.height / 3);
            return canvas.toDataURL("image/jpeg", 0.95).split(",")[1];
          }),
        );
        await p.route("https://covers.openlibrary.org/**", (r) =>
          r.fulfill({
            headers: { "access-control-allow-origin": "*" },
            contentType: "image/jpeg",
            body: Buffer.from(
              pictures[
                Number(
                  r
                    .request()
                    .url()
                    .match(/id\/(\d+)/)[1],
                ) - 1
              ],
              "base64",
            ),
          }),
        );
        const large = await p.evaluate(() => {
          const canvas = document.createElement("canvas");
          canvas.width = 700;
          canvas.height = 1000;
          const ctx = canvas.getContext("2d");
          ctx.fillStyle = "#e0d8f0";
          ctx.fillRect(0, 0, 700, 1000);
          return canvas.toDataURL("image/jpeg", 0.9).split(",")[1];
        });
        await p.route("https://is1-ssl.mzstatic.com/**", (r) => {
          assert.equal(new URL(r.request().url()).pathname, "/a/0.jpg/2000x2000bb.jpg");
          r.fulfill({
            headers: { "access-control-allow-origin": "*" },
            contentType: "image/jpeg",
            body: Buffer.from(large, "base64"),
          });
        });
        p.setDefaultTimeout(8000);
        await p.selectOption("#language", "ru");
        await p.fill("#title", "Sample");
        await p.click("#findCover");
        await p.click("#coverForm button");
        await p.waitForFunction(
          () =>
            document.querySelectorAll("#coverResults article").length === 4 &&
            document.querySelector("#coverStatus").textContent === "",
        );
        assert.match(
          await p.locator("#coverResults article").first().innerText(),
          /240 × 360/,
        );
        assert.equal(
          await p
            .locator("#coverResults")
            .evaluate(
              (el) =>
                getComputedStyle(el).gridTemplateColumns.split(" ").length,
            ),
          2,
        );
        assert.ok(
          await p
            .locator("#coverSearch")
            .evaluate((el) => el.scrollWidth <= el.clientWidth),
        );
        assert.match(
          await p.locator("#coverResults").innerText(),
          /Apple Books[\s\S]*700 × 1000/,
        );
        await p.selectOption("#coverFormat", "print");
        assert.equal(await p.locator("#coverResults article").count(), 2);
        await p.selectOption("#coverLanguage", "rus");
        assert.equal(await p.locator("#coverResults article").count(), 1);
        await p.selectOption("#coverFormat", "audio");
        assert.match(
          await p.locator("#coverResults article").innerText(),
          /Publisher 2/,
        );
        await p.locator("#coverResults button").first().click();
        await p.waitForSelector("#coverApply:enabled");
        assert.equal(await p.inputValue("#coverMode"), "blur");
        await p.selectOption("#coverMode", "crop");
        const top = async (v) =>
          p.evaluate((v) => {
            let s = document.querySelector("#coverOffset");
            s.value = v;
            s.dispatchEvent(new Event("input"));
            return document
              .querySelector("#coverCanvas")
              .getContext("2d")
              .getImageData(1, 1, 1, 1).data[0];
          }, v);
        assert.notEqual(await top(0), await top(100));
        await p.click("#coverApply");
        await p.waitForFunction(
          () =>
            document.querySelector("#preview").naturalWidth === 240 &&
            document.querySelector("#preview").naturalHeight === 240,
        );
        await p.setViewportSize({ width: 1150, height: 820 });
        await p.click("#findCover");
        await p.click("#coverForm button");
        await p.waitForSelector("#coverResults article");
        assert.equal(
          await p
            .locator("#coverResults")
            .evaluate(
              (el) =>
                getComputedStyle(el).gridTemplateColumns.split(" ").length,
            ),
          4,
        );
        assert.deepEqual(errors, []);
        console.log(
          engine.name(),
          "PASS resolution, filters, layouts and crop",
        );
        continue;
      }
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
      await p.waitForSelector("#coverFilters");
      await p.selectOption("#coverFormat", "audio");
      await p.selectOption("#coverLanguage", "eng");
      const card = p
        .locator("#coverResults article")
        .filter({ hasText: "Macmillan Audio" })
        .first();
      await card.waitFor({ timeout: 32000 });
      assert.ok(await p.isHidden("#preview"));
      assert.match(await card.innerText(), /2014/);
      await card.locator("button").click();
      await p.waitForSelector("#coverApply:enabled");
      assert.ok(await p.isHidden("#preview"));
      for (const value of ["original", "crop", "blur"]) {
        await p.selectOption("#coverMode", value);
        const [w, h] = await p
          .locator("#coverCanvas")
          .evaluate((c) => [c.width, c.height]);
        assert.ok(w >= 32 && h >= 32);
        if (value !== "original") assert.equal(w, h);
      }
      await p.click("#coverBack");
      assert.ok(await p.isHidden("#preview"));
      await card.locator("button").click();
      await p.click("#coverApply");
      await p.waitForFunction(
        () => document.querySelector("#preview").naturalWidth > 32,
      );
      assert.ok(await p.isVisible("#preview"));
      assert.ok(await p.isHidden("#coverSearch"));
      await p.click("#editCover");
      await p.click("#coverBack");
      assert.ok(await p.isVisible("#preview"));
      console.log(engine.name(), "PASS cover search, preview, apply");
    } finally {
      await b.close();
    }
  }
} finally {
  server.close();
}
