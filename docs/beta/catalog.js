// Book details from catalogs for the Ebooks tab: Open Library and, for Russian
// books, FantLab; the series of other books comes from Wikidata. The desktop app also asks LitRes and Audible
// (src/catalog.rs); they send no CORS headers, so a web page cannot. The rules follow src/catalog.rs.

const tidy = (s) => String(s ?? "").replace(/\s+/g, " ").trim();
const strs = (v) => (Array.isArray(v) ? v.map(tidy).filter(Boolean) : []);
const LANGS = {
  eng: "en", rus: "ru", ger: "de", fre: "fr", spa: "es", ita: "it", por: "pt",
  ukr: "uk", pol: "pl", chi: "zh", jpn: "ja", dut: "nl", kor: "ko",
};
const CODES = Object.fromEntries(Object.entries(LANGS).map(([k, v]) => [v, k]));
export const language = (c) => LANGS[c] || c || "";
const MONTHS = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/** A publication date as EPUB writes it; "1940-01-01" means just the year. */
export function date(s) {
  s = tidy(s);
  const iso = /^(\d{4})-(\d{2})-(\d{2})/.exec(s);
  if (iso) return iso[0].endsWith("-01-01") ? iso[1] : iso[0];
  const words = s.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  const year = words.find((w) => /^\d{4}$/.test(w));
  if (!year) return "";
  const m = words.findIndex((w) => MONTHS.some((x) => w.startsWith(x)));
  const month = m < 0 ? -1 : MONTHS.findIndex((x) => words[m].startsWith(x));
  const day = words.find((w) => /^\d{1,2}$/.test(w) && +w >= 1 && +w <= 31);
  const pad = (n) => String(n).padStart(2, "0");
  if (month >= 0 && day) return `${year}-${pad(month + 1)}-${pad(day)}`;
  if (month >= 0) return `${year}-${pad(month + 1)}`;
  return year;
}
const paragraphs = (s) =>
  s
    .replace(/\r\n/g, "\n")
    .split("\n\n")
    .map((p) => p.split("\n").map(tidy).filter(Boolean).join("\n"))
    .filter(Boolean)
    .join("\n\n");
/** An Open Library description without source notes and Markdown links. */
export function olDescription(v) {
  let s = (typeof v === "string" ? v : v?.value || "").replace(/\r\n/g, "\n");
  for (const cut of ["\n----------", "\n([source]", "\n(source:", "\n\nContains:"]) {
    const i = s.indexOf(cut);
    if (i >= 0) s = s.slice(0, i);
  }
  return paragraphs(s.replace(/\[([^\[\]]*)\]\([^)]*\)/g, "$1"));
}
/** Catalog subjects worth keeping as genres: no codes, no long headings. */
export function genres(list) {
  const out = [];
  for (const s of list) {
    if (/[:,;]|--/.test(s) || [...s].length > 40) continue;
    if (!out.some((x) => x.toLowerCase() === s.toLowerCase())) out.push(s);
    if (out.length === 6) break;
  }
  return out;
}
export function isbnOk(s) {
  const d = String(s).replace(/^(urn:isbn:|isbn:)/i, "").replace(/[^0-9Xx]/g, "").toUpperCase();
  if (/^97[89]\d{10}$/.test(d))
    return [...d].reduce((a, c, i) => a + +c * (i % 2 ? 3 : 1), 0) % 10 === 0;
  if (/^\d{9}[\dX]$/.test(d))
    return [...d].reduce((a, c, i) => a + (10 - i) * (c === "X" ? 10 : +c), 0) % 11 === 0;
  return false;
}
const bestIsbn = (list) =>
  list.find((s) => s.length === 13 && isbnOk(s)) || list.find(isbnOk) || "";

/** An Open Library search result: the work with its best matching edition. */
export function olFound(doc) {
  if (!doc?.key) return null;
  const e = doc.editions?.docs?.[0] || {};
  const title = tidy(e.title) || tidy(doc.title);
  if (!title) return null;
  const first = (k) => strs(e[k])[0] || "";
  const id = [e.cover_i, doc.cover_i].find((x) => Number.isSafeInteger(x) && x > 0);
  return {
    source: "Open Library",
    link: "https://openlibrary.org" + (e.key || doc.key),
    work: doc.key,
    cover: id ? "https://covers.openlibrary.org/b/id/" + id + "-L.jpg?default=false" : "",
    meta: {
      title,
      authors: strs(doc.author_name),
      series: "",
      series_index: "",
      language: language(first("language")),
      publisher: first("publisher"),
      date: date(first("publish_date")),
      isbn: bestIsbn(strs(e.isbn)),
      subjects: genres(strs(doc.subject)),
      description: "",
    },
  };
}

