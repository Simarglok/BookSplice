// EPUB reading and saving through epub.wasm (src/epub.rs). One book at a
// time: open() replaces the previous one.
let wasm;
const enc = new TextEncoder(),
  dec = new TextDecoder();

export async function load(source = "./epub.wasm") {
  if (!wasm) {
    const bytes =
      typeof source === "string"
        ? await (await fetch(source)).arrayBuffer()
        : source;
    wasm = (await WebAssembly.instantiate(bytes, {})).instance.exports;
  }
}
function put(bytes) {
  const p = wasm.alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer, p, bytes.length).set(bytes);
  return p;
}
function result() {
  return new Uint8Array(
    wasm.memory.buffer,
    wasm.result_ptr(),
    wasm.result_len(),
  ).slice();
}
const LISTS = { author: "authors", subject: "subjects", damaged: "damaged" };
function parse(bytes) {
  const b = {
    title: "",
    authors: [],
    series: "",
    series_index: "",
    language: "",
    publisher: "",
    date: "",
    isbn: "",
    description: "",
    subjects: [],
    toc: [], // { depth, title, heading }: heading is a fuller title from the text
    damaged: [],
    issues: [], // { kind, ru, en } from the quick check
    cover: "",
    version: "",
    chapters: 0,
    from: "",
    size: 0,
  };
  for (const rec of dec.decode(bytes).split("\x1e")) {
    if (!rec) continue;
    const i = rec.indexOf("\x1f");
    const k = rec.slice(0, i),
      v = rec.slice(i + 1);
    if (LISTS[k]) b[LISTS[k]].push(v);
    else if (k === "toc") {
      const s = v.indexOf(" ");
      b.toc.push({ depth: +v.slice(0, s), title: v.slice(s + 1) });
    } else if (k === "heading") {
      const s = v.indexOf(" ");
      b.toc[+v.slice(0, s)].heading = v.slice(s + 1);
    } else if (k === "issue") {
      const [kind, ru, en] = v.split("\x1d");
      b.issues.push({ kind, ru, en });
    } else if (k === "chapters" || k === "size") b[k] = +v;
    else if (k in b) b[k] = v;
  }
  return b;
}
// Book fields that saving writes.
export const FIELDS = [
  "title",
  "authors",
  "series",
  "series_index",
  "language",
  "publisher",
  "date",
  "isbn",
  "description",
  "subjects",
];
function fail(code) {
  const e = new Error(dec.decode(result()));
  e.code = code;
  return e;
}
// name: the file name, which tells a plain text file.
export function open(bytes, ru = false, name = "") {
  const n = enc.encode(name);
  const code = wasm.open(put(bytes), bytes.length, ru, Date.now() / 1000, n.length ? put(n) : 0, n.length);
  if (code) throw fail(code);
  return parse(result());
}
export function cover() {
  wasm.cover();
  return result();
}
// meta: the FIELDS above. image: new cover bytes with media, or null.
// titles: new titles for every entry of the contents, or null.
export function save(meta, image = null, media = "", ru = false, titles = null) {
  const parts = [];
  const add = (k, v) => parts.push(k + "\x1f" + String(v ?? "") + "\x1e");
  for (const k of FIELDS) {
    if (k === "authors") meta.authors.forEach((a) => add("author", a));
    else if (k === "subjects") meta.subjects.forEach((s) => add("subject", s));
    else add(k, meta[k]);
  }
  if (image) add("cover", media);
  for (const t of titles || []) add("toc", t);
  const m = enc.encode(parts.join(""));
  const mp = put(m);
  const cp = image?.length ? put(image) : 0;
  const code = wasm.save(mp, m.length, cp, image?.length || 0, ru);
  if (code) throw fail(code);
  return result();
}
