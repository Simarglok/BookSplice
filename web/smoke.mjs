import { chromium, webkit, devices } from "playwright";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
fs.mkdirSync("../target", { recursive: true });
const tmp = fs.mkdtempSync("../target/web-");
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
// The catalog search runs when the metadata window opens. Keep it offline.
await b.route(/musicbrainz\.org|api\.audnex\.us/, (r) =>
  r.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: '{"releases":[]}' }),
);
try {
  let p = await b.newPage({ viewport: { width: 1100, height: 800 } });
  // The metadata dialog shows one step at a time. Open a step like a user would.
  const openStep = async (id) => {
    if (!(await p.locator("#" + id).evaluate((e) => e.open)))
      await p.click("#" + id + " > summary");
  };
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
  assert.equal(await p.locator("#audioView h1").innerText(), "Создать аудиокнигу");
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
          /^\.(mp3|m4a|m4b|aac|flac|wav|ogg|oga|opus|aif|aiff|caf|m4p|aax|aaxc)$/.test(t),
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
  await p.evaluate(() =>
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: async () => {
          throw Error();
        },
      },
    }),
  );
  await p.click("#lookup");
  await p.waitForSelector("#exchange");
  const opened = () =>
    p.evaluate(() => [...document.querySelectorAll("#exchange .step")].filter((e) => e.open).map((e) => e.id));
  assert.deepEqual(await opened(), ["stepRequest"]);
  // The catalog search runs first; ChatGPT is offered when it finds nothing.
  // WebKit under Playwright fails the routed cross-origin fetch, which reads
  // as a busy MusicBrainz after the retries.
  await p.waitForFunction(() =>
    /нет издания|no edition|перегружен|is busy/i.test(document.querySelector("#feedback").textContent),
    null,
    { timeout: 40000 },
  );
  // Audible blocks title searches from web pages: the user pastes a link.
  assert.match(await p.getAttribute("#audibleSearch", "href"), /^https:\/\/www\.audible\.com\/search\?keywords=/);
  await p.fill("#asinInput", "not a link");
  await p.click("#asinFind");
  assert.equal(await p.evaluate(() => document.querySelector("#asinInput").validity.valid), false);
  assert.equal((await p.innerText("#lookup")).trim(), "Найти метаданные");
  assert.equal(await p.locator("#splitBatch").count(), 0);
  assert.equal(await p.getAttribute("#sendToChat", "class"), "primary");
  assert.match(await p.getAttribute("#sendToChat", "href"), /^https:\/\/chatgpt\.com\//);
  assert.equal(await p.locator("#saveRequest, #openChatApp").count(), 0);
  if (process.env.SCREEN)
    await p.screenshot({ path: "../target/request-" + (wk ? "wk" : "cr") + ".png" });
  await p.click("#copyRequest");
  assert.match(await p.innerText("#feedback"), /вручную/);
  await p.click("#requestSettings > summary");
  await p.check("#send-restore");
  const req = JSON.parse((await p.inputValue("#request")).split("\n").pop());
  assert.equal(req.count, 2);
  await p.reload();
  await p.setInputFiles("#files", [tmp + "/1.mp3", tmp + "/2.mp3"]);
  await p.waitForSelector("#list li");
  p.once("dialog", (d) => d.accept());
  await p.click("#lookup");
  await p.waitForSelector("#exchange");
  assert.equal(
    JSON.parse(
      (await p.inputValue("#request")).split(String.fromCharCode(10)).pop(),
    ).request,
    req.request,
  );
  await p.click("#closeExchange");
  await p.setInputFiles("#imageFile", "../icon.png");
  await p.waitForSelector("#preview");
  await p.click("#lookup");
  await p.waitForSelector("#exchange");
  assert.ok(!JSON.stringify(req).includes(".mp3"));
  await openStep("stepReply");
  await p.fill("#response", "{");
  await p.click("#readResponse");
  assert.match(await p.innerText("#feedback"), /JSON/);
  const { v, request, revision, batch, count } = req;
  const change = {
    source: "https://example.org/story",
    reason: "Synthetic test",
  };
  const same = {
    v,
    request,
    revision,
    batch,
    count: 0,
    changes: { ...change, id: "title", value: await p.inputValue("#title") },
  };
  await openStep("stepReply");
  await p.fill("#response", JSON.stringify(same).replace(/"([^"]*)"/g, "“$1”"));
  await p.click("#readResponse");
  assert.match(await p.innerText("#feedback"), /Исправлен формат JSON/);
  assert.match(await p.innerText("#feedback"), /Применять нечего/);
  assert.equal(
    await p.locator('#feedback [data-state="success"] a').count(),
    1,
  );
  assert.match(
    await p.innerText('#feedback [data-state="warning"]'),
    /неизвестно/,
  );
  assert.equal(await p.locator("#changes article").count(), 0);
  assert.ok(await p.isDisabled("#applyChanges"));
  await openStep("stepReply");
  await p.fill("#response",
    JSON.stringify({
      ...same,
      changes: [
        {
          ...change,
          id: "author",
          source: "javascript:bad",
          value: "Rejected",
        },
        { ...change, id: "narrator", value: "Sample Reader" },
      ],
    })
      .replace('"changes":[', "“changes”:")
      .replace("]}", "}"),
  );
  await p.click("#readResponse");
  assert.match(await p.innerText("#feedback"), /Исправлен формат JSON/);
  assert.equal(await p.locator("#changes article").count(), 1);
  assert.match(await p.innerText("#feedback"), /HTTPS/);
  assert.ok(await p.isDisabled("#applyChanges"));
  await openStep("stepReply");
  await p.fill("#response",
    JSON.stringify({ ...same, request: "earlier", revision: "earlier" }),
  );
  await p.click("#readResponse");
  assert.match(await p.innerText("#feedback"), /другого запроса/);
  p.once("dialog", (d) => d.accept());
  await p.click("#feedback button");
  assert.match(await p.innerText("#feedback"), /Применять нечего/);
  await openStep("stepReply");
  await p.fill("#response", JSON.stringify({ ...same, asin: "B00HWF0MHW" }));
  await p.click("#readResponse");
  // An ASIN in the reply starts the Audible lookup at once.
  await p.waitForFunction(() => !document.querySelector("#audible")?.disabled, null, { timeout: 60000 });
  assert.match(await p.innerText("#audible"), /Audible.*B00HWF0MHW/);
  assert.match(await p.innerText("#feedback"), /нет данных по ASIN B00HWF0MHW/);
  await openStep("stepReply");
  await p.fill("#response", JSON.stringify({ ...same, batch: 2 }));
  await p.click("#readResponse");
  assert.match(await p.innerText("#feedback"), /часть 1/);
  assert.equal(await p.getAttribute("#feedback", "data-state"), "error");
  assert.equal(await p.locator("#changes article").count(), 0);
  const reply = JSON.stringify({
    v,
    request,
    revision,
    batch,
    count,
    changes: [
      { ...change, id: "author", value: "Rejected" },
      { ...change, id: "narrator", value: "New Reader" },
      { ...change, id: "c1-0", position: 2, duration: 3, value: "Finale" },
    ],
  });
  for (let i = 0; i < 2; i++) {
    if (i) {
      await p.click("#lookup");
      await p.waitForSelector("#exchange");
    }
    if (i) {
      await openStep("stepReply");
      await p.setInputFiles("#responseFile", {
        name: "reply.json",
        mimeType: "application/json",
        buffer: Buffer.from(reply),
      });
      await p.waitForSelector("#changes article");
    } else {
      const order = JSON.parse(reply);
      order.count = 0;
      delete order.changes[2].duration;
      order.changes[2].basis = "order";
      await openStep("stepReply");
      await p.fill("#response", JSON.stringify(order));
      await p.click("#readResponse");
    }
    for (const width of [320, 1920]) {
      await p.setViewportSize({ width, height: 800 });
      assert.ok(
        await p
          .locator("#exchange")
          .evaluate((e) => e.scrollWidth <= e.clientWidth + 1),
      );
    }
    await p.setViewportSize({ width: 390, height: 844 });
    if (process.env.SCREEN)
      for (const [k, top] of [["top", 0], ["review", 1e6]]) {
        await p.locator("#exchange").evaluate((e, y) => (e.scrollTop = y), top);
        await p.screenshot({ path: "../target/exchange-" + (wk ? "wk" : "cr") + "-" + i + "-" + k + ".png" });
      }
    const boxes = p.locator("#changes input[type=checkbox]");
    assert.deepEqual(await opened(), ["stepReview"]);
    assert.equal(await boxes.count(), 3);
    assert.equal(await boxes.nth(2).isChecked(), false);
    assert.ok(await p.isDisabled("#applyChanges"));
    assert.match(
      await p.locator("#changes article strong").last().innerText(),
      i ? /длительность совпадают/ : /По порядку/,
    );
    await boxes.nth(1).check();
    await boxes.nth(2).check();
    await p.click("#applyChanges");
    assert.equal(await p.inputValue("#narrator"), "New Reader");
    // The parts list previews renamed chapter titles.
    assert.match(await p.locator("#list > li").nth(1).locator("small").innerText(), /1 (renamed|переименовано)/);
    const titles = p.locator("#list > li").nth(1).locator(".titles");
    if (!(await titles.evaluate((d) => d.open))) await titles.locator("summary").click();
    assert.equal(await p.locator("#list .titles .renamed").first().innerText(), "Finale");
    if (process.env.SCREEN) await p.screenshot({ path: "../target/titles-" + (wk ? "wk" : "cr") + "-" + i + ".png" });
    if (!i) {
      await p.click("#lookup");
      await p.waitForSelector("#exchange");
      await p.click("#undoChanges");
      assert.equal(await p.inputValue("#narrator"), "Reader");
    }
  }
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
    assert.equal(Number(info.chapters[1].start_time), 3);
    assert.equal(info.format.tags.title, "Story");
    assert.equal(info.chapters[1].tags.title, "Finale");
    assert.equal(info.format.tags.artist, "Author");
    assert.equal(info.format.tags.composer, "New Reader");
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
  // Simulate a long book without reading any local library files.
  await p.reload();
  const parts = Array.from({ length: 257 }, (_, i) => ({
    name: String(i).padStart(2, "0") + ".mp3",
    mimeType: "audio/mpeg",
    buffer: fs.readFileSync(tmp + "/1.mp3"),
  }));
  await p.setInputFiles("#files", parts);
  await p.waitForSelector("#list li");
  await p.click("#lookup");
  await p.waitForSelector("#exchange");
  const getRequest = async () =>
    JSON.parse(
      (await p.inputValue("#request")).split(String.fromCharCode(10)).pop(),
    );
  const firstBatch = await getRequest();
  assert.equal(firstBatch.last, 256);
  {
    const { v, request: requestId, revision: rev, batch, count } = firstBatch;
    const raw = JSON.stringify({
      v,
      request: requestId,
      revision: rev,
      batch,
      count,
      trackSource: "https://example.org/toc",
      trackReason: "Table",
      changes: firstBatch.seconds.map((d, i) =>
        i === 0
          ? [1, "Candidate", null, "Order"]
          : [i + 1, "Track " + (i + 1), i === 1 ? d + 100 : d],
      ),
    });
    await openStep("stepReply");
    await p.fill("#response", raw);
    await p.click("#readResponse");
    await p.click("#matching");
    assert.equal(await p.locator("#changes input:checked").count(), 254);
    await p.click("#allEdits");
    assert.equal(await p.locator("#changes input:checked").count(), 255);
    await p.click("#none");
    assert.ok(await p.isDisabled("#applyChanges"));
    await p.click("#matching");
    await p.click("#applyChanges");
  }
  const last = await getRequest();
  assert.equal(last.first, 257);
  assert.equal(last.last, 257);
  assert.match(await p.innerText("#accepted"), /254/);
  assert.equal(last.request, firstBatch.request);
  // Follow-up lists the open positions with global numbers.
  assert.match(await p.innerText("#gaps"), /\(3\)/);
  await p.click("#gaps");
  const followUp = await getRequest();
  assert.deepEqual(followUp.positions, [1, 2, 257]);
  assert.notEqual(followUp.request, last.request);
  assert.ok(await p.isVisible("#copyContinue"));
  await openStep("stepReply");
  assert.ok(await p.isVisible("#pasteResponse"));
  // A cut-off reply halves the part. Replies to the previous layout fail closed.
  await openStep("stepReply");
  await p.fill("#response",
    JSON.stringify({
      changes: [[257, "Finale", 1]],
      ...followUp,
      count: 257,
    }).slice(0, -40),
  );
  await p.click("#readResponse");
  assert.match(await p.innerText("#feedback"), /split|раздел/i);
  const half = await getRequest();
  assert.deepEqual(half.positions ?? [half.first, half.last], [1, 2]);
  assert.match(await p.innerText("#batch"), /^1 \/ 2/);
  const current = await getRequest();
  await p.click("#closeExchange");
  await p.fill("#author", "Local correction");
  await p.click("#lookup");
  await p.waitForSelector("#exchange");
  const conflict = JSON.stringify({
    v: 1,
    request: current.request,
    revision: current.revision,
    batch: current.batch,
    count: 257,
    changes: [{ ...change, id: "author", value: "Other" }],
  });
  await openStep("stepReply");
  await p.fill("#response", conflict);
  await p.click("#readResponse");
  assert.ok(await p.locator("#changes input[type=checkbox]").isDisabled());
  await p.click("#closeExchange");
  await p.locator("#list li").first().locator("button").nth(1).click();
  await p.click("#lookup");
  await p.waitForSelector("#exchange");
  await openStep("stepReply");
  await p.fill("#response", conflict);
  await p.click("#readResponse");
  assert.match(await p.innerText("#feedback"), /JSON/);
  assert.equal(await p.inputValue("#author"), "Local correction");
} finally {
  await b.close();
  s.close();
  fs.rmSync(tmp, { recursive: true, force: true });
}