async function json(url, fetcher, timeout = 15000) {
  const ctl = new AbortController();
  const t = setTimeout(() => ctl.abort(), timeout);
  try {
    const r = await fetcher(url, { signal: ctl.signal });
    if (!r.ok) throw new Error("HTTP " + r.status);
    return await r.json();
  } finally {
    clearTimeout(t);
  }
}
async function openLibrary(q, fetcher) {
  const u = new URL("https://openlibrary.org/search.json");
  u.searchParams.set(
    "fields",
    "key,title,author_name,subject,cover_i,editions,editions.key,editions.title,editions.publisher,editions.isbn,editions.publish_date,editions.language,editions.cover_i",
  );
  u.searchParams.set("limit", "5");
  if (q.isbn) u.searchParams.set("q", "isbn:" + q.isbn);
  else {
    u.searchParams.set("title", q.title);
    if (q.author) u.searchParams.set("author", q.author);
  }
  const code = CODES[tidy(q.language).toLowerCase().split(/[-_]/)[0]];
  if (code) u.searchParams.set("lang", code);
  const v = await json(u, fetcher);
  return (v.docs || []).map(olFound).filter(Boolean);
}
async function work(key, fetcher) {
  if (!/^\/works\/OL[0-9A-Z]+$/.test(key)) return "";
  try {
    return olDescription((await json("https://openlibrary.org" + key + ".json", fetcher)).description);
  } catch {
    return "";
  }
}

const FANTLAB = "https://api.fantlab.ru";
const plainKey = (s) =>
  tidy(s).toLowerCase().replaceAll("ё", "е").replace(/[^\p{L}\p{N}]+/gu, " ").trim();
const digits = (s) => String(s ?? "").replace(/[^0-9Xx]/g, "").toUpperCase();
const cyrillic = (s) => /[\u0400-\u04ff]/.test(s);
export const russian = (q) =>
  /^ru/i.test(tidy(q.language)) || cyrillic((q.title || "") + (q.author || ""));
// "[pub=14]Азбука[/pub]" and "<b>x</b>" without the markup.
const unmark = (s) => String(s ?? "").replace(/\[\/?[a-z]+(=[^\]]*)?\]|<[^>]*>/gi, "");
const ofType = (list, id) => (Array.isArray(list) ? list : []).filter((x) => x?.work_type_id === id);

