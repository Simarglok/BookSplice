// A small old-style Kindle book (KF6, uncompressed) for tests.
export function mobi({ title, author, html, language = "ru", encryption = 0 }) {
  const enc = new TextEncoder();
  const text = enc.encode(html);
  const records = [];
  for (let i = 0; i < text.length; i += 4096) records.push(text.slice(i, i + 4096));
  const exth = [];
  for (const [t, v] of [[100, author], [503, title], [524, language]]) {
    const b = enc.encode(v);
    exth.push(u32(t), u32(b.length + 8), b);
  }
  const exthBody = concat(exth);
  const r0 = new Uint8Array(16 + 0xe8);
  const dv = new DataView(r0.buffer);
  dv.setUint16(0, 1); // no compression
  dv.setUint32(4, text.length);
  dv.setUint16(8, records.length);
  dv.setUint16(10, 4096);
  dv.setUint16(12, encryption);
  r0.set(enc.encode("MOBI"), 16);
  dv.setUint32(20, 0xe8);
  dv.setUint32(24, 2);
  dv.setUint32(28, 65001);
  dv.setUint32(36, 6);
  dv.setUint32(108, 0xffffffff);
  dv.setUint32(128, 0x40);
  dv.setUint32(0xf4, 0xffffffff);
  const name = enc.encode(title);
  const head = concat([r0, enc.encode("EXTH"), u32(exthBody.length + 12), u32(3), exthBody]);
  new DataView(head.buffer).setUint32(84, head.length);
  new DataView(head.buffer).setUint32(88, name.length);
  const all = [concat([head, name, new Uint8Array(2)]), ...records];
  const db = new Uint8Array(78 + 8 * all.length + 2);
  const ddv = new DataView(db.buffer);
  db.set(enc.encode("BOOKMOBI"), 60);
  ddv.setUint16(76, all.length);
  let off = db.length;
  all.forEach((r, i) => {
    ddv.setUint32(78 + 8 * i, off);
    ddv.setUint32(82 + 8 * i, 2 * i);
    off += r.length;
  });
  return concat([db, ...all]);
}
function u32(v) {
  const b = new Uint8Array(4);
  new DataView(b.buffer).setUint32(0, v);
  return b;
}
function concat(parts) {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}
