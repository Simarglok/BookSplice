import { chromium, webkit, devices } from "playwright";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
const tmp = fs.mkdtempSync("../target-web-");
for (const i of [1, 2])
  execFileSync("ffmpeg", [
    "-v",
    "error",
    "-f",
    "lavfi",
    "-i",
    "sine=duration=3",
    "-metadata",
    "title=Track " + i + " " + "Long chapter title ".repeat(8),
    "-metadata",
    "album=Story",
    "-metadata",
    "artist=Author",
    "-metadata",
    "album_artist=Reader",
    tmp + "/" + i + ".mp3",
  ]);
const s = http
  .createServer((q, r) => {
    const p = q.url === "/" ? "index.html" : path.basename(q.url.split("?")[0]);
    if (!fs.existsSync("../docs/" + p)) return r.writeHead(404).end();
    r.setHeader(
      "content-type",
      {
        js: "text/javascript",
        wasm: "application/wasm",
        html: "text/html",
        css: "text/css",
        webmanifest: "application/manifest+json",
        png: "image/png",
      }[p.split(".").at(-1)] || "text/plain",
    );
    fs.createReadStream("../docs/" + p).pipe(r);
  })
  .listen(0, "127.0.0.1");
const iphone = process.argv.includes("iphone");
const wk = iphone || process.argv.includes("wk");
let b = await (wk ? webkit : chromium).launchPersistentContext(
  "",
  iphone
    ? devices["iPhone 13"]
    : wk
      ? {}
      : { channel: "chrome", args: ["--disable-background-timer-throttling"] },
);
try {
  let p = await b.newPage({ viewport: { width: 1100, height: 800 } });
  p.on("console", (x) => console.log(x.text().slice(0, 220)));
  p.on("pageerror", (e) => console.log(e));
  const base =
    process.env.BOOKSPLICE_TEST_URL ||
    "http://127.0.0.1:" + s.address().port + "/";
  await p.goto(base);
  assert.equal(p.url(), base);

  p.setDefaultTimeout(14000);
  await p.evaluate(() => navigator.serviceWorker.ready.then(() => true));
  await p.locator("#language").selectOption("en");
  await p.locator("#language").selectOption("ru");
  await b.setOffline(true);
  await p.reload();
  await p.waitForSelector("#choose");
  for (const path of ["app/", "app/files.html", "app/index.html"]) {
    await p.goto(new URL(path, base).href);
    await p.waitForURL(base);
    await p.waitForSelector("#choose");
  }
  assert.equal(await p.locator("h1").innerText(), "Создать аудиокнигу");
  async function checkLayout(state) {
    const sizes = [
      [320, 568],
      [360, 800],
      [390, 844],
      [420, 915],
      [430, 932],
      [740, 390],
      [768, 1024],
      [820, 1180],
      [1024, 768],
      [1366, 768],
      [1920, 1080],
    ];
    for (const language of ["en", "ru"]) {
      await p.locator("#language").selectOption(language);
      for (const [width, height] of sizes) {
        await p.setViewportSize({ width, height });
        const errors = await p.evaluate(() => {
          const failures = [];
          for (const e of document.querySelectorAll(
            "html,.bar,#parts,.row,.details,#list,li,button,footer,#drop,.actions,.summary",
          )) {
            if (e.offsetWidth && e.scrollWidth > e.clientWidth + 1)
              failures.push([
                e.id || e.className || e.tagName,
                e.scrollWidth - e.clientWidth,
              ]);
          }
          const parts = document
            .querySelector("#parts")
            .getBoundingClientRect();
          const left = document
            .querySelector(".details")
            .getBoundingClientRect();
          if (
            innerWidth <= 740
              ? parts.bottom > left.top
              : left.right > parts.left
          )
            failures.push("overlap");
          if (
            document.querySelector(".summary").getBoundingClientRect().top <
            Math.max(parts.bottom, left.bottom)
          )
            failures.push("summary overlap");
          if (innerWidth <= 740)
            for (const button of document.querySelectorAll("li button")) {
              if (button.offsetWidth < 44 || button.offsetHeight < 44)
                failures.push("small touch target");
            }
          return failures;
        });
        if (
          process.env.SCREEN &&
          language === "ru" &&
          [320, 390, 768, 1366].includes(width)
        )
          await p.screenshot({
            path: "../target/layout-" + wk + "-" + width + "-" + state + ".png",
            fullPage: true,
          });
        assert.deepEqual(
          errors,
          [],
          [language, width, state, JSON.stringify(errors)].join(" "),
        );
      }
    }
    await p.setViewportSize({ width: 390, height: 844 });
  }
  await checkLayout("empty");

  async function pick(button, input, multiple) {
    const [picker] = await Promise.all([
      p.waitForEvent("filechooser"),
      p.locator(button).click(),
    ]);
    assert.equal(await picker.element().getAttribute("id"), input);
    assert.equal(picker.isMultiple(), multiple);
    return picker;
  }
  const files = await pick("#choose", "files", true);
  const accepted = (await files.element().getAttribute("accept")).split(",");
  // iOS WebKit treats the audio wildcard as a request for the video recorder.
  assert.ok(!accepted.includes("audio/*"));
  if (iphone) {
    assert.deepEqual(accepted, ["application/octet-stream"]);
  } else {
    for (const ext of [".mp3", ".m4a", ".m4b", ".flac", ".wav", ".ogg"]) {
      assert.ok(accepted.includes(ext));
    }
    assert.ok(
      accepted.every(
        (t) =>
          /^audio\/(mpeg|aac|x-m4a|flac|wav|ogg)$/.test(t) ||
          /^\.(mp3|m4a|m4b|aac|flac|wav|ogg|oga|opus|aif|aiff|caf)$/.test(t),
      ),
    );
  }
  await files.setFiles([tmp + "/1.mp3", tmp + "/2.mp3"]);
  await p.waitForSelector("#list li");
  console.log(
    await p.locator("#author").inputValue(),
    await p.locator("#narrator").inputValue(),
    await p.locator("#list li").count(),
  );
  const more = await pick("#add", "files", true);
  assert.equal(await more.element().getAttribute("accept"), accepted.join(","));
  await more.setFiles([]);
  const cover = await pick("#cover", "imageFile", false);
  assert.equal(
    await cover.element().getAttribute("accept"),
    "image/jpeg,image/png",
  );
  await cover.setFiles("../icon.png");
  await p.waitForSelector("#preview");
  await checkLayout("loaded");
  const first = p.locator("#list li").first();
  await first.locator("button").nth(1).click();
  assert.match(await first.innerText(), /Track 2/);
  await first.locator("button").nth(1).click();
  assert.match(await first.innerText(), /Track 1/);
  if (!wk)
    await p.evaluate(() => {
      window.showSaveFilePicker = async () =>
        (await navigator.storage.getDirectory()).getFileHandle("test.m4b", {
          create: true,
        });
    });
  await p.locator("#create").click();
  await p.waitForFunction(
    () =>
      document.querySelector("#busy").hidden &&
      !document.querySelector("#notice").hidden,
  );
  console.log(await p.locator("#notice").innerText());
  if (wk) {
    const dl = p.waitForEvent("download", { timeout: 10000 });
    await p.locator("#download").click();
    await (await dl).saveAs(tmp + "/result.m4b");
    const info = JSON.parse(
      execFileSync("ffprobe", [
        "-v",
        "error",
        "-of",
        "json",
        "-show_chapters",
        "-show_format",
        tmp + "/result.m4b",
      ]),
    );
    assert.equal(info.chapters.length, 2);
    assert.equal(info.format.tags.artist, "Author");
    assert.equal(info.format.tags.composer, "Reader");
    assert.equal(Number(info.format.duration), 6);
  } else
    assert.ok(
      (await p.evaluate(
        async () =>
          (
            await (
              await (
                await navigator.storage.getDirectory()
              ).getFileHandle("test.m4b")
            ).getFile()
          ).size,
      )) > 0,
    );
} finally {
  await b.close();
  s.close();
  fs.rmSync(tmp, { recursive: true, force: true });
}
