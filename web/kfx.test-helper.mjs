// A small KFX book for tests: one section per chapter, a title, an author
// and a language. Ion values are written by hand: {s: "text"} is a string,
// {y: n} a symbol, an array a list, a Map a struct, a number an int.
const enc = new TextEncoder();
const varuint = (v) => {
  const b = [(v & 0x7f) | 0x80];
  for (v = Math.floor(v / 128); v > 0; v = Math.floor(v / 128)) b.unshift(v & 0x7f);
  return b;
};
const td = (t, body) => (body.length < 14 ? [(t << 4) | body.length, ...body] : [(t << 4) | 14, ...varuint(body.length), ...body]);
const uint = (n) => {
  const b = [];
  for (; n > 0; n = Math.floor(n / 256)) b.unshift(n & 0xff);
  return b;
};
function ion(v) {
  if (typeof v === "number") return td(2, uint(v));
  if (Array.isArray(v)) return td(11, v.flatMap(ion));
  if (v instanceof Map) return td(13, [...v].flatMap(([k, x]) => [...varuint(k), ...ion(x)]));
  if ("s" in v) return td(8, [...enc.encode(v.s)]);
  return td(7, uint(v.y));
}
const bvm = (v) => [0xe0, 0x01, 0x00, 0xea, ...ion(v)];
const le = (n, bytes) => Array.from({ length: bytes }, (_, i) => Math.floor(n / 2 ** (8 * i)) & 0xff);

export function kfx({ title, author, language, chapters }) {
  const names = [];
  const sym = (n) => {
    if (!names.includes(n)) names.push(n);
    return { y: 843 + names.indexOf(n) };
  };
  const M = (...kv) => new Map(kv);
  const ents = [];
  const texts = chapters.flatMap((c) => [c.title, ...c.text]);
  ents.push([sym("content_1"), 145, M([4, sym("content_1")], [146, texts.map((s) => ({ s }))])]);
  let k = 0;
  let eid = 1;
  const sections = [];
  const nav = [];
  chapters.forEach((c, i) => {
    const items = [];
    const head = eid++;
    nav.push(M([241, M([244, { s: c.title }])], [246, M([155, head], [143, 0])]));
    items.push(M([155, head], [159, { y: 269 }], [790, 1], [145, M([4, sym("content_1")], [403, k++])]));
    for (const _ of c.text) items.push(M([155, eid++], [159, { y: 269 }], [145, M([4, sym("content_1")], [403, k++])]));
    ents.push([sym(`l${i}`), 259, M([176, sym(`l${i}`)], [146, items])]);
    ents.push([sym(`c${i}`), 260, M([174, sym(`c${i}`)], [141, [M([155, 1000 + i], [176, sym(`l${i}`)], [159, { y: 270 }])]])]);
    sections.push(sym(`c${i}`));
  });
  ents.push([{ y: 538 }, 538, M([169, [M([178, { y: 351 }], [170, sections])]])]);
  ents.push([{ y: 389 }, 389, [M([178, { y: 351 }], [392, [M([235, { y: 212 }], [247, nav])]])]]);
  const md = [
    ["title", title],
    ["author", author],
    ["language", language],
  ].map(([key, s]) => M([492, { s: key }], [307, { s }]));
  ents.push([{ y: 490 }, 490, M([491, [M([495, { s: "kindle_title_metadata" }], [258, md])]])]);

  const st = bvm(M([6, [M([4, { s: "YJ_symbols" }], [5, 10], [8, 842])]], [7, names.map((s) => ({ s }))]));
  const payload = [];
  const table = [];
  for (const [id, type, v] of ents) {
    const e = [...enc.encode("ENTY"), ...le(1, 2), ...le(10, 4), ...bvm(v)];
    table.push(...le(id.y, 4), ...le(type, 4), ...le(payload.length, 8), ...le(e.length, 8));
    payload.push(...e);
  }
  const stOff = 18;
  const tableOff = stOff + st.length;
  const infoOff = tableOff + table.length;
  const info = bvm(M([409, { s: "CR!TEST" }], [410, 0], [411, 0], [413, tableOff], [414, table.length], [415, stOff], [416, st.length]));
  const header = infoOff + info.length;
  return new Uint8Array([...enc.encode("CONT"), ...le(2, 2), ...le(header, 4), ...le(infoOff, 4), ...le(info.length, 4), ...st, ...table, ...info, ...payload]);
}
