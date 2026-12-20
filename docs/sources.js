// Metadata sources outside ChatGPT. src/sources.rs mirrors detectLanguage,
// alignChapters and the Audible helpers for the desktop app.

// ISO 639-2 and common names for the languages BookSplice handles specially.
const NAMES = {
  eng: "en", english: "en", английский: "en",
  rus: "ru", russian: "ru", русский: "ru",
  ukr: "uk", ukrainian: "uk", українська: "uk", украинский: "uk",
  ger: "de", deu: "de", german: "de", deutsch: "de",
  fre: "fr", fra: "fr", french: "fr", français: "fr",
  spa: "es", spanish: "es", español: "es",
  ita: "it", italian: "it", italiano: "it",
  jpn: "ja", japanese: "ja",
  por: "pt", portuguese: "pt",
  pol: "pl", polish: "pl",
};

// Language of the book: a tag code wins, otherwise the script of the title
// and author. Returns a two-letter code or "" when unknown.
export function detectLanguage(tag, title, author) {
  const code = String(tag || "")
    .trim()
    .toLowerCase()
    .split(/[-_]/)[0];
  if (/^[a-z]{2}$/.test(code)) return code;
  if (NAMES[code]) return NAMES[code];
  const text = (title || "") + " " + (author || "");
  const count = (re) => (text.match(re) || []).length;
  const cyrillic = count(/[Ѐ-ӿ]/g),
    latin = count(/[a-z]/gi);
  if (cyrillic > latin) return /[іїєґ]/i.test(text) ? "uk" : "ru";
  if (count(/[぀-ヿ]/g)) return "ja";
  if (count(/[가-힯]/g)) return "ko";
  if (count(/[一-鿿]/g)) return "zh";
  if (!latin) return "";
  if (/[äöüß]/i.test(text)) return "de";
  if (/[ñ¿¡]/i.test(text)) return "es";
  if (/[çœæèêëîïôûù]/i.test(text)) return "fr";
  return "en";
}

// Audible marketplaces that Audnexus serves.
export function audibleRegion(language) {
  return (
    { de: "de", fr: "fr", es: "es", it: "it", ja: "jp" }[language] || "us"
  );
}
export const validAsin = (s) => typeof s === "string" && /^[A-Z0-9]{10}$/.test(s);
export const chaptersURL = (asin, region) =>
  "https://api.audnex.us/books/" +
  asin +
  "/chapters" +
  (region && region !== "us" ? "?region=" + region : "");