/** Search results that are the book asked for, by title and author. */
export function flMatches(list, q) {
  const title = plainKey(q.title),
    author = plainKey(q.author).split(" ").at(-1) || "";
  return (Array.isArray(list) ? list : [])
    .filter((w) => {
      const names = [w.rusname, w.name, ...String(w.altname ?? "").split(";")].map(plainKey);
      return (
        Number.isSafeInteger(w.work_id) &&
        w.work_type_id !== 4 &&
        names.includes(title) &&
        (!author || plainKey(w.all_autor_rusname + " " + w.all_autor_name).split(" ").includes(author))
      );
    })
    .slice(0, 3);
}
/** The series a work belongs to: the innermost cycle. */
export const flSeries = (d) => ofType(d?.parents?.cycles?.[0], 4).at(-1) || null;
/** The number among the main books of a series; stories do not count. */
export function flNumber(series, id) {
  const books = (Array.isArray(series?.children) ? series.children : []).filter(
    (c) => c.deep === 1 && !c.plus && ["роман", "сборник"].includes(c.work_type),
  );
  return books.findIndex((c) => c.work_id === id) + 1;
}
/** A FantLab work. An edition's own data is taken only if the edition is known. */
export function flFound(d, series, q) {
  const title = tidy(d?.work_name);
  if (!title) return null;
  const editions = Object.values(d.editions_blocks || {})
    .flatMap((b) => (["paper", "digital"].includes(b?.block) ? b.list || [] : []))
    .filter((e) => e.lang_code === "ru" && plainKey(e.name) === plainKey(title));
  const isbns = (e) => String(e.isbn ?? "").split(",").map(tidy).filter(isbnOk);
  const digital = editions.filter((e) => e.ebook);
  const only = digital.length === 1 ? digital[0] : editions.length === 1 ? editions[0] : null;
  const e = q.isbn ? editions.find((x) => isbns(x).some((i) => digits(i) === digits(q.isbn))) : only;
  const saga = flSeries(d);
  const n = saga ? flNumber(series, d.work_id) : 0;
  const labels = ((d.classificatory?.genre_group || []).find((g) => g.genre_group_id === 1)?.genre || [])
    .filter((g) => g.percent >= 0.5)
    .flatMap((g) => [g, ...(g.genre || []).filter((x) => x.percent >= 0.5)])
    .map((g) => tidy(g.label));
  return {
    source: "FantLab",
    link: "https://fantlab.ru/work" + d.work_id,
    cover: "",
    meta: {
      title,
      authors: strs((d.authors || []).filter((a) => a.type === "autor").map((a) => a.name)),
      series: tidy(saga?.work_name),
      series_index: n ? String(n) : "",
      language: "ru",
      publisher: tidy(unmark(e?.publisher)).split(", ")[0],
      date: e?.year > 0 ? String(e.year) : "",
      isbn: e ? bestIsbn(isbns(e).map(digits)) : "",
      subjects: genres(labels),
      description: paragraphs(unmark(d.work_description).replace(/\r\n|\n/g, "\n\n")),
    },
  };
}
async function fantlab(q, fetcher) {
  if (!tidy(q.title)) return [];
  const u = new URL(FANTLAB + "/search-works");
  const surname = tidy(q.author).split(" ").at(-1);
  u.searchParams.set("q", tidy(q.title + " " + surname));
  u.searchParams.set("page", "1");
  u.searchParams.set("onlymatches", "1");
  const work = (id) => json(`${FANTLAB}/work/${+id}/extended`, fetcher);
  const list = await Promise.all(
    flMatches(await json(u, fetcher), q).map(async (w) => {
      try {
        const d = await work(w.work_id);
        const saga = flSeries(d);
        return flFound(d, saga && (await work(saga.work_id).catch(() => null)), q);
      } catch {
        return null;
      }
    }),
  );
  return list.filter(Boolean);
}

/** How well a catalog title names the book: 0 is the same title, 1 the part
 * after a colon, 2 the part before it, -1 another book. */
