// Book details from Open Library for the Ebooks tab. The desktop app also
// asks LitRes (src/catalog.rs); LitRes sends no CORS headers, so a web page
// cannot. The rules here follow src/catalog.rs.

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

/** Results for a book; throws when Open Library does not answer. */
export async function search(q, fetcher = fetch) {
  q = { ...q, isbn: isbnOk(q.isbn || "") ? tidy(q.isbn) : "" };
  if (!q.isbn && !tidy(q.title)) return [];
  let list = await openLibrary(q, fetcher);
  if (!list.length && q.isbn && tidy(q.title)) list = await openLibrary({ ...q, isbn: "" }, fetcher);
  const notes = await Promise.all(list.slice(0, 3).map((f) => work(f.work, fetcher)));
  notes.forEach((d, i) => (list[i].meta.description = d));
  return list;
}
