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
  const source = chaptersURL(asin, region);
  return request.chapters
    .filter((c) => aligned[c.position - 1])
    .map((c) => {
      const a = aligned[c.position - 1];
      const where =
        "Audible chapter list for ASIN " +
        asin +
        (a.first === a.last
          ? ", chapter " + a.first
          : ", chapters " + a.first + "–" + a.last + " merged by duration");
      // An untimed group keeps its place in the order but is not verified.
      return a.timed
        ? {
            id: c.id,
            position: c.position,
            value: a.title,
            duration: Math.round(a.seconds),
            source,
            reason: where + ".",
          }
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
