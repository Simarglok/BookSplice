import test from "node:test";
import assert from "node:assert/strict";
import { date, olDescription, genres, olFound, search } from "./catalog.js";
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
  assert.match(asked[0], /title=Words\+of\+Radiance&author=Sanderson&lang=eng/);
  await search({ isbn: "978-0-7653-2636-2" }, fetcher);
  assert.match(asked[2], /q=isbn%3A978-0-7653-2636-2/);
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
