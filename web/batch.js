// Many books to EPUB in the browser: each book goes through epub.wasm like a
// single one, and the EPUBs come back in one ZIP with a report.

/** Books that are converted: every format but EPUB. */
export const BOOK = /\.(fb2|fb2\.zip|fb3|mobi|azw3?|prc|kfx|docx|odt|rtf|txt|x?html|htm|cbz)$/i;

export function stem(name) {
  return name.replace(/\.(fb2\.zip|[^./]+)$/i, "");
}
// The format in capitals, from the name: "FB2", "AZW3".
const format = (name) => (name.match(BOOK)?.[1] || "").toUpperCase();

/** Files worth converting. Short text files from a folder are notes like
 * Readme.txt, not books, and a saved site has hundreds of pages. */
export function books(files) {
  return [...files].filter(
    (f) =>
      BOOK.test(f.name) &&
      !f.name.startsWith(".") &&
      !(f.webkitRelativePath && /\.txt$/i.test(f.name) && f.size < 16384) &&
      !(f.webkitRelativePath && /\.(x?html|htm)$/i.test(f.name)),
  );
}

/** Where each EPUB goes inside the ZIP: the subfolder below the chosen
 * folder and the book's name; "x (MOBI).epub" when "x.epub" is taken. */
export function names(files) {
  const taken = new Set();
  return files.map((f) => {
    const rel = (f.webkitRelativePath || f.name).split("/").slice(1, -1);
    const dir = rel.length ? rel.join("/") + "/" : "";
    let out = dir + stem(f.name) + ".epub";
    if (taken.has(out.toLowerCase())) out = dir + stem(f.name) + " (" + format(f.name) + ").epub";
    taken.add(out.toLowerCase());
    return out;
  });
}

const table = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
function crc32(b) {
  let c = ~0;
  for (let i = 0; i < b.length; i++) c = table[(c ^ b[i]) & 255] ^ (c >>> 8);
  return ~c >>> 0;
}

/** A ZIP that stores the files as they are (EPUBs are compressed already),
 * with UTF-8 names. files: [name, bytes]. */
export function zip(files) {
  const enc = new TextEncoder();
  const parts = [],
    dir = [];
  let off = 0;
  const head = (size) => {
    const b = new Uint8Array(size);
    return [b, new DataView(b.buffer)];
  };
  for (const [name, data] of files) {
    const n = enc.encode(name),
      c = crc32(data);
    const [h, v] = head(30);
    v.setUint32(0, 0x04034b50, true);
    v.setUint16(4, 20, true);
    v.setUint16(6, 0x0800, true);
    v.setUint16(10, 0, true);
    v.setUint16(12, 0x21, true);
    v.setUint32(14, c, true);
    v.setUint32(18, data.length, true);
    v.setUint32(22, data.length, true);
    v.setUint16(26, n.length, true);
    parts.push(h, n, data);
    const [d, w] = head(46);
    w.setUint32(0, 0x02014b50, true);
    w.setUint16(4, 0x31e, true);
    w.setUint16(6, 20, true);
    w.setUint16(8, 0x0800, true);
    w.setUint16(14, 0x21, true);
    w.setUint32(16, c, true);
    w.setUint32(20, data.length, true);
    w.setUint32(24, data.length, true);
    w.setUint16(28, n.length, true);
    w.setUint32(42, off, true);
    dir.push(d, n);
    off += 30 + n.length + data.length;
  }
  const size = dir.reduce((a, b) => a + b.length, 0);
  const [e, v] = head(22);
  v.setUint32(0, 0x06054b50, true);
  v.setUint16(8, files.length, true);
  v.setUint16(10, files.length, true);
  v.setUint32(12, size, true);
  v.setUint32(16, off, true);
  const all = [...parts, ...dir, e];
  const out = new Uint8Array(all.reduce((a, b) => a + b.length, 0));
  let p = 0;
  for (const b of all) {
    out.set(b, p);
    p += b.length;
  }
  return out;
}

/** Converts the files one by one. open and save are epub.js functions;
 * progress(done, total) is awaited between books so the page can paint. */
export async function convert(files, { open, save, ru, progress, stopped = () => false }) {
  const outs = names(files);
  const items = [];
  for (let i = 0; i < files.length; i++) {
    if (stopped()) break;
    await progress(i, files.length);
    const f = files[i];
    const item = { source: f.webkitRelativePath || f.name, out: outs[i], from: "", issues: [], error: "", bytes: null };
    try {
      const b = open(new Uint8Array(await f.arrayBuffer()), ru, f.name);
      if (!b.from) item.error = ru ? "Это уже EPUB, конвертировать нечего" : "This is an EPUB already; nothing to convert";
      else {
        item.bytes = save(b, null, "", ru);
        item.from = b.from;
        item.issues = b.issues || [];
      }
    } catch (e) {
      item.error = e.message || String(e);
    }
    items.push(item);
  }
  await progress(items.length, files.length);
  return items;
}

/** A plain-text report: failures with reasons, converted books with the
 * check's notes. */
export function report(items, ru) {
  const done = items.filter((x) => x.bytes),
    failed = items.filter((x) => !x.bytes);
  const lines = [
    ru
      ? `BookSplice: сконвертировано ${done.length}, не удалось ${failed.length}`
      : `BookSplice: converted ${done.length}, failed ${failed.length}`,
  ];
  if (failed.length) {
    lines.push("", ru ? "Не удалось:" : "Failed:");
    for (const x of failed) lines.push(`${x.source} — ${x.error}`);
  }
  if (done.length) {
    lines.push("", ru ? "Сконвертировано:" : "Converted:");
    for (const x of done) {
      lines.push(`${x.source} (${x.from}) → ${x.out}`);
      for (const i of x.issues) lines.push("    " + (ru ? i.ru : i.en));
    }
  }
  return lines.join("\n") + "\n";
}