const entities = { amp: "&", quot: '"', apos: "'", lt: "", gt: "", nbsp: " " };
export function cleanTitle(s) {
  return String(s)
    .replace(/&#x([0-9a-f]+);/gi, (_, h) => String.fromCodePoint(parseInt(h, 16)))
    .replace(/&#([0-9]+);/g, (_, d) => String.fromCodePoint(+d))
    .replace(/&([a-z]+);/gi, (m, n) => entities[n.toLowerCase()] ?? m)
    .replace(/[<>\u0000-\u001f\u007f-\u009f‪-‮⁦-⁩]/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 250);
}

// Audible chapter list with titles and durations, or null.
export async function audibleChapters(asin, region, fetcher = fetch) {
  if (!validAsin(asin)) return null;
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), 15000);
  try {
    const res = await fetcher(chaptersURL(asin, region), {
      signal: abort.signal,
      credentials: "omit",
      referrerPolicy: "no-referrer",
    });
    if (!res.ok) return null;
    const data = await res.json();
    const list = (data?.chapters || [])
      .map((c) => ({ title: cleanTitle(c.title), seconds: c.lengthMs / 1000 }))
      .filter((c) => c.title && c.seconds > 0);
    return list.length ? list : null;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

// Splits the chapter list into one consecutive group per track so each group
// lasts as long as its track. Credits and part headings merge into a
// neighbour; the longest chapter of a group names the track. A few groups may
// miss the duration (another release of the recording): they are marked
// untimed. Returns null unless every track and every chapter is used and at
// most a tenth of the tracks are untimed.
export const tolerance = (t) => Math.max(3, t * 0.01);
const loose = (t) => Math.max(10, t * 0.05);
const PENALTY = 1e6;
export function alignChapters(tracks, chapters, maxGroup = 8) {
  const n = tracks.length,
    m = chapters.length;
  if (!n || m < n || m > 2000 || n > 2000) return null;
  const sums = [0];
  for (const c of chapters) sums.push(sums.at(-1) + c.seconds);
  const cost = Array.from({ length: n + 1 }, () =>
      new Float64Array(m + 1).fill(Infinity),
    ),
    from = Array.from({ length: n + 1 }, () => new Int32Array(m + 1));
  cost[0][0] = 0;
  for (let i = 1; i <= n; i++)
    for (let j = i; j <= m - (n - i); j++)
      for (let k = 1; k <= maxGroup && j - k >= i - 1; k++) {
        const prev = cost[i - 1][j - k];
        if (prev === Infinity) continue;
        const t = tracks[i - 1],
          d = Math.abs(sums[j] - sums[j - k] - t);
        if (d > loose(t)) continue;
        const c = prev + d + (d > tolerance(t) ? PENALTY : 0);
        if (c < cost[i][j]) {
          cost[i][j] = c;
          from[i][j] = j - k;
        }
      }
  if (cost[n][m] === Infinity) return null;
  const out = [];
  for (let i = n, j = m; i > 0; i--) {
    const start = from[i][j],
      group = chapters.slice(start, j),
      seconds = sums[j] - sums[start];
    const main = group.reduce((a, b) => (b.seconds > a.seconds ? b : a));
    out.unshift({
      title: main.title,
      seconds,
      timed: Math.abs(seconds - tracks[i - 1]) <= tolerance(tracks[i - 1]),
      first: start + 1,
      last: j,
    });
    j = start;
  }
  return out.filter((a) => !a.timed).length <= Math.max(1, Math.floor(n / 10))
    ? out
    : null;
}

// Chapter suggestions for one request from an aligned Audible list.
export function audibleChanges(request, aligned, asin, region) {
  return alignedChanges(request, aligned, chaptersURL(asin, region), (a) =>
    "Audible chapter list for ASIN " +
    asin +
    (a.first === a.last
      ? ", chapter " + a.first
      : ", chapters " + a.first + "–" + a.last + " merged by duration"),
  );
}

const STORES = {
  us: "com",
  uk: "co.uk",
  de: "de",
  fr: "fr",
  es: "es",
  it: "it",
  jp: "co.jp",
  ca: "ca",
  au: "com.au",
};
export const productURL = (asin, region) =>
  "https://www.audible." + (STORES[region] || "com") + "/pd/" + asin;
// Audible's catalog API does not allow requests from web pages (no CORS), so
// the web app cannot search Audible by title; the desktop app can. The user
// opens this store search and pastes the edition link instead.
export const searchURL = (query, region) =>
  "https://www.audible." + (STORES[region] || "com") + "/search?keywords=" +
  encodeURIComponent(query);
// ASIN from a pasted ASIN or Audible product link.
export function asinFrom(text) {
  const s = String(text || "").trim();
  const link = /\/(?:pd|dp)\/(?:[^/?#]*\/)?([A-Z0-9]{10})(?:[/?#]|$)/i.exec(s);
  const code = (link?.[1] || /^\s*([A-Z0-9]{10})\s*$/i.exec(s)?.[1] || "").toUpperCase();
  return validAsin(code) ? code : "";
}

async function json(url, fetcher, timeout = 15000) {
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeout);
  try {
    const res = await fetcher(url, {
      signal: abort.signal,
      credentials: "omit",
      referrerPolicy: "no-referrer",
      headers: { Accept: "application/json" },
    });
    return res.ok ? await res.json() : null;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

// Book fields of an Audible edition. runtime is in minutes.
export async function audibleBook(asin, region, fetcher = fetch) {
  if (!validAsin(asin)) return null;
  const d = await json(
    "https://api.audnex.us/books/" +
      asin +
      (region && region !== "us" ? "?region=" + region : ""),
    fetcher,
  );
  if (!d?.title) return null;
  const names = (list) =>
    (list || []).map((x) => cleanTitle(x.name)).filter(Boolean).join(", ");
  return {
    title: cleanTitle(d.title),
    author: names(d.authors),
    narrator: names(d.narrators),
    publisher: cleanTitle(d.publisherName || ""),
    year: String(d.releaseDate || "").slice(0, 4),
    runtime: Number(d.runtimeLengthMin) || 0,
  };
}
// An edition matches when its runtime, rounded to minutes, is within 1.5% or
// two minutes of the book.
export const sameRuntime = (minutes, seconds) =>
  !minutes || Math.abs(minutes - seconds / 60) <= Math.max(2, (seconds / 60) * 0.015);

// Audible edition by ASIN: book fields and chapters aligned to the tracks.
// Tries the marketplace of the book language first, then the English ones.
export async function audibleEdition(asin, language, tracks, fetcher = fetch) {
  const first = audibleRegion(language);
  for (const region of first === "us" ? ["us", "uk", "ca", "au"] : [first]) {
    const book = await audibleBook(asin, region, fetcher);
    if (!book) continue;
    const total = tracks.reduce((a, b) => a + b, 0);
    if (!sameRuntime(book.runtime, total))
      return { asin, region, book, runtimeMismatch: true };
    const list = await audibleChapters(asin, region, fetcher);
    return {
      asin,
      region,
      book,
      chapters: list?.length || 0,
      aligned: list ? alignChapters(tracks, list) : null,
    };
  }
  return null;
}

// Book field suggestions from an Audible edition.
export function audibleFields(edition, total) {
  const { book, asin, region } = edition;
  const hours = (m) => Math.floor(m / 60) + " h " + (m % 60) + " min";
  const reason =
    "Audible edition " +
    asin +
    [book.publisher, book.year].filter(Boolean).map((x) => ", " + x).join("") +
    (book.runtime
      ? ", " + hours(book.runtime) + " (this book " + hours(Math.round(total / 60)) + ")"
      : "") +
    ".";
  const source = productURL(asin, region);
  return ["title", "author", "narrator"]
    .filter((k) => book[k])
    .map((id) => ({ id, value: book[id], reason, source }));
}

// MusicBrainz: audiobook releases with track titles and durations. The
// service allows one request per second.
const generic =
  /^(?:(?:track|трек|part|часть|chapter|глава|cd|disc|диск|файл|file)\s*)?[0-9ivxlc]+(?:\s*(?:of|из)\s*[0-9]+)?$/i;
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
export async function musicbrainz(title, tracks, fetcher = fetch, wait = pause) {
  if (!title) return null;
  const quoted = '"' + title.replace(/["\\]/g, " ") + '"';
  const base = "https://musicbrainz.org/ws/2/release";
  // MusicBrainz often answers "busy" (503) for a while: retry with backoff.
  // { unavailable: true } means no answer, so "not found" is not final.
  const get = async (url) => {
    for (let attempt = 0; attempt < 5; attempt++) {
      if (attempt) await wait(1500 * attempt);
      const d = await json(url, fetcher);
      if (d) return d;
    }
    return null;
  };
  const found = await get(
    base +
      "?query=" +
      encodeURIComponent("release:" + quoted + " AND secondarytype:audiobook") +
      "&fmt=json&limit=10",
  );
  if (!Array.isArray(found?.releases)) return { unavailable: true };
  const releases = found.releases
    .filter((r) => r["track-count"] >= tracks.length && r["track-count"] <= tracks.length * 8)
    .slice(0, 4);
  let best = null,
    missed = 0;
  for (const r of releases) {
    await wait(1100);
    const d = await get(base + "/" + r.id + "?inc=recordings&fmt=json");
    if (!d) missed++;
    const list = (d?.media || [])
      .flatMap((m) => m.tracks || [])
      .map((t) => ({ title: cleanTitle(t.title || ""), seconds: (t.length || 0) / 1000 }));
    if (!list.length || list.some((t) => !t.seconds)) continue;
    const aligned = alignChapters(tracks, list);
    if (!aligned) continue;
    const result = {
      id: r.id,
      title: cleanTitle(d.title || r.title || ""),
      date: d.date || "",
      aligned,
      generic: aligned.every((a) => generic.test(a.title)),
    };
    if (!result.generic) return result;
    best ||= result;
  }
  return best || (missed ? { unavailable: true } : null);
}
export const releaseURL = (id) => "https://musicbrainz.org/release/" + id;

// Chapter suggestions from any aligned list.
export function alignedChanges(request, aligned, source, describe) {
  return request.chapters
    .filter((c) => aligned[c.position - 1])
    .map((c) => {
      const a = aligned[c.position - 1];
      const where = describe(a);
      return a.timed
        ? { id: c.id, position: c.position, value: a.title, duration: Math.round(a.seconds), source, reason: where + "." }
        : {
            id: c.id,
            position: c.position,
            value: a.title,
            source,
            reason:
              where +
              ". Its duration differs by " +
              Math.round(Math.abs(a.seconds - (c.seconds ?? a.seconds))) +
              " s, so the order is the only evidence.",
            basis: "order",
          };
    });
}
