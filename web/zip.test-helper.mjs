// A stored ZIP, enough for a minimal EPUB.
function crc32(b) {
  let c = ~0;
  for (const x of b) {
    c ^= x;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  return ~c >>> 0;
}
export function zip(files) {
  const enc = new TextEncoder();
  const out = [],
    dir = [];
  let off = 0;
  const u16 = (v) => [v & 255, (v >> 8) & 255];
  const u32 = (v) => [v & 255, (v >> 8) & 255, (v >> 16) & 255, (v >>> 24) & 255];
  for (const [name, data] of files) {
    const n = enc.encode(name),
      d = typeof data === "string" ? enc.encode(data) : data,
      c = crc32(d);
    const head = [...u32(0x04034b50), ...u16(10), ...u16(0), ...u16(0), ...u16(0), ...u16(0x21), ...u32(c), ...u32(d.length), ...u32(d.length), ...u16(n.length), ...u16(0)];
    dir.push([...u32(0x02014b50), ...u16(0x31e), ...u16(10), ...u16(0), ...u16(0), ...u16(0), ...u16(0x21), ...u32(c), ...u32(d.length), ...u32(d.length), ...u16(n.length), ...u16(0), ...u16(0), ...u16(0), ...u16(0), ...u32(0), ...u32(off), ...n]);
    out.push(...head, ...n, ...d);
    off += head.length + n.length + d.length;
  }
  const cd = dir.flat();
  return new Uint8Array([...out, ...cd, ...u32(0x06054b50), ...u16(0), ...u16(0), ...u16(dir.length), ...u16(dir.length), ...u32(cd.length), ...u32(off), ...u16(0)]);
}
