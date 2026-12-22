import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { date, olDescription, genres, olFound, flMatches, flFound, search, titleRank } from "./catalog.js";
import { offer, betterCover } from "./ebook.js";

test("dates, descriptions and genres follow the desktop rules", () => {
  assert.equal(date("2014"), "2014");
  assert.equal(date("March 4, 2014"), "2014-03-04");
  assert.equal(date("Mar 2014"), "2014-03");
  assert.equal(date("1940-01-01"), "1940");
  assert.equal(date("unknown"), "");
  assert.equal(
    olDescription({ value: "Text with [a link](https://x.y) here.\r\n\r\nMore.\r\n\r\n----------\r\nAlso in: x" }),
    "Text with a link here.\n\nMore.",
  );
  assert.deepEqual(genres(["Fiction", "fiction", "nyt:x=1", "Wars -- Fiction", "Fiction, fantasy, epic", "Fantasy"]), [
    "Fiction",
    "Fantasy",
  ]);
});

const doc = {
  author_name: ["Brandon Sanderson"],
  key: "/works/OL16813053W",
  title: "Words of Radiance",
  subject: ["Fiction", "nyt:x", "Magic"],
  editions: {
    docs: [
      {
        key: "/books/OL25438720M",
        title: "Words of Radiance",
        language: ["eng"],
        publisher: ["Tor Fantasy"],
        publish_date: ["March 4, 2014"],
        isbn: ["0765326361", "9780765326362"],
      },
    ],
  },
};

test("reads an Open Library result and its work description", async () => {
  const f = olFound(doc);
  assert.equal(f.link, "https://openlibrary.org/books/OL25438720M");
  assert.equal(f.cover, "");
  assert.equal(
    olFound({ ...doc, cover_i: 14658334 }).cover,
    "https://covers.openlibrary.org/b/id/14658334-L.jpg?default=false",
  );
  assert.deepEqual(f.meta, {
    title: "Words of Radiance",
    authors: ["Brandon Sanderson"],
    series: "",
    series_index: "",
    language: "en",
    publisher: "Tor Fantasy",
    date: "2014-03-04",
    isbn: "9780765326362",
    subjects: ["Fiction", "Magic"],
    description: "",
  });
  const asked = [];
  const fetcher = async (u) => {
    asked.push(String(u));
    const body = String(u).includes("/works/") ? { description: "Sequel." } : { docs: [doc] };
    return { ok: true, json: async () => body };
  };
  // A broken ISBN is not used: the title is searched.
  const found = await search({ title: "Words of Radiance", author: "Sanderson", isbn: "978-0-7653-2636-0", language: "en" }, fetcher);
  assert.equal(found[0].meta.description, "Sequel.");
  assert.ok(asked.some((u) => /title=Words\+of\+Radiance&author=Sanderson&lang=eng/.test(u)));
  await search({ isbn: "978-0-7653-2636-2" }, fetcher);
  assert.ok(asked.some((u) => /q=isbn%3A978-0-7653-2636-2/.test(u)));
  await assert.rejects(search({ title: "x" }, async () => ({ ok: false, status: 503 })));
});

test("offers empty fields first and leaves the user's text unticked", () => {
  const form = {
    title: "Words of radiance",
    authors: "Brandon Sanderson",
    series: "",
    series_index: "",
    language: "",
    publisher: "Tor",
    date: "",
    isbn: "978-0-7653-2636-0",
    subjects: "",
    description: "",
  };
  const found = { ...olFound(doc).meta, series: "The Stormlight Archive", authors: ["Brandon  Sanderson"] };
  assert.deepEqual(
    offer(form, found).map((t) => [t.k, t.value, t.tick]),
    [
      ["series", "The Stormlight Archive", true],
      ["language", "en", true],
      ["date", "2014-03-04", true],
      ["isbn", "9780765326362", true],
      ["subjects", "Fiction, Magic", true],
      ["title", "Words of Radiance", false],
      ["publisher", "Tor Fantasy", false],
    ],
  );
  assert.equal(offer({ ...form, isbn: "978-0-7653-2636-2" }, found).find((t) => t.k === "isbn"), undefined);
});

test("a catalog cover is ticked when the book has none or a small one", () => {
  assert.equal(betterCover(null, [300, 450]), true);
  assert.equal(betterCover([200, 300], [1000, 1500]), true);
  assert.equal(betterCover([800, 1200], [1000, 1500]), false);
  assert.equal(betterCover([200, 300], [100, 150]), false);
});