export function titleRank(book, found) {
  const bare = (s) => plainKey(tidy(s).split("(")[0]) || plainKey(s);
  const f = bare(found);
  if (!f) return -1;
  if (f === bare(book)) return 0;
  const i = tidy(book).indexOf(":");
  if (i < 0) return -1;
  if (f === bare(tidy(book).slice(i + 1))) return 1;
  return f === bare(tidy(book).slice(0, i)) ? 2 : -1;
}
const surname = (s) => plainKey(s).split(" ").at(-1);
/** The series and number of a book, from Wikidata; null when unknown. */
export async function wikidata(q, fetcher) {
  const lang = tidy(q.language).toLowerCase().split(/[-_]/)[0] || "en";
  const title = tidy(q.title);
  if (!title || !tidy(q.author) || !/^[a-z]{2,3}$/.test(lang)) return null;
  const ask = (params) => {
    const u = new URL("https://www.wikidata.org/w/api.php");
    for (const [k, v] of Object.entries({ ...params, format: "json", formatversion: "2", origin: "*" }))
      u.searchParams.set(k, v);
    return json(u, fetcher);
  };
  // One request for books that have an author and a series: Wikidata limits
  // how often an address may ask.
  const find = async (name) => {
    const v = await ask({
      action: "query",
      generator: "search",
      gsrsearch: `inlabel:"${name.replace(/["\\]/g, " ")}" haswbstatement:P50 haswbstatement:P179`,
      gsrlimit: "5",
      prop: "revisions",
      rvprop: "content",
      rvslots: "main",
    });
    return (v.query?.pages || [])
      .sort((a, b) => a.index - b.index)
      .map((p) => {
        const e = JSON.parse(p.revisions?.[0]?.slots?.main?.content || "{}");
        const ranks = [lang, "en", "mul"]
          .flatMap((l) => [e.labels?.[l], ...(e.aliases?.[l] || [])])
          .map((x) => titleRank(title, x?.value))
          .filter((r) => r >= 0);
        return { claims: e.claims, rank: Math.min(...ranks) };
      })
      .filter((x) => x.rank < 3)
      .sort((a, b) => a.rank - b.rank);
  };
  // "Mistborn: The Final Empire" may be listed under either part.
  const i = title.indexOf(":");
  const names = i < 0 ? [title] : [title.slice(i + 1), title.slice(0, i)];
  let items = [];
  for (const name of names) if (!items.length && plainKey(name)) items = await find(tidy(name));
  const refs = (claims, p) =>
    (claims?.[p] || [])
      .filter((c) => c.rank !== "deprecated")
      .map((c) => ({
        id: c.mainsnak?.datavalue?.value?.id,
        n: tidy(c.qualifiers?.P1545?.[0]?.datavalue?.value),
      }))
      .filter((c) => /^Q\d+$/.test(c.id));
  const books = items.map(({ claims }) => ({ authors: refs(claims, "P50"), series: refs(claims, "P179") }));
  const want = [...new Set(books.flatMap((b) => [...b.authors, ...b.series]).map((x) => x.id))].slice(0, 50);
  if (!want.length) return null;
  const found =
    (await ask({ action: "wbgetentities", ids: want.join("|"), props: "labels", languages: [...new Set([lang, "en", "mul"])].join("|") }))
      .entities || {};
  const label = (id, l) => tidy(found[id]?.labels?.[l]?.value);
  for (const b of books) {
    if (!b.authors.some((a) => [lang, "en", "mul"].some((l) => surname(label(a.id, l)) === surname(q.author)))) continue;
    const list = b.series
      .map((s) => ({ series: label(s.id, lang) || label(s.id, "mul"), series_index: /^\d+(\.\d+)?$/.test(s.n) ? s.n : "" }))
      .filter((s) => s.series);
    const hit = list.find((s) => s.series_index) || (list.length === 1 ? list[0] : null);
    if (hit) return hit;
  }
  return null;
}
/** Puts the series into the results that are this very book. */
export function addSeries(list, q, saga) {
  let put = false;
  for (const f of list) {
    const same =
      titleRank(q.title, f.meta.title) >= 0 && f.meta.authors.some((a) => surname(a) === surname(q.author));
    if (same && !f.meta.series) {
      Object.assign(f.meta, saga);
      f.source += " + Wikidata";
    }
    put ||= same;
  }
  if (!put)
    list.unshift({
      source: "Wikidata",
      link: "https://www.wikidata.org/w/index.php?search=" + encodeURIComponent(tidy(q.title)),
      cover: "",
      meta: {
        title: tidy(q.title), authors: [tidy(q.author)], ...saga, language: "", publisher: "", date: "",
        isbn: "", subjects: [], description: "",
      },
    });
  return list;
}

async function library(q, fetcher) {
  let list = await openLibrary(q, fetcher);
  if (!list.length && q.isbn && tidy(q.title)) list = await openLibrary({ ...q, isbn: "" }, fetcher);
  const notes = await Promise.all(list.slice(0, 3).map((f) => work(f.work, fetcher)));
  notes.forEach((d, i) => (list[i].meta.description = d));
  return list;
}
/** Results for a book, the catalog for its language first; throws when no
 * catalog answers. */
export async function search(q, fetcher = fetch) {
  q = { ...q, isbn: isbnOk(q.isbn || "") ? tidy(q.isbn) : "" };
  if (!q.isbn && !tidy(q.title)) return [];
  const ru = russian(q);
  // Open Library has no series; without Wikidata the rest still counts.
  const series = ru ? null : wikidata(q, fetcher).catch(() => null);
  const all = await Promise.allSettled([...(ru ? [fantlab(q, fetcher)] : []), library(q, fetcher)]);
  const saga = await series;
  const good = all.filter((r) => r.status === "fulfilled");
  if (!good.length && !saga) throw all[0].reason;
  const list = good.flatMap((r) => r.value);
  return saga ? addSeries(list, q, saga) : list;
}