const sample = JSON.parse(readFileSync(new URL("./fantlab.sample.json", import.meta.url)));
test("reads a FantLab work with its series and edition", async () => {
  const q = { title: "Слова  сияния", author: "Брэндон Сандерсон" };
  assert.deepEqual(flMatches(sample.search, q).map((w) => w.work_id), [370916]);
  assert.deepEqual(flFound(sample.work, sample.series, q).meta, {
    title: "Слова сияния",
    authors: ["Брендон Сандерсон"],
    series: "Архив Буресвета",
    series_index: "2",
    language: "ru",
    publisher: "Азбука",
    date: "2017",
    isbn: "9785389135628",
    subjects: ["Фэнтези", "Эпическое фэнтези"],
    description: "Каладин [жив].\n\nШаллан едет.",
  });
  // Another ISBN: the edition is unknown, so nothing of it is taken.
  assert.equal(flFound(sample.work, sample.series, { ...q, isbn: "978-5-389-09942-5" }).meta.date, "");
  // A Russian book asks FantLab too; one catalog that is down is not an error.
  const asked = [];
  const fetcher = async (u) => {
    asked.push(String(u));
    if (String(u).includes("openlibrary")) return { ok: false, status: 503 };
    const body = String(u).includes("search") ? sample.search : String(u).includes("224234") ? sample.series : sample.work;
    return { ok: true, json: async () => body };
  };
  const found = await search(q, fetcher);
  assert.deepEqual(found.map((f) => [f.source, f.meta.series_index]), [["FantLab", "2"]]);
  asked.length = 0;
  await assert.rejects(search({ title: "Words of Radiance", language: "en" }, fetcher));
  assert.ok(!asked.some((u) => u.includes("fantlab")));
});

test("takes the series from Wikidata for the same book only", async () => {
  assert.equal(titleRank("Edgedancer", "Edgedancer (eBook)"), 0);
  assert.equal(titleRank("Mistborn: The Final Empire", "The Final Empire"), 1);
  assert.equal(titleRank("Dune", "Dune: The Machine Crusade"), -1);
  const ref = (id, n) => ({
    mainsnak: { datavalue: { value: { id } } },
    ...(n && { qualifiers: { P1545: [{ datavalue: { value: n } }] } }),
  });
  const label = (value) => ({ labels: { en: { value } } });
  let down = false;
  const fetcher = async (u) => {
    u = new URL(u);
    const get = (k) => u.searchParams.get(k);
    let body;
    if (u.hostname === "openlibrary.org") {
      if (down) return { ok: false, status: 503 };
      body = u.pathname.startsWith("/works/") ? {} : { docs: [doc, { ...doc, title: "Notes", editions: {} }] };
    } else if (get("action") === "query") {
      assert.match(get("gsrsearch"), /^inlabel:"Words of Radiance" haswbstatement:P50/);
      const page = (index, value, claims) => ({
        index,
        revisions: [{ slots: { main: { content: JSON.stringify({ labels: { en: { value } }, aliases: [], claims }) } } }],
      });
      body = { query: { pages: [
        page(2, "Words of Radiance", { P50: [ref("Q5")], P179: [ref("Q6"), ref("Q7", "2")] }),
        page(1, "Words of Radiance, a song", { P50: [ref("Q5")], P179: [ref("Q6", "9")] }),
      ] } };
    } else body = { entities: { Q5: label("Brandon Sanderson"), Q6: label("The Cosmere"), Q7: label("The Stormlight Archive") } };
    return { ok: true, json: async () => body };
  };
  const q = { title: "Words of Radiance", author: "Brandon Sanderson", language: "en-US" };
  const got = async (q) => (await search(q, fetcher)).map((f) => [f.source, f.meta.series, f.meta.series_index]);
  assert.deepEqual(await got(q), [
    ["Open Library + Wikidata", "The Stormlight Archive", "2"],
    ["Open Library", "", ""],
  ]);
  assert.deepEqual(await got({ ...q, author: "Other Writer" }), [["Open Library", "", ""], ["Open Library", "", ""]]);
  down = true;
  assert.deepEqual(await got(q), [["Wikidata", "The Stormlight Archive", "2"]]);
});
